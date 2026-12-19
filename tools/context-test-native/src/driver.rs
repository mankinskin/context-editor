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
    Assert {
        field: String,
        equals: Value,
    },
    WaitUntil {
        field: String,
        equals: Value,
        max_frames: u32,
    },
    Frame {
        count: u32,
    },
    Move {
        at: [f32; 2],
    },
    Focus {
        focused: bool,
    },
    Text {
        text: String,
    },
    Press {
        at: [f32; 2],
        button: MouseButtonKind,
    },
    Release {
        button: MouseButtonKind,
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
    match &f.kind {
        InspectorFieldKind::FloatScrubber { min, max, .. }
        | InspectorFieldKind::Slider { min, max, .. }
            if !(*min..=*max)
                .contains(&(v.as_f64().ok_or(invalid)? as f32)) =>
            return Err("outside inspector range".into()),
        InspectorFieldKind::IntStepper { min, max, .. }
            if !(i64::from(*min)..=i64::from(*max))
                .contains(&v.as_i64().ok_or(invalid)?) =>
            return Err("outside inspector range".into()),
        _ => {},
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
        if session.epoch > 0 && std::env::var_os("CTX_BRP_OWNED").is_some() {
            return;
        }
        let Some((job, raw)) = session.take() else {
            std::thread::park_timeout(Duration::from_millis(2));
            continue;
        };
        run_batch(&mut state, harness, domain, job, raw);
    }
    panic!("native controller timed out")
}

pub fn run_batch<T>(
    state: &mut T,
    harness: fn(&mut T) -> &mut Harness,
    domain: fn(&mut T, &Value) -> Result<(), String>,
    job: String,
    raw: Value,
) {
    let baseline = harness(state)
        .app
        .world()
        .resource::<Session>()
        .baseline
        .clone();
    let mut observations = Vec::new();
    let mut step = 0;
    let mut held = None;
    let start = Instant::now();
    let outcome = (|| -> Result<(), String> {
        let actions = raw
            .as_array()
            .ok_or("expected action array")?
            .iter()
            .enumerate()
            .map(|(index, value)| {
                step = index;
                serde_json::from_value::<Action>(value.clone())
                    .map_err(|e| e.to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let first = harness(state).frame_count();
        for (index, action) in actions.into_iter().enumerate() {
            step = index;
            let fidelity = match &action {
                Action::Domain { .. } | Action::Edit { .. } => "domain_command",
                Action::Frame { .. }
                | Action::WaitUntil { .. }
                | Action::Assert { .. } => "synchronization",
                _ => "physical_input",
            };
            let h = harness(state);
            let mut session = h.app.world_mut().resource_mut::<Session>();
            session.expire();
            if session.cancel {
                return Err("cancelled".into());
            }
            match &action {
                Action::Press { .. }
                | Action::Click { .. }
                | Action::Drag { .. }
                | Action::Focus { .. }
                    if held.is_some() =>
                    return Err("release held button first".into()),
                Action::Release { button } if held != Some(*button) =>
                    return Err("button not held".into()),
                _ => {},
            }
            let frames = match &action {
                Action::Assert { .. } => 0,
                Action::WaitUntil { max_frames, .. } => u64::from(*max_frames),
                Action::Text { .. } => 2,
                Action::Frame { count } => u64::from(*count),
                Action::Drag { steps, .. } => u64::from(*steps) + 2,
                Action::Click { .. } | Action::Key { .. } => 2,
                _ => 1,
            };
            if start.elapsed() > Duration::from_secs(10)
                || h.frame_count() - first + frames > 512
            {
                return Err("batch budget exceeded".into());
            }
            match action {
                Action::Assert { field, equals } =>
                    wait_for(h, &field, &equals, 0, start)?,
                Action::WaitUntil {
                    field,
                    equals,
                    max_frames,
                } if (1..=64).contains(&max_frames) =>
                    wait_for(h, &field, &equals, max_frames, start)?,
                Action::Domain { command } => domain(state, &command)?,
                other => {
                    let next = match &other {
                        Action::Press { button, .. } => Some(*button),
                        Action::Release { .. } => None,
                        _ => held,
                    };
                    physical(h, other, start)?;
                    held = next;
                },
            }
            let h = harness(state);
            if h.app.world().resource::<Session>().cancel {
                return Err("cancelled".into());
            }
            if start.elapsed() > Duration::from_secs(10)
                || h.frame_count() - first > 512
            {
                return Err("batch budget exceeded".into());
            }
            let world = h.app.world();
            let query = world.resource::<Session>().query;
            let snapshot =
                query(world, &json!("snapshot")).map_err(|e| e.message)?;
            observations.push(json!({
                "step":step,"fidelity":fidelity,"elapsed_us":start.elapsed().as_micros(),
                "frame":h.frame_count(),"capture":h.capture_owner(),"snapshot":snapshot
            }));
        }
        Ok(())
    })();
    let outcome = if let Some(button) = held {
        let cleanup =
            physical(harness(state), Action::Release { button }, start);
        outcome
            .and(cleanup)
            .and(Err("batch ended with held button".into()))
    } else {
        outcome
    };
    let status = match outcome {
        Ok(()) => json!({"job":job,"status":"done","steps":observations.len()}),
        Err(reason) if reason == "cancelled" =>
            json!({"job":job,"status":"cancelled","step":step,"completed":observations.len()}),
        Err(reason) =>
            json!({"job":job,"status":"failed","step":step,"completed":observations.len(),"reason":reason}),
    };
    let h = harness(state);
    let session = h.app.world().resource::<Session>();
    let trace = json!({
        "version":1,"fixture":session.capabilities["fixture"],"build":session.build,
        "before":baseline.map(|(_,snapshot)|snapshot),
        "actions":raw,"steps":observations,"outcome":status
    });
    h.app
        .world_mut()
        .resource_mut::<Session>()
        .finish(status, Some(trace));
}

fn wait_for(
    h: &mut Harness,
    field: &str,
    expected: &Value,
    frames: u32,
    start: Instant,
) -> Result<(), String> {
    for frame in 0..=frames {
        let mut session = h.app.world_mut().resource_mut::<Session>();
        session.expire();
        if session.cancel {
            return Err("cancelled".into());
        }
        if start.elapsed() > Duration::from_secs(10) {
            return Err("batch budget exceeded".into());
        }
        let query = session.query;
        let snapshot =
            query(h.app.world(), &json!("snapshot")).map_err(|e| e.message)?;
        let actual = snapshot.get(field).ok_or("unknown snapshot field")?;
        if expected == actual {
            return Ok(());
        }
        if frame == frames {
            return Err(format!("predicate failed after {frame} frames: {field} expected {expected}, observed {actual}"));
        }
        h.app.update();
    }
    unreachable!()
}

fn physical(
    h: &mut Harness,
    action: Action,
    start: Instant,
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
                h.app.update();
                if h.app.world().resource::<Session>().cancel {
                    break;
                }
            },
        Action::Move { at: p } => {
            h.move_cursor(at(p)?).map_err(failure)?;
            h.app.update()
        },
        Action::Press { at: p, button } => {
            h.move_cursor(at(p)?).map_err(failure)?;
            h.mouse_button(button, ButtonState::Pressed)
                .map_err(failure)?;
            h.app.update();
        },
        Action::Release { button } => {
            h.mouse_button(button, ButtonState::Released)
                .map_err(failure)?;
            h.app.update();
        },
        Action::Focus { focused } => {
            let window = h.primary_window_entity().map_err(failure)?;
            let w = h.app.world_mut();
            w.get_mut::<Window>(window).ok_or("missing window")?.focused =
                focused;
            w.write_message(bevy::window::WindowFocused { window, focused });
            if !focused {
                w.write_message(bevy::input::keyboard::KeyboardFocusLost);
            }
            h.app.update();
        },
        Action::Text { text } if (1..=256).contains(&text.len()) => {
            use bevy::input::keyboard::{
                KeyboardInput,
                NativeKeyCode,
            };
            let window = h.primary_window_entity().map_err(failure)?;
            for state in [ButtonState::Pressed, ButtonState::Released] {
                h.app.world_mut().write_message(KeyboardInput {
                    key_code: KeyCode::Unidentified(
                        NativeKeyCode::Unidentified,
                    ),
                    logical_key: Key::Character(text.as_str().into()),
                    state,
                    window,
                    repeat: false,
                    text: state.is_pressed().then(|| text.as_str().into()),
                });
                h.app.update();
            }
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
            h.drag_while(at(from)?, at(to)?, button, steps, 0, |w| {
                let mut session = w.resource_mut::<Session>();
                session.expire();
                !session.cancel && start.elapsed() < Duration::from_secs(10)
            })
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

#[cfg(test)]
mod tests {
    use super::*;
    use kernel_test_support::{
        HeadlessCorePlugins,
        ScenarioDescriptor,
    };

    #[test]
    fn lost_lease_releases_drag_on_next_update() {
        let mut app = App::new();
        app.add_plugins(HeadlessCorePlugins::default());
        let mut session =
            Session::new("probe", "test".into(), json!({}), |_, _| {
                Ok(json!({}))
            });
        session.active = true;
        session.lease = Some((
            "controller".into(),
            Instant::now() + Duration::from_secs(30),
        ));
        app.insert_resource(session);
        // Model a disconnected client by expiring its lease on button down.
        app.add_systems(
            Update,
            |buttons: Res<ButtonInput<MouseButton>>,
             mut session: ResMut<Session>| {
                if buttons.just_pressed(MouseButton::Left) {
                    session.lease.as_mut().unwrap().1 = Instant::now();
                }
            },
        );
        app.update();
        let mut h = Harness::new(
            app,
            ScenarioDescriptor {
                id: "test".into(),
                app: "probe".into(),
                fixture: "drag".into(),
                seed: 0,
                viewport: Default::default(),
                required_capabilities: vec![],
                diagnostic_channels: vec![],
            },
            0,
        );
        let frame = h.frame_count();
        physical(
            &mut h,
            Action::Drag {
                from: [15., 15.],
                to: [250., 200.],
                steps: 64,
                button: MouseButtonKind::Left,
            },
            Instant::now(),
        )
        .unwrap();
        let w = h.app.world();
        assert_eq!(h.frame_count() - frame, 2);
        assert!(w.resource::<Session>().cancel);
        assert_eq!(w.resource::<Session>().epoch, 1);
        assert!(!w
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left));
        assert!(h.capture_owner().is_none());
    }
}

/// Read the resolved profile so mode switches and overrides are visible.
pub fn bindings<A: Copy + Eq + Send + Sync + std::fmt::Debug + 'static>(
    world: &World,
    req: &Value,
) -> super::BrpResult {
    let active = world
        .get_resource::<kernel_input::ActiveProfile<A>>()
        .ok_or_else(|| super::error(-32004, "profile unavailable"))?;
    let profile = &active.profile;
    let offset = req["offset"].as_u64().unwrap_or(0) as usize;
    let items=profile.bindings.iter().skip(offset).take(64).map(|b|json!({
        "action":format!("{:?}",b.action),"chord":format!("{:?}",b.chord),"trigger":format!("{:?}",b.trigger)
    })).collect::<Vec<_>>();
    Ok(
        json!({"profile":profile.id,"total":profile.bindings.len(),"items":items}),
    )
}
