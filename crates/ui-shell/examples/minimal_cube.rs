//! Minimal 2D-Dioxus-over-3D-Bevy smoke test proving `ui-shell` works
//! completely independently of any voxel, SVO, physics, or editor crate.
//!
//! Run with:
//! ```bash
//! cargo run -p ui-shell --example minimal_cube --features native-ui
//! ```

use std::sync::OnceLock;
use std::time::Duration;

use bevy::prelude::*;
use dioxus::prelude::*;
use ui_shell::{
    launch_app,
    ui_command_channel,
    ui_state_channel,
    AppShellConfig,
    GlassPanel,
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
};

#[derive(Clone, Debug, Default)]
struct CubeStats {
    angle_deg: f32,
    speed: f32,
    paused: bool,
}

#[derive(Clone, Debug)]
enum CubeCmd {
    TogglePause,
    SetSpeed(f32),
}

struct Bridge {
    state: UiStateHandle<CubeStats>,
    cmds: UiCommandSender<CubeCmd>,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();

#[derive(Component)]
struct SpinningCube {
    speed: f32,
    paused: bool,
}

fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(1.5, 1.5, 1.5))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.2, 0.75, 0.95),
            perceptual_roughness: 0.35,
            ..default()
        })),
        SpinningCube {
            speed: 1.0,
            paused: false,
        },
    ));

    commands.spawn((
        PointLight {
            shadows_enabled: true,
            intensity: 1_500_000.0,
            ..default()
        },
        Transform::from_xyz(4.0, 6.0, 4.0),
    ));

    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 2.2, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn spin_cube(
    time: Res<Time>,
    cmds: Res<UiCommands<CubeCmd>>,
    ui_state: Res<UiState<CubeStats>>,
    mut cubes: Query<(&mut Transform, &mut SpinningCube)>,
) {
    let Ok((mut tf, mut cube)) = cubes.single_mut() else {
        return;
    };
    for cmd in cmds.drain() {
        match cmd {
            CubeCmd::TogglePause => cube.paused = !cube.paused,
            CubeCmd::SetSpeed(s) => cube.speed = s,
        }
    }
    if !cube.paused {
        tf.rotate_y(time.delta_secs() * cube.speed);
    }
    let (y_rad, _, _) = tf.rotation.to_euler(EulerRot::YXZ);
    ui_state.set(CubeStats {
        angle_deg: y_rad.to_degrees(),
        speed: cube.speed,
        paused: cube.paused,
    });
}

#[component]
fn MinimalHud() -> Element {
    let mut version = use_signal(|| 0u64);
    let _ = *version.read();

    use_future(move || async move {
        loop {
            futures_timer::Delay::new(Duration::from_millis(100)).await;
            if let Some(b) = BRIDGE.get() {
                let v = b.state.version();
                if v != *version.read() {
                    version.set(v);
                }
            }
        }
    });

    let snap = BRIDGE
        .get()
        .map(|b| b.state.snapshot())
        .unwrap_or_default();

    rsx! {
        div { class: "fixed top-4 left-4 w-60 pointer-events-auto ui-interactive",
            GlassPanel { title: "Minimal Cube HUD".to_string(),
                div { class: "space-y-2 text-xs text-white/80",
                    div { class: "flex justify-between",
                        span { "Yaw" }
                        span { class: "font-mono", "{snap.angle_deg:.1}°" }
                    }
                    div { class: "flex justify-between",
                        span { "Speed" }
                        span { class: "font-mono", "{snap.speed:.1} rad/s" }
                    }
                    div { class: "flex gap-2 pt-1",
                        button {
                            class: "px-2 py-1 rounded bg-cyan-500/30 border border-cyan-400/50 text-white",
                            onclick: move |_| {
                                if let Some(b) = BRIDGE.get() {
                                    b.cmds.send(CubeCmd::TogglePause);
                                }
                            },
                            if snap.paused { "Resume" } else { "Pause" }
                        }
                        button {
                            class: "px-2 py-1 rounded bg-white/10 border border-white/20 text-white",
                            onclick: move |_| {
                                if let Some(b) = BRIDGE.get() {
                                    let next = if snap.speed > 2.5 { 0.5 } else { snap.speed + 0.5 };
                                    b.cmds.send(CubeCmd::SetSpeed(next));
                                }
                            },
                            "Speed +"
                        }
                    }
                }
            }
        }
    }
}

fn main() {
    let (ui_state, state_handle) = ui_state_channel(CubeStats {
        angle_deg: 0.0,
        speed: 1.0,
        paused: false,
    });
    let (ui_cmds, cmd_sender) = ui_command_channel::<CubeCmd>();
    let _ = BRIDGE.set(Bridge {
        state: state_handle,
        cmds: cmd_sender,
    });

    launch_app(
        AppShellConfig {
            title: "ui-shell Minimal Cube".to_string(),
            ..Default::default()
        },
        MinimalHud,
        move |app| {
            app.insert_resource(ui_state);
            app.insert_resource(ui_cmds);
            app.add_systems(Startup, setup_scene);
            app.add_systems(Update, spin_cube);
        },
    );
}
