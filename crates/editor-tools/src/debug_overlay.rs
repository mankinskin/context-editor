//! Debug overlay — SVO wireframe visualization and debug panel.
//!
//! Provides a [`DebugOverlayPlugin`] that draws octree cell wireframes via
//! spawned line-mesh entities, and a [`DebugPanel`] Dioxus component for
//! interactive control.
//!
//! Communication between Dioxus (2D UI) and Bevy (ECS) uses `ui-shell`'s typed
//! [`ui_shell::UiState<DebugSnapshot>`] (ECS → UI) and
//! [`ui_shell::UiCommands<DebugCommand>`] (UI → ECS) bridge.

use bevy::prelude::*;
use std::sync::{
    OnceLock,
    RwLock,
};

mod panel;
mod plugin;
#[cfg(test)]
mod tests;
mod wireframe;

pub use panel::DebugPanel;
pub use plugin::DebugOverlayPlugin;

use crate::character::CharacterController;
use ui_shell::{
    ui_command_channel,
    ui_state_channel,
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
};
use voxel_svo::{
    svo::VoxelWorld,
    world_gen::WorldGenerator,
};

// Re-alias Bevy's KeyCode to avoid ambiguity with dioxus::prelude::KeyCode.
use bevy::input::keyboard::KeyCode as BevyKeyCode;

// ---------------------------------------------------------------------------
// Typed UI ↔ ECS bridge (replaces all ad-hoc static Atomic* globals)
// ---------------------------------------------------------------------------

/// Read-only snapshot published from Bevy ECS to [`DebugPanel`].
#[derive(Clone, Debug, PartialEq)]
pub struct DebugSnapshot {
    // Performance
    pub frame_time_us: u64,
    pub cpu_threads: u32,
    pub vram_estimate_mb: u32,

    // Camera
    pub cam_pos: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub free_fly: bool,

    // SVO introspection
    pub svo_node_count: u64,
    pub svo_dirty_ranges: u32,
    pub svo_max_depth: u32,

    // World
    pub world_preset: u32,
    pub world_seed: u64,

    // Rendering toggles
    pub wireframe_enabled: bool,
    pub wireframe_depth: u32,
    pub wireframe_occupied_only: bool,
    pub neighbor_blend: bool,
    pub shadow_rays: bool,
    pub reflection_rays: bool,
    pub lod_enabled: bool,
    pub lod_threshold: f32,
    pub lod_softness: f32,
    pub debug_view_mode: u32,
}

impl Default for DebugSnapshot {
    fn default() -> Self {
        Self {
            frame_time_us: 0,
            cpu_threads: 0,
            vram_estimate_mb: 0,
            cam_pos: [0.0; 3],
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            free_fly: false,
            svo_node_count: 0,
            svo_dirty_ranges: 0,
            svo_max_depth: 0,
            world_preset: 0,
            world_seed: 0xDEAD_BEEF_CAFE_BABE,
            wireframe_enabled: false,
            wireframe_depth: 4,
            wireframe_occupied_only: true,
            neighbor_blend: false,
            shadow_rays: true,
            reflection_rays: true,
            lod_enabled: true,
            lod_threshold: 16.0,
            lod_softness: 1.0,
            debug_view_mode: 0,
        }
    }
}

/// Typed commands sent from [`DebugPanel`] to Bevy ECS.
#[derive(Clone, Debug, PartialEq)]
pub enum DebugCommand {
    SetFreeFly(bool),
    SetWireframeEnabled(bool),
    SetWireframeDepth(u32),
    SetWireframeOccupiedOnly(bool),
    SetNeighborBlend(bool),
    SetShadowRays(bool),
    SetReflectionRays(bool),
    SetLodEnabled(bool),
    SetLodThreshold(f32),
    SetLodSoftness(f32),
    SetDebugViewMode(u32),
    SetWorldPreset(u32),
}

/// Clonable UI-side handle pair for [`DebugPanel`].
///
/// Apps can provide a custom `DebugBridge` via Dioxus context
/// (`use_context_provider`) for fully isolated multi-world setups, or rely on
/// the default bridge registered automatically by [`DebugOverlayPlugin`].
#[derive(Clone)]
pub struct DebugBridge {
    pub state: UiStateHandle<DebugSnapshot>,
    pub commands: UiCommandSender<DebugCommand>,
}

static DEFAULT_DEBUG_BRIDGE: OnceLock<RwLock<Option<DebugBridge>>> =
    OnceLock::new();

fn set_default_debug_bridge(bridge: DebugBridge) {
    let lock = DEFAULT_DEBUG_BRIDGE.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = lock.write() {
        *guard = Some(bridge);
    }
}

/// Obtain the active [`DebugBridge`] registered by [`DebugOverlayPlugin`].
pub fn default_debug_bridge() -> Option<DebugBridge> {
    DEFAULT_DEBUG_BRIDGE
        .get()
        .and_then(|lock| lock.read().ok())
        .and_then(|guard| guard.clone())
}

// ---------------------------------------------------------------------------
// Bevy resource (authoritative ECS state)
// ---------------------------------------------------------------------------

#[derive(Resource, Clone, Debug)]
pub struct DebugOverlayState {
    pub enabled: bool,
    pub display_depth: u32,
    pub wire_color: Color,
    pub occupied_only: bool,
    pub free_fly: bool,
    pub neighbor_blend: bool,
    pub shadow_rays: bool,
    pub reflection_rays: bool,
    pub lod_enabled: bool,
    pub lod_threshold: f32,
    pub lod_softness: f32,
    pub debug_view_mode: u32,
    pub world_preset: u32,

    // Telemetry
    pub frame_time_us: u64,
    pub cpu_threads: u32,
    pub vram_estimate_mb: u32,
    pub cam_pos: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub svo_node_count: u64,
    pub svo_dirty_ranges: u32,
    pub svo_max_depth: u32,
    pub world_seed: u64,
}

impl Default for DebugOverlayState {
    fn default() -> Self {
        let snap = DebugSnapshot::default();
        Self {
            enabled: snap.wireframe_enabled,
            display_depth: snap.wireframe_depth,
            wire_color: Color::srgb(0.0, 1.0, 0.0),
            occupied_only: snap.wireframe_occupied_only,
            free_fly: snap.free_fly,
            neighbor_blend: snap.neighbor_blend,
            shadow_rays: snap.shadow_rays,
            reflection_rays: snap.reflection_rays,
            lod_enabled: snap.lod_enabled,
            lod_threshold: snap.lod_threshold,
            lod_softness: snap.lod_softness,
            debug_view_mode: snap.debug_view_mode,
            world_preset: snap.world_preset,
            frame_time_us: snap.frame_time_us,
            cpu_threads: snap.cpu_threads,
            vram_estimate_mb: snap.vram_estimate_mb,
            cam_pos: snap.cam_pos,
            yaw_deg: snap.yaw_deg,
            pitch_deg: snap.pitch_deg,
            svo_node_count: snap.svo_node_count,
            svo_dirty_ranges: snap.svo_dirty_ranges,
            svo_max_depth: snap.svo_max_depth,
            world_seed: snap.world_seed,
        }
    }
}

impl DebugOverlayState {
    pub fn snapshot(&self) -> DebugSnapshot {
        DebugSnapshot {
            frame_time_us: self.frame_time_us,
            cpu_threads: self.cpu_threads,
            vram_estimate_mb: self.vram_estimate_mb,
            cam_pos: self.cam_pos,
            yaw_deg: self.yaw_deg,
            pitch_deg: self.pitch_deg,
            free_fly: self.free_fly,
            svo_node_count: self.svo_node_count,
            svo_dirty_ranges: self.svo_dirty_ranges,
            svo_max_depth: self.svo_max_depth,
            world_preset: self.world_preset,
            world_seed: self.world_seed,
            wireframe_enabled: self.enabled,
            wireframe_depth: self.display_depth,
            wireframe_occupied_only: self.occupied_only,
            neighbor_blend: self.neighbor_blend,
            shadow_rays: self.shadow_rays,
            reflection_rays: self.reflection_rays,
            lod_enabled: self.lod_enabled,
            lod_threshold: self.lod_threshold,
            lod_softness: self.lod_softness,
            debug_view_mode: self.debug_view_mode,
        }
    }

    pub fn apply_command(&mut self, cmd: DebugCommand) {
        match cmd {
            DebugCommand::SetFreeFly(v) => self.free_fly = v,
            DebugCommand::SetWireframeEnabled(v) => self.enabled = v,
            DebugCommand::SetWireframeDepth(v) => {
                self.display_depth = v.min(11)
            }
            DebugCommand::SetWireframeOccupiedOnly(v) => self.occupied_only = v,
            DebugCommand::SetNeighborBlend(v) => self.neighbor_blend = v,
            DebugCommand::SetShadowRays(v) => self.shadow_rays = v,
            DebugCommand::SetReflectionRays(v) => self.reflection_rays = v,
            DebugCommand::SetLodEnabled(v) => self.lod_enabled = v,
            DebugCommand::SetLodThreshold(v) => self.lod_threshold = v,
            DebugCommand::SetLodSoftness(v) => self.lod_softness = v,
            DebugCommand::SetDebugViewMode(v) => self.debug_view_mode = v,
            DebugCommand::SetWorldPreset(v) => self.world_preset = v,
        }
    }
}

/// Tracks which world preset was last applied.
/// Initialised to `u32::MAX` so the first Update frame always applies preset 0.
#[derive(Resource)]
struct AppliedWorldPreset(u32);

impl Default for AppliedWorldPreset {
    fn default() -> Self {
        Self(u32::MAX)
    }
}

// ---------------------------------------------------------------------------
// Bevy systems
// ---------------------------------------------------------------------------

fn drain_debug_commands(
    commands: Res<UiCommands<DebugCommand>>,
    mut state: ResMut<DebugOverlayState>,
) {
    for cmd in commands.drain() {
        state.apply_command(cmd);
    }
}

fn toggle_debug_keys(
    keys: Res<ButtonInput<BevyKeyCode>>,
    mut state: ResMut<DebugOverlayState>,
) {
    if keys.just_pressed(BevyKeyCode::F3) {
        state.enabled = !state.enabled;
    }
    if keys.just_pressed(BevyKeyCode::F4) && state.display_depth > 0 {
        state.display_depth -= 1;
    }
    if keys.just_pressed(BevyKeyCode::F5) {
        state.display_depth = (state.display_depth + 1).min(11);
    }
    if keys.just_pressed(BevyKeyCode::F6) {
        state.occupied_only = !state.occupied_only;
    }
}

/// Write frame dt (microseconds) into [`DebugOverlayState`].
fn track_frame_time(
    time: Res<Time>,
    mut state: ResMut<DebugOverlayState>,
) {
    state.frame_time_us = (time.delta_secs_f64() * 1_000_000.0) as u64;
}

/// Startup system: detect CPU parallelism and compute a static VRAM estimate.
fn init_platform_info(mut state: ResMut<DebugOverlayState>) {
    #[cfg(target_arch = "wasm32")]
    {
        state.cpu_threads = web_sys::window()
            .map(|window| window.navigator().hardware_concurrency() as u32)
            .unwrap_or(1);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        state.cpu_threads = std::thread::available_parallelism()
            .map(|count| count.get() as u32)
            .unwrap_or(1);
    }
    state.vram_estimate_mb = 64 + 221 + 38 + 16;
}

/// Write camera world position and orientation into [`DebugOverlayState`].
fn track_camera_state(
    camera_q: Query<(&Transform, Option<&CharacterController>), With<Camera3d>>,
    mut state: ResMut<DebugOverlayState>,
) {
    let Ok((tf, ctrl)) = camera_q.single() else {
        return;
    };
    let pos = tf.translation;
    state.cam_pos = [pos.x, pos.y, pos.z];
    if let Some(controller) = ctrl {
        state.yaw_deg = controller.yaw.to_degrees();
        state.pitch_deg = controller.pitch.to_degrees();
    }
}

/// Write SVO structural metrics and world seed into [`DebugOverlayState`].
fn track_svo_state(
    voxel_world: Res<VoxelWorld>,
    generator: Option<Res<WorldGenerator>>,
    mut state: ResMut<DebugOverlayState>,
) {
    state.svo_node_count = voxel_world.nodes.len() as u64;
    state.svo_dirty_ranges = voxel_world.dirty_ranges.len() as u32;
    state.svo_max_depth = voxel_world.max_depth;
    if let Some(generator) = generator {
        state.world_seed = generator.seed;
    }
}

/// Publish the latest [`DebugSnapshot`] to the 2D UI bridge.
fn publish_debug_snapshot(
    state: Res<DebugOverlayState>,
    ui_state: Res<UiState<DebugSnapshot>>,
) {
    ui_state.set(state.snapshot());
}

/// Detect world-preset changes and rebuild the `VoxelWorld`.
fn apply_world_preset(world: &mut World) {
    let preset = world.resource::<DebugOverlayState>().world_preset;
    let applied = world.resource::<AppliedWorldPreset>().0;
    if preset == applied {
        return;
    }
    world.resource_mut::<AppliedWorldPreset>().0 = preset;
    crate::apply_registered_preset(preset, world);
}
