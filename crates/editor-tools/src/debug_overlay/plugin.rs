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

#[derive(Clone, Copy, Debug, PartialEq)]
struct SyncedRenderFields {
    neighbor_blend: bool,
    shadow_rays: bool,
    reflection_rays: bool,
    lod_enabled: bool,
    lod_threshold: f32,
    lod_softness: f32,
    debug_view_mode: voxel_render::DebugViewMode,
}

impl SyncedRenderFields {
    fn from_state(state: &DebugOverlayState) -> Self {
        Self {
            neighbor_blend: state.neighbor_blend,
            shadow_rays: state.shadow_rays,
            reflection_rays: state.reflection_rays,
            lod_enabled: state.lod_enabled,
            lod_threshold: state.lod_threshold,
            lod_softness: state.lod_softness,
            debug_view_mode: voxel_render::DebugViewMode::from_u32(
                state.debug_view_mode,
            ),
        }
    }

    fn from_settings(settings: &voxel_render::VoxelRenderSettings) -> Self {
        Self {
            neighbor_blend: settings.neighbor_blend,
            shadow_rays: settings.shadow_rays,
            reflection_rays: settings.reflection_rays,
            lod_enabled: settings.lod_enabled,
            lod_threshold: settings.lod_threshold,
            lod_softness: settings.lod_softness,
            debug_view_mode: settings.debug_view_mode,
        }
    }

    fn apply_to_state(
        self,
        state: &mut DebugOverlayState,
    ) {
        state.neighbor_blend = self.neighbor_blend;
        state.shadow_rays = self.shadow_rays;
        state.reflection_rays = self.reflection_rays;
        state.lod_enabled = self.lod_enabled;
        state.lod_threshold = self.lod_threshold;
        state.lod_softness = self.lod_softness;
        state.debug_view_mode = self.debug_view_mode as u32;
    }

    fn apply_to_settings(
        self,
        settings: &mut voxel_render::VoxelRenderSettings,
    ) {
        settings.neighbor_blend = self.neighbor_blend;
        settings.shadow_rays = self.shadow_rays;
        settings.reflection_rays = self.reflection_rays;
        settings.lod_enabled = self.lod_enabled;
        settings.lod_threshold = self.lod_threshold;
        settings.lod_softness = self.lod_softness;
        settings.debug_view_mode = self.debug_view_mode;
    }
}

/// Keep [`VoxelRenderSettings`] (primary source of truth edited by the
/// Inspector) and legacy [`DebugOverlayState`] in bidirectional sync without
/// overwriting Inspector edits on every frame.
fn sync_voxel_render_settings(
    mut state: ResMut<DebugOverlayState>,
    settings: Option<ResMut<voxel_render::VoxelRenderSettings>>,
    mut last_synced: Local<Option<SyncedRenderFields>>,
) {
    let Some(mut settings) = settings else { return };
    let from_settings = SyncedRenderFields::from_settings(&settings);
    let from_state = SyncedRenderFields::from_state(&state);

    match *last_synced {
        None => {
            if from_state != from_settings {
                from_settings.apply_to_state(&mut state);
            }
            *last_synced = Some(from_settings);
        },
        Some(prev) => {
            if from_settings != prev {
                from_settings.apply_to_state(&mut state);
                *last_synced = Some(from_settings);
            } else if from_state != prev {
                from_state.apply_to_settings(&mut settings);
                *last_synced = Some(from_state);
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_voxel_render_settings_preserves_inspector_edits_and_legacy_updates()
    {
        let mut app = App::new();
        app.init_resource::<DebugOverlayState>();
        app.init_resource::<voxel_render::VoxelRenderSettings>();
        app.add_systems(Update, sync_voxel_render_settings);

        // Initial baseline sync
        app.update();

        // Inspector mutates VoxelRenderSettings directly
        {
            let mut settings = app
                .world_mut()
                .resource_mut::<voxel_render::VoxelRenderSettings>();
            settings.shadow_rays = false;
            settings.debug_view_mode = voxel_render::DebugViewMode::Normals;
        }
        app.update();

        let settings = app.world().resource::<voxel_render::VoxelRenderSettings>();
        assert!(!settings.shadow_rays);
        assert_eq!(
            settings.debug_view_mode,
            voxel_render::DebugViewMode::Normals
        );
        let state = app.world().resource::<DebugOverlayState>();
        assert!(!state.shadow_rays);
        assert_eq!(state.debug_view_mode, 1);

        // Legacy DebugOverlayState edit still propagates to VoxelRenderSettings
        app.world_mut()
            .resource_mut::<DebugOverlayState>()
            .neighbor_blend = true;
        app.update();

        let settings = app.world().resource::<voxel_render::VoxelRenderSettings>();
        assert!(settings.neighbor_blend);
        assert!(!settings.shadow_rays);
    }
}
