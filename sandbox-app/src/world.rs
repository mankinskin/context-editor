use dioxus::prelude::*;
use editor_tools::{
    debug_overlay::DebugPanel,
    EditorToolsPlugin,
};
use ui_shell::{
    launch_app,
    AppShellConfig,
};
use voxel_render::VoxelRenderPlugin;
use voxel_svo::{
    physics::PhysicsPlugin,
    VoxelWorld,
};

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

                // Right spacer
                div { class: "w-1/4" }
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

    let config = AppShellConfig {
        title: "Context Editor — Level Editor & Graphics Debugger".to_string(),
        ..Default::default()
    };

    launch_app(config, sandbox_root_ui, |app| {
        app.insert_resource(VoxelWorld::new(12));
        app.add_plugins((
            VoxelRenderPlugin,
            PhysicsPlugin,
            EditorToolsPlugin,
            super::bootstrap::BootstrapPlugin,
        ));
    });
}
