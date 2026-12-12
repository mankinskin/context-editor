use std::sync::OnceLock;

use bevy::prelude::*;
use dioxus::prelude::*;
use editor_tools::{
    core::{
        EditorState,
        EditorTool,
    },
    debug_overlay::DebugPanel,
    EditorToolsPlugin,
    VoxelUndoStack,
};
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
use voxel_render::VoxelRenderPlugin;
use voxel_svo::{
    physics::PhysicsPlugin,
    VoxelWorld,
};

#[derive(Clone, Debug, PartialEq)]
struct LevelEditorSnapshot {
    editor_enabled: bool,
    paint_mode: bool,
    brush_size: u32,
    undo_len: usize,
    redo_len: usize,
    saved_bytes: Option<usize>,
    status: String,
}

impl Default for LevelEditorSnapshot {
    fn default() -> Self {
        Self {
            editor_enabled: false,
            paint_mode: true,
            brush_size: 2,
            undo_len: 0,
            redo_len: 0,
            saved_bytes: None,
            status: "Ready (press E to edit)".to_string(),
        }
    }
}

#[derive(Clone, Debug)]
enum LevelEditorCommand {
    ToggleEditMode,
    SetPaintMode(bool),
    AdjustBrush(i32),
    Undo,
    Redo,
    SaveSvo,
    LoadSvo,
}

#[derive(Resource, Default)]
struct SavedSvoSlot {
    bytes: Option<Vec<u8>>,
    status: String,
}

struct LevelEditorBridge {
    state: UiStateHandle<LevelEditorSnapshot>,
    commands: UiCommandSender<LevelEditorCommand>,
}

static EDITOR_BRIDGE: OnceLock<LevelEditorBridge> = OnceLock::new();

fn editor_bridge() -> &'static LevelEditorBridge {
    EDITOR_BRIDGE
        .get()
        .expect("LevelEditorBridge initialized before launch_app")
}

fn process_editor_hud_commands(
    commands: Res<UiCommands<LevelEditorCommand>>,
    mut editor: ResMut<EditorState>,
    mut undo: ResMut<VoxelUndoStack>,
    mut world: ResMut<VoxelWorld>,
    mut slot: ResMut<SavedSvoSlot>,
) {
    for cmd in commands.drain() {
        match cmd {
            LevelEditorCommand::ToggleEditMode => {
                editor.enabled = !editor.enabled;
            },
            LevelEditorCommand::SetPaintMode(paint) => {
                editor.active_tool = if paint {
                    EditorTool::Paint
                } else {
                    EditorTool::Carve
                };
            },
            LevelEditorCommand::AdjustBrush(delta) => {
                let next = (editor.brush_size as i32 + delta).clamp(1, 8) as u32;
                editor.brush_size = next;
            },
            LevelEditorCommand::Undo => {
                if undo.undo(&mut world) {
                    slot.status = "Undid last stroke".to_string();
                }
            },
            LevelEditorCommand::Redo => {
                if undo.redo(&mut world) {
                    slot.status = "Redid stroke".to_string();
                }
            },
            LevelEditorCommand::SaveSvo => {
                let bytes = world.to_bytes();
                let kb = bytes.len() as f32 / 1024.0;
                #[cfg(not(target_arch = "wasm32"))]
                let file_note = match std::fs::write("scene.svo", &bytes) {
                    Ok(()) => " + scene.svo",
                    Err(_) => "",
                };
                #[cfg(target_arch = "wasm32")]
                let file_note = "";
                slot.status = format!("Saved {:.1} KB{file_note}", kb);
                slot.bytes = Some(bytes);
            },
            LevelEditorCommand::LoadSvo => {
                #[cfg(not(target_arch = "wasm32"))]
                if slot.bytes.is_none() {
                    if let Ok(disk) = std::fs::read("scene.svo") {
                        slot.bytes = Some(disk);
                    }
                }
                if let Some(ref bytes) = slot.bytes {
                    match VoxelWorld::from_bytes(bytes) {
                        Ok(loaded) => {
                            *world = loaded;
                            undo.clear();
                            slot.status = format!(
                                "Loaded {} nodes",
                                world.nodes.len()
                            );
                        },
                        Err(e) => {
                            slot.status = format!("Load error: {e}");
                        },
                    }
                } else {
                    slot.status = "No saved .svo snapshot yet".to_string();
                }
            },
        }
    }
}

fn sync_editor_hud_state(
    editor: Res<EditorState>,
    undo: Res<VoxelUndoStack>,
    slot: Res<SavedSvoSlot>,
    state: Res<UiState<LevelEditorSnapshot>>,
) {
    let next = LevelEditorSnapshot {
        editor_enabled: editor.enabled,
        paint_mode: editor.active_tool == EditorTool::Paint,
        brush_size: editor.brush_size,
        undo_len: undo.undo_len(),
        redo_len: undo.redo_len(),
        saved_bytes: slot.bytes.as_ref().map(Vec::len),
        status: if slot.status.is_empty() {
            "Ready (press E to edit)".to_string()
        } else {
            slot.status.clone()
        },
    };
    let prev = editor_bridge().state.snapshot();
    if prev != next {
        state.set(next);
    }
}

#[component]
fn EditorToolbar() -> Element {
    let bridge = editor_bridge();
    let mut snap = use_signal(|| bridge.state.snapshot());

    use_future(move || async move {
        let mut last_ver = bridge.state.version();
        loop {
            futures_timer::Delay::new(std::time::Duration::from_millis(100))
                .await;
            let ver = bridge.state.version();
            if ver != last_ver {
                last_ver = ver;
                snap.set(bridge.state.snapshot());
            }
        }
    });

    let s = snap();
    let send = |cmd: LevelEditorCommand| {
        bridge.commands.send(cmd);
    };

    rsx! {
        GlassPanel { title: "Level Editor".to_string(),
            div { class: "space-y-2 text-xs font-mono text-white/90",
                div { class: "flex gap-2",
                    button {
                        class: if s.editor_enabled {
                            "flex-1 px-2 py-1 rounded bg-emerald-500/40 border border-emerald-400/60"
                        } else {
                            "flex-1 px-2 py-1 rounded bg-white/10 border border-white/20"
                        },
                        onclick: move |_| send(LevelEditorCommand::ToggleEditMode),
                        if s.editor_enabled { "Mode: EDIT" } else { "Mode: PLAY" }
                    }
                    button {
                        class: if s.paint_mode {
                            "px-2 py-1 rounded bg-sky-500/40 border border-sky-400/60"
                        } else {
                            "px-2 py-1 rounded bg-white/10 border border-white/20"
                        },
                        onclick: move |_| send(LevelEditorCommand::SetPaintMode(true)),
                        "Paint"
                    }
                    button {
                        class: if !s.paint_mode {
                            "px-2 py-1 rounded bg-rose-500/40 border border-rose-400/60"
                        } else {
                            "px-2 py-1 rounded bg-white/10 border border-white/20"
                        },
                        onclick: move |_| send(LevelEditorCommand::SetPaintMode(false)),
                        "Carve"
                    }
                }
                div { class: "flex items-center justify-between gap-2",
                    span { "Brush: {s.brush_size}" }
                    div { class: "flex gap-1",
                        button {
                            class: "px-2 py-0.5 rounded bg-white/10 border border-white/20",
                            onclick: move |_| send(LevelEditorCommand::AdjustBrush(-1)),
                            "-"
                        }
                        button {
                            class: "px-2 py-0.5 rounded bg-white/10 border border-white/20",
                            onclick: move |_| send(LevelEditorCommand::AdjustBrush(1)),
                            "+"
                        }
                    }
                }
                div { class: "flex gap-2",
                    button {
                        class: "flex-1 px-2 py-1 rounded bg-white/10 border border-white/20 disabled:opacity-40",
                        disabled: s.undo_len == 0,
                        onclick: move |_| send(LevelEditorCommand::Undo),
                        "Undo ({s.undo_len})"
                    }
                    button {
                        class: "flex-1 px-2 py-1 rounded bg-white/10 border border-white/20 disabled:opacity-40",
                        disabled: s.redo_len == 0,
                        onclick: move |_| send(LevelEditorCommand::Redo),
                        "Redo ({s.redo_len})"
                    }
                }
                div { class: "flex gap-2",
                    button {
                        class: "flex-1 px-2 py-1 rounded bg-indigo-500/30 border border-indigo-400/50",
                        onclick: move |_| send(LevelEditorCommand::SaveSvo),
                        "Save .svo"
                    }
                    button {
                        class: "flex-1 px-2 py-1 rounded bg-amber-500/30 border border-amber-400/50",
                        onclick: move |_| send(LevelEditorCommand::LoadSvo),
                        "Load .svo"
                    }
                }
                p { class: "text-[11px] text-white/60", "{s.status}" }
            }
        }
    }
}

#[component]
fn sandbox_root_ui() -> Element {
    rsx! {
        div { class: "kernel-root pointer-events-none relative h-screen w-screen",
            div { class: "relative z-10 flex h-screen w-screen p-4 pointer-events-none",
                // Left: Graphics debugger & world presets
                div { class: "w-1/4 flex flex-col gap-4 pointer-events-auto",
                    DebugPanel {}
                }

                // Centre: minimal HUD crosshair
                div { class: "flex-1 flex justify-center items-center pointer-events-none",
                    div {
                        id: "bevy-loading-spinner",
                        class: "w-4 h-4 rounded-full border-2 border-white/50 transition-all duration-300"
                    }
                }

                // Right: Level Editor toolbar (Undo/Redo + .svo Save/Load)
                div { class: "w-1/4 flex flex-col gap-4 pointer-events-auto",
                    EditorToolbar {}
                }
            }
        }
    }
}

pub fn run() {
    editor_tools::register_world_presets([
        (
            "Default Scene",
            super::bootstrap::paint_default_scene
                as fn(&mut bevy::prelude::World),
        ),
        (
            "Terrain",
            super::presets::paint_terrain as fn(&mut bevy::prelude::World),
        ),
        (
            "Flat",
            super::presets::paint_flat as fn(&mut bevy::prelude::World),
        ),
        (
            "Caves",
            super::presets::paint_caves as fn(&mut bevy::prelude::World),
        ),
        (
            "Empty",
            super::presets::paint_empty as fn(&mut bevy::prelude::World),
        ),
    ]);

    let (ui_state, state_handle) =
        ui_state_channel(LevelEditorSnapshot::default());
    let (ui_commands, cmd_sender) = ui_command_channel::<LevelEditorCommand>();
    let _ = EDITOR_BRIDGE.set(LevelEditorBridge {
        state: state_handle,
        commands: cmd_sender,
    });

    let config = AppShellConfig {
        title: "Context Editor — Level Editor & Graphics Debugger".to_string(),
        ..Default::default()
    };

    launch_app(config, sandbox_root_ui, |app| {
        app.insert_resource(VoxelWorld::new(12));
        app.insert_resource(ui_state);
        app.insert_resource(ui_commands);
        app.init_resource::<SavedSvoSlot>();
        app.add_plugins((
            VoxelRenderPlugin,
            PhysicsPlugin,
            EditorToolsPlugin,
            super::bootstrap::BootstrapPlugin,
        ));
        app.add_systems(
            Update,
            (process_editor_hud_commands, sync_editor_hud_state).chain(),
        );
    });
}
