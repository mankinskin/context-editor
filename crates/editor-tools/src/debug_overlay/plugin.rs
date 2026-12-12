use super::{
    wireframe::draw_svo_wireframe,
    *,
};

pub struct DebugOverlayPlugin;

impl Plugin for DebugOverlayPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        let (ui_state, state_handle) =
            ui_state_channel(DebugSnapshot::default());
        let (ui_commands, cmd_sender) = ui_command_channel::<DebugCommand>();
        set_default_debug_bridge(DebugBridge {
            state: state_handle,
            commands: cmd_sender,
        });

        app.insert_resource(ui_state);
        app.insert_resource(ui_commands);
        app.init_resource::<DebugOverlayState>();
        app.init_resource::<AppliedWorldPreset>();
        app.init_resource::<crate::wireframe_overlay::WireframeData>();
        app.add_systems(Startup, init_platform_info);
        app.add_systems(
            Update,
            (
                drain_debug_commands,
                toggle_debug_keys,
                draw_svo_wireframe,
                track_frame_time,
                track_camera_state,
                track_svo_state,
                sync_voxel_render_settings,
                publish_debug_snapshot,
            )
                .chain(),
        );
        app.add_systems(Update, apply_world_preset);
    }
}

fn sync_voxel_render_settings(
    state: Res<DebugOverlayState>,
    settings: Option<ResMut<voxel_render::VoxelRenderSettings>>,
) {
    let Some(mut settings) = settings else { return };
    let next = voxel_render::VoxelRenderSettings {
        neighbor_blend: state.neighbor_blend,
        shadow_rays: state.shadow_rays,
        reflection_rays: state.reflection_rays,
        lod_enabled: state.lod_enabled,
        lod_threshold: state.lod_threshold,
        lod_softness: state.lod_softness,
        debug_view_mode: voxel_render::DebugViewMode::from_u32(
            state.debug_view_mode,
        ),
        split_screen_ratio: settings.split_screen_ratio,
        compact_dag: settings.compact_dag,
        render_scale: settings.render_scale,
    };
    if *settings != next {
        *settings = next;
    }
}
