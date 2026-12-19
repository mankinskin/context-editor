//! Execute bounded input sequences on the production Bevy schedule. The fixture
//! stays on its owning thread. No network thread gets a mutable World.
use super::{
    listen,
    RemoteLast,
    Session,
};
use bevy::{
    input::{
        keyboard::Key,
        ButtonState,
    },
    prelude::*,
};
use kernel_introspect::{
    InspectableRegistry,
    InspectorEdit,
    InspectorFieldKind,
    InspectorValue,
};
use kernel_test_support::{
    HeadlessAppHarness as Harness,
    MouseButtonKind,
};
use serde::Deserialize;
use serde_json::{
    json,
    Value,
};
use std::time::{
    Duration,
    Instant,
};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Frame {
        count: u32,
    },
    Move {
        at: [f32; 2],
    },
    Click {
        at: [f32; 2],
        button: MouseButtonKind,
    },
    Drag {
        from: [f32; 2],
        to: [f32; 2],
        button: MouseButtonKind,
        steps: u32,
    },
    Wheel {
        at: [f32; 2],
        delta: f32,
    },
    Key {
        key: String,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        shift: bool,
    },
    Edit {
        section: String,
        field: String,
        value: Value,
    },
    Domain {
        command: Value,
    },
}

fn edit(
    w: &mut World,
    section: String,
    field: String,
    v: Value,
) -> Result<(), String> {
    let registry = w
        .get_resource::<InspectableRegistry>()
        .ok_or("no inspector")?;
    let f = registry
        .snapshot(w)
        .into_iter()
        .find(|s| s.id == section)
        .and_then(|s| s.fields.into_iter().find(|f| f.id == field))
        .ok_or("unknown inspector field")?;
    let invalid = "read-only field or type mismatch";
    if matches!(f.kind, InspectorFieldKind::ReadOnlyBadge) {
        return Err(invalid.into());
    }
    let value = match (&f.value, &f.kind) {
        (InspectorValue::Bool(_), _) =>
            InspectorValue::Bool(v.as_bool().ok_or(invalid)?),
        (InspectorValue::Int(_), _) =>
            InspectorValue::Int(serde_json::from_value(v).map_err(|_| invalid)?),
        (InspectorValue::Float(_), _) => {
            let n = v.as_f64().ok_or(invalid)? as f32;
            if !n.is_finite() {
                return Err(invalid.into());
            }
            InspectorValue::Float(n)
        },
        (InspectorValue::Vec3(_), _) => {
            let xyz: [f32; 3] =
                serde_json::from_value(v).map_err(|_| invalid)?;
            if !xyz.iter().all(|n| n.is_finite()) {
                return Err(invalid.into());
            }
            InspectorValue::Vec3(xyz)
        },
        (InspectorValue::Color(_), _) => {
            let rgba: [f32; 4] =
                serde_json::from_value(v).map_err(|_| invalid)?;
            if !rgba.iter().all(|n| (0.0..=1.0).contains(n)) {
                return Err(invalid.into());
            }
            InspectorValue::Color(rgba)
        },
        (InspectorValue::Enum(_), InspectorFieldKind::Select { options }) => {
            let name = v.as_str().ok_or(invalid)?.to_string();
            if !options.contains(&name) {
                return Err(invalid.into());
            }
            InspectorValue::Enum(name)
        },
        _ => return Err(invalid.into()),
    };
    let edit = InspectorEdit {
        section_id: section,
        field_id: field,
        value,
    };
    if !w.resource_scope(|world, r: Mut<InspectableRegistry>| {
        r.apply_edit(world, &edit)
    }) {
        return Err("provider rejected edit".into());
    }
    Ok(())
}

pub fn serve<T>(
    mut state: T,
    harness: fn(&mut T) -> &mut Harness,
    domain: fn(&mut T, &Value) -> Result<(), String>,
) {
    let h = harness(&mut state);
    let key =
        std::env::var("CTX_BRP_KEY").expect("explicit controller required");
    let endpoint = listen(h.app.world(), key).expect("start local BRP");
    println!("CTX_BRP_READY {}", endpoint.address);
    let deadline = Instant::now() + Duration::from_secs(90);
    while Instant::now() < deadline {
        let w = harness(&mut state).app.world_mut();
        w.run_schedule(RemoteLast);
        let mut session = w.resource_mut::<Session>();
        if session.epoch > 0 {
            return;
        }
        let Some((job, raw)) = session.take() else {
            std::thread::park_timeout(Duration::from_millis(2));
            continue;
        };
        let mut observations = Vec::new();
        let start = Instant::now();
        let outcome = (|| -> Result<(), String> {
            let actions = serde_json::from_value::<Vec<Action>>(raw.clone())
                .map_err(|e| e.to_string())?;
            let first = harness(&mut state).frame_count();
            for action in actions {
                let h = harness(&mut state);
                let mut session = h.app.world_mut().resource_mut::<Session>();
                session.expire();
                if session.cancel {
                    return Err("cancelled".into());
                }
                if start.elapsed() > Duration::from_secs(10)
                    || h.frame_count() - first >= 512
                {
                    return Err("batch budget exceeded".into());
                }
                match action {
                    Action::Domain { command } => domain(&mut state, &command)?,
                    other => physical(h, other)?,
                }
                let h = harness(&mut state);
                let world = h.app.world();
                let query = world.resource::<Session>().query;
                observations.push(json!({"frame":h.frame_count(),"capture":h.capture_owner(),
                    "snapshot":query(world,&json!("snapshot")).map_err(|e|e.message)?}));
            }
            Ok(())
        })();
        let status = match outcome {
            Ok(()) =>
                json!({"job":job,"status":"done","steps":observations.len()}),
            Err(reason) =>
                json!({"job":job,"status":"failed","step":observations.len(),"reason":reason}),
        };
        let h = harness(&mut state);
        let trace = json!({"version":1,"fixture":h.scenario.id,"actions":raw,"steps":observations,"outcome":status});
        h.app
            .world_mut()
            .resource_mut::<Session>()
            .finish(status, Some(trace));
    }
    panic!("native controller timed out")
}

fn physical(
    h: &mut Harness,
    action: Action,
) -> Result<(), String> {
    let (width, height) = h.scenario.viewport.logical_size_f32();
    let at = |[x, y]: [f32; 2]| {
        if (0.0..width).contains(&x) && (0.0..height).contains(&y) {
            Ok(Vec2::new(x, y))
        } else {
            Err("point outside logical viewport")
        }
    };
    let failure = |e| format!("{e:?}");
    match action {
        Action::Frame { count } if (1..=64).contains(&count) =>
            for _ in 0..count {
                h.app.update()
            },
        Action::Move { at: p } => {
            h.move_cursor(at(p)?).map_err(failure)?;
            h.app.update()
        },
        Action::Click { at: p, button } => {
            h.click_viewport(at(p)?, button, 0).map_err(failure)?;
        },
        Action::Drag {
            from,
            to,
            button,
            steps,
        } if (1..=64).contains(&steps) => {
            h.drag_viewport(at(from)?, at(to)?, button, steps, 0)
                .map_err(failure)?;
        },
        Action::Wheel { at: p, delta } if delta.abs() <= 100.0 => {
            h.wheel(Some(at(p)?), delta, 0).map_err(failure)?;
        },
        Action::Key { key, ctrl, shift } => {
            let (code, logical) = match key.as_str() {
                "Escape" => (KeyCode::Escape, Key::Escape),
                "Space" => (KeyCode::Space, Key::Space),
                "Enter" => (KeyCode::Enter, Key::Enter),
                "Delete" => (KeyCode::Delete, Key::Delete),
                s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphabetic() => {
                    let codes = [
                        KeyCode::KeyA,
                        KeyCode::KeyB,
                        KeyCode::KeyC,
                        KeyCode::KeyD,
                        KeyCode::KeyE,
                        KeyCode::KeyF,
                        KeyCode::KeyG,
                        KeyCode::KeyH,
                        KeyCode::KeyI,
                        KeyCode::KeyJ,
                        KeyCode::KeyK,
                        KeyCode::KeyL,
                        KeyCode::KeyM,
                        KeyCode::KeyN,
                        KeyCode::KeyO,
                        KeyCode::KeyP,
                        KeyCode::KeyQ,
                        KeyCode::KeyR,
                        KeyCode::KeyS,
                        KeyCode::KeyT,
                        KeyCode::KeyU,
                        KeyCode::KeyV,
                        KeyCode::KeyW,
                        KeyCode::KeyX,
                        KeyCode::KeyY,
                        KeyCode::KeyZ,
                    ];
                    (
                        codes[(s.as_bytes()[0].to_ascii_lowercase() - b'a')
                            as usize],
                        Key::Character(s.into()),
                    )
                },
                _ => return Err("unsupported key".into()),
            };
            for state in [ButtonState::Pressed, ButtonState::Released] {
                if ctrl {
                    h.key_input(KeyCode::ControlLeft, Key::Control, state)
                        .map_err(failure)?
                }
                if shift {
                    h.key_input(KeyCode::ShiftLeft, Key::Shift, state)
                        .map_err(failure)?
                }
                h.key_input(code, logical.clone(), state).map_err(failure)?;
                h.app.update();
            }
        },
        Action::Edit {
            section,
            field,
            value,
        } => {
            edit(h.app.world_mut(), section, field, value)?;
            h.app.update()
        },
        _ => return Err("invalid control or action limit".into()),
    }
    Ok(())
}

/// Register this app's typed provider before the first Bevy update.
pub fn configure(
    app: &mut App,
    build: Option<&str>,
    fixture: &'static str,
    commands: Value,
    default_actions: Value,
    query: fn(&World, &Value) -> super::BrpResult,
) {
    let (name, _) = fixture.split_once('/').expect("app/fixture");
    let capabilities = json!({
        "fixture":fixture,"clock":"manual","units":"logical_px",
        "actions":default_actions,"domain":commands,
        "controls":["move","click","drag","wheel","key","edit","frame","domain"],
        "limits":{"actions":64,"frames":512,"wall_ms":10000}
    });
    super::install(
        app,
        Session::new(
            name,
            build.expect("fixture fingerprint").into(),
            capabilities,
            query,
        ),
    );
}
