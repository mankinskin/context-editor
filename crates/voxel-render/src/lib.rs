//! `voxel-render` — GPU SVO buffers, paged upload, direct SVO ray-marcher,
//! and hardware depth bridge for Bevy's `Core3d` render graph.
//!
//! Zero Dioxus, UI, or editor-tool dependencies. Render toggles are controlled
//! via the [`VoxelRenderSettings`] Bevy resource.

pub mod depth_bridge;
pub mod gpu;
pub mod runtime_params;
pub mod svo_ray_march;
pub mod upload;

pub use gpu::TlasStats;

use bevy::{
    core_pipeline::core_3d::graph::{
        Core3d,
        Node3d,
    },
    prelude::*,
    render::{
        extract_resource::ExtractResourcePlugin,
        render_graph::{
            RenderGraph,
            RenderLabel,
        },
        Render,
        RenderApp,
        RenderSystems,
    },
};

use kernel_introspect::{
    InspectEnum,
    Inspectable,
};

use depth_bridge::DepthBridgeNode;
use svo_ray_march::SvoRayMarchNode;

// ---------------------------------------------------------------------------
// Render settings resource (decoupled from any UI / debug overlay)
// ---------------------------------------------------------------------------

/// Graphics debugger visualization mode for the SVO ray-marcher.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, InspectEnum)]
pub enum DebugViewMode {
    /// Standard PBR lighting + shadows + reflections.
    #[default]
    Lit = 0,
    /// World-space surface normals mapped to `[0, 1]`.
    Normals = 1,
    /// Linearized hit depth grayscale.
    Depth = 2,
    /// Parametric DDA loop-iteration heatmap (green → yellow → red).
    #[inspect(label = "Steps")]
    TraversalSteps = 3,
    /// Octree hit-depth / LOD level heatmap (blue = coarse, red = finest).
    #[inspect(label = "LOD")]
    LodLevel = 4,
}

impl DebugViewMode {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Normals,
            2 => Self::Depth,
            3 => Self::TraversalSteps,
            4 => Self::LodLevel,
            _ => Self::Lit,
        }
    }

    pub const ALL: [(&'static str, u32); 5] = [
        ("Lit", 0),
        ("Normals", 1),
        ("Depth", 2),
        ("Steps", 3),
        ("LOD", 4),
    ];
}

/// Runtime rendering settings consumed by the SVO ray-marcher each frame.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Inspectable)]
#[inspect(id = "voxel_render", title = "Voxel Render", default_open = true)]
pub struct VoxelRenderSettings {
    /// Cast shadow rays toward the primary light (bit 1).
    pub shadow_rays: bool,
    /// Cast reflection rays for metallic surfaces (bit 2).
    pub reflection_rays: bool,
    /// Stochastic hierarchical LOD cutoff (bit 3).
    pub lod_enabled: bool,
    /// Screen-space pixel size below which LOD stops descending.
    #[inspect(slider(min = 0.5, max = 32.0, step = 0.5))]
    pub lod_threshold: f32,
    /// Soft-band half-width in pixels around `lod_threshold`.
    #[inspect(range(min = 0.0, max = 8.0, step = 0.1))]
    pub lod_softness: f32,
    /// Cone-widening LOD multiplier for secondary shadow and reflection rays.
    #[inspect(slider(min = 1.0, max = 8.0, step = 0.25))]
    pub secondary_lod_bias: f32,
    /// Active graphics debugger visualization mode.
    pub debug_view_mode: DebugViewMode,
    /// Optional split-screen ratio in `[0.0, 1.0]` when `debug_view_mode != Lit`.
    /// Pixels left of `split_screen_ratio` render Lit; pixels right render `debug_view_mode`.
    /// `0.0` disables split-screen (full-frame debug view).
    #[inspect(slider(min = 0.0, max = 1.0, step = 0.05))]
    pub split_screen_ratio: f32,
    /// Render bounded SVO octree node wireframes at `svo_wireframe_depth`.
    pub svo_wireframe: bool,
    /// Octree depth level displayed when `svo_wireframe` is enabled.
    #[inspect(range(min = 0, max = 12, step = 1))]
    pub svo_wireframe_depth: u32,
    /// When `true`, the GPU octree buffer uses popcount-packed Block-DAG indexing
    /// (`first_child + countOneBits(mask & ((1 << ci) - 1))`) instead of 8-slot
    /// direct indexing (`first_child + ci`).
    pub compact_dag: bool,
    /// Internal ray-march resolution multiplier in `[0.25, 1.0]`
    /// (e.g. `0.25`, `0.5`, `0.75`, `1.0`). Blit and depth bridge automatically
    /// upscale to the swapchain `ViewTarget`.
    #[inspect(slider(min = 0.25, max = 1.0, step = 0.05))]
    pub render_scale: f32,
}

impl Default for VoxelRenderSettings {
    fn default() -> Self {
        Self {
            shadow_rays: true,
            reflection_rays: true,
            lod_enabled: true,
            lod_threshold: 2.0,
            lod_softness: 0.5,
            secondary_lod_bias: 2.5,
            debug_view_mode: DebugViewMode::Lit,
            split_screen_ratio: 0.0,
            svo_wireframe: false,
            svo_wireframe_depth: 5,
            compact_dag: false,
            render_scale: 1.0,
        }
    }
}

impl VoxelRenderSettings {
    /// Returns default settings tuned for software CPU rasterizers/ray-marchers
    /// (`DeviceType::Cpu`), or [`VoxelRenderSettings::default`] on hardware GPUs.
    pub fn default_for_adapter(is_software_cpu: bool) -> Self {
        if is_software_cpu {
            Self {
                render_scale: 0.45,
                shadow_rays: false,
                reflection_rays: false,
                lod_threshold: 3.0,
                ..Default::default()
            }
        } else {
            Self::default()
        }
    }
}

/// Hardware/software adapter profile detected at startup.
///
/// Inserted by [`VoxelRenderPlugin`] and updated once `RenderAdapterInfo`
/// becomes available on native targets.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoxelRenderAdapterProfile {
    pub is_software_cpu: bool,
}

/// Compute clamped internal ray-march buffer dimensions `(width, height) >= (1, 1)`
/// from physical window dimensions and a `render_scale` clamped to `[0.25, 1.0]`.
pub fn scaled_render_dimensions(
    physical_width: u32,
    physical_height: u32,
    render_scale: f32,
) -> (u32, u32) {
    let scale = if render_scale.is_finite() {
        render_scale.clamp(0.25, 1.0)
    } else {
        1.0
    };
    let w = ((physical_width as f32) * scale).round().max(1.0) as u32;
    let h = ((physical_height as f32) * scale).round().max(1.0) as u32;
    (w.max(1), h.max(1))
}

impl VoxelRenderSettings {
    /// Bitmask packed into `RayMarchUniformData::feature_flags`.
    pub fn feature_flags(&self) -> u32 {
        let mut flags = 0u32;
        if self.shadow_rays {
            flags |= 0x2;
        }
        if self.reflection_rays {
            flags |= 0x4;
        }
        if self.lod_enabled {
            flags |= 0x8;
        }
        if self.compact_dag {
            flags |= 0x10;
        }
        flags
    }
}

// ---------------------------------------------------------------------------
// Render graph node labels
// ---------------------------------------------------------------------------

/// Type-safe labels for the core voxel render-graph nodes.
#[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
pub enum VoxelRenderLabel {
    /// Direct SVO ray march — per-pixel colour and NDC depth output.
    SvoRayMarch,
    /// Copy NDC depth from storage buffer to hardware Depth32Float attachment.
    DepthBridge,
}

// ---------------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------------

/// Dynamic directional lighting settings consumed by the SVO ray-marcher.
///
/// Defaults match the legacy hardcoded sun direction/color so existing static
/// scenes and visual baselines are unchanged until a simulation clock overrides them.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct VoxelLightingSettings {
    /// Normalized world-space direction **toward** the primary sun/moon light.
    pub light_dir: Vec3,
    /// Linear RGB sun/moon color (multiplied by intensity).
    pub light_color: [f32; 3],
    /// Ambient brightness scale in `[0.0, 2.0]`.
    pub ambient_intensity: f32,
    /// Environment wind & atmospheric haze hook: `[wind_x, wind_z, time_secs, fog_density]`.
    pub env_wind_time: [f32; 4],
    /// Environment weather hook: `[rain_intensity, water_caustics_strength, pad0, pad1]`.
    pub env_weather: [f32; 4],
}

impl Default for VoxelLightingSettings {
    fn default() -> Self {
        Self {
            light_dir: Vec3::new(0.267, 0.802, 0.534).normalize(),
            light_color: [1.0, 0.98, 0.95],
            ambient_intensity: 1.0,
            env_wind_time: [0.0, 0.0, 0.0, 0.0],
            env_weather: [0.0, 0.0, 0.0, 0.0],
        }
    }
}

/// Registers SVO GPU upload, ray-march compute + blit, and hardware depth
/// bridge inside Bevy's `Core3d` sub-graph (`EndMainPass → SvoRayMarch → DepthBridge → Tonemapping`).
pub struct VoxelRenderPlugin;

impl Plugin for VoxelRenderPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.init_resource::<VoxelRenderAdapterProfile>();
        app.init_resource::<VoxelRenderSettings>();
        app.init_resource::<VoxelLightingSettings>();
        app.init_asset::<voxel_svo::VoxelVolumeAsset>();
        app.init_resource::<gpu::InstanceNodePool>();
        app.init_resource::<gpu::TlasStats>();
        app.add_plugins(upload::SvoUploadPlugin);

        bevy::asset::embedded_asset!(app, "depth_bridge.wgsl");
        bevy::asset::embedded_asset!(app, "svo_ray_march.wgsl");

        app.add_systems(
            PostUpdate,
            (
                gpu::svo_transform::init_svo_transform,
                gpu::svo_transform::update_svo_transform,
            )
                .chain(),
        );
        app.add_systems(
            PostUpdate,
            (
                gpu::instance_tlas::init_instance_tlas_buffers,
                gpu::instance_tlas::sync_instance_tlas_system,
                svo_ray_march::init_ray_march_buffers,
                svo_ray_march::init_ray_march_uniforms,
                svo_ray_march::update_ray_march_uniforms,
            )
                .chain()
                .after(bevy::transform::TransformSystems::Propagate)
                .after(bevy::camera::CameraUpdateSystems),
        );
        app.add_systems(
            PostUpdate,
            (
                depth_bridge::init_svo_depth_texture,
                depth_bridge::init_depth_bridge_uniforms,
                depth_bridge::update_depth_bridge_uniforms,
            )
                .chain()
                .after(bevy::transform::TransformSystems::Propagate)
                .after(bevy::camera::CameraUpdateSystems),
        );

        app.add_plugins(ExtractResourcePlugin::<gpu::SvoDoubleBuffer>::default())
            .add_plugins(ExtractResourcePlugin::<gpu::SvoTransformBuffer>::default())
            .add_plugins(ExtractResourcePlugin::<gpu::InstanceTlasGpuBuffers>::default())
            .add_plugins(ExtractResourcePlugin::<svo_ray_march::SvoRayMarchBuffers>::default())
            .add_plugins(ExtractResourcePlugin::<svo_ray_march::SvoRayMarchUniformBuffer>::default())
            .add_plugins(ExtractResourcePlugin::<depth_bridge::SvoDepthTexture>::default())
            .add_plugins(ExtractResourcePlugin::<depth_bridge::DepthBridgeUniformBuffer>::default());

        #[cfg(not(target_arch = "wasm32"))]
        app.add_systems(Update, check_render_adapter_system);

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };

        render_app.add_systems(
            Render,
            (
                svo_ray_march::queue_ray_march_pipelines,
                svo_ray_march::rebuild_ray_march_bind_groups,
            )
                .chain()
                .in_set(RenderSystems::Queue),
        );
        render_app.add_systems(
            Render,
            (
                depth_bridge::queue_depth_bridge_pipeline,
                depth_bridge::rebuild_depth_bridge_bind_group,
            )
                .chain()
                .in_set(RenderSystems::Queue),
        );

        let svo_ray_march_node =
            SvoRayMarchNode::from_world(render_app.world_mut());

        let mut graph = render_app.world_mut().resource_mut::<RenderGraph>();
        let core3d = graph.sub_graph_mut(Core3d);

        core3d.add_node(VoxelRenderLabel::SvoRayMarch, svo_ray_march_node);
        core3d.add_node(
            VoxelRenderLabel::DepthBridge,
            DepthBridgeNode::default(),
        );

        core3d.add_node_edge(
            Node3d::EndMainPass,
            VoxelRenderLabel::SvoRayMarch,
        );
        core3d.add_node_edge(
            VoxelRenderLabel::SvoRayMarch,
            VoxelRenderLabel::DepthBridge,
        );
        core3d.add_node_edge(
            VoxelRenderLabel::DepthBridge,
            Node3d::Tonemapping,
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn check_render_adapter_system(
    mut checked_adapter: Local<bool>,
    adapter_info: Option<Res<bevy::render::renderer::RenderAdapterInfo>>,
    mut profile: ResMut<VoxelRenderAdapterProfile>,
    mut settings: ResMut<VoxelRenderSettings>,
) {
    if *checked_adapter {
        return;
    }
    let Some(info) = adapter_info else {
        return;
    };
    *checked_adapter = true;

    if info.device_type == wgpu::DeviceType::Cpu {
        profile.is_software_cpu = true;
        bevy::log::warn!(
            "Software GPU adapter detected ({} / {:?}). Stepping down initial VoxelRenderSettings (render_scale=0.45, reflection_rays=false, shadow_rays=false) for interactive CPU ray-marching.",
            info.name,
            info.backend,
        );
        settings.render_scale = settings.render_scale.min(0.45);
        settings.reflection_rays = false;
        settings.shadow_rays = false;
        settings.lod_threshold = settings.lod_threshold.max(3.0);
    } else {
        profile.is_software_cpu = false;
        bevy::log::info!(
            "Hardware GPU adapter active: {} ({:?}, {:?})",
            info.name,
            info.device_type,
            info.backend,
        );
    }
}

// ---------------------------------------------------------------------------
// Static WGSL validation tests (Layer C)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod shader_validation_tests {
    use naga::valid::{
        Capabilities,
        ValidationFlags,
        Validator,
    };

    fn assert_wgsl_valid(
        name: &str,
        source: &str,
    ) {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("WGSL parse failed for {name}:\n{}", e.emit_to_string(source)));
        let mut validator =
            Validator::new(ValidationFlags::all(), Capabilities::all());
        validator
            .validate(&module)
            .unwrap_or_else(|e| panic!("WGSL validation failed for {name}:\n{}", e.emit_to_string(source)));
    }

    #[test]
    fn svo_ray_march_wgsl_is_valid() {
        assert_wgsl_valid(
            "svo_ray_march.wgsl",
            include_str!("svo_ray_march.wgsl"),
        );
    }

    #[test]
    fn depth_bridge_wgsl_is_valid() {
        assert_wgsl_valid("depth_bridge.wgsl", include_str!("depth_bridge.wgsl"));
    }

    #[test]
    fn render_settings_feature_flags_match_shader_bits() {
        let s = super::VoxelRenderSettings {
            shadow_rays: false,
            reflection_rays: true,
            lod_enabled: true,
            compact_dag: true,
            ..Default::default()
        };
        assert_eq!(s.feature_flags(), 0x4 | 0x8 | 0x10);
    }
}
