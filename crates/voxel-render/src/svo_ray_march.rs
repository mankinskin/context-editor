//! SVO Ray March — compute node for Phase 1b.
//!
//! Dispatches `svo_ray_march.wgsl` to trace world-space rays against the GPU
//! SVO, then blits the result to the view target (swapchain surface).
//!
//! ## Pipeline overview
//!
//! The node runs two GPU passes per frame (when the ray-march toggle is active):
//!
//! 1. **Compute pass** (`ray_march_main`) — writes RGBA + depth per pixel into
//!    `SvoRayMarchBuffers::{color, depth}`.
//! 2. **Blit render pass** (`blit_vs` / `blit_fs`) — copies the RGBA buffer to
//!    the camera's `ViewTarget` (swapchain surface).
//!
//! ## Bind group layouts
//!
//! **Compute (group 0)**
//!
//! | Binding | Type | Content |
//! |---------|------|---------|
//! | 0 | `storage<read>` | `octree: array<vec2u>` — SVO front buffer |
//! | 1 | `uniform` | `RayMarchUniforms` |
//! | 2 | `uniform` | `SvoTransform` |
//! | 3 | `storage<read_write>` | `depth_buffer: array<f32>` |
//! | 4 | `storage<read_write>` | `color_buffer: array<f32>` (4 f32 per pixel) |
//!
//! **Blit (group 1)**
//!
//! | Binding | Type | Content |
//! |---------|------|---------|
//! | 0 | `storage<read>` | `blit_color_buf: array<f32>` |
//! | 1 | `uniform` | `RayMarchUniforms` (same buffer, rebound at 1) |

use bevy::{
    prelude::*,
    render::{
        extract_resource::ExtractResource,
        render_graph::{
            Node,
            NodeRunError,
            RenderGraphContext,
        },
        render_resource::{
            BindGroup,
            BindGroupEntry,
            BindGroupLayoutDescriptor,
            BindGroupLayoutEntry,
            BindingResource,
            BindingType,
            BlendComponent,
            BlendFactor,
            BlendOperation,
            BlendState,
            Buffer,
            BufferBindingType,
            BufferDescriptor,
            BufferId,
            BufferUsages,
            CachedComputePipelineId,
            CachedRenderPipelineId,
            ColorTargetState,
            ColorWrites,
            ComputePassDescriptor,
            ComputePipelineDescriptor,
            Extent3d,
            FragmentState,
            MultisampleState,
            PipelineCache,
            PrimitiveState,
            RenderPassDescriptor,
            RenderPipelineDescriptor,
            ShaderStages,
            StorageTextureAccess,
            Texture,
            TextureDescriptor,
            TextureDimension,
            TextureFormat,
            TextureSampleType,
            TextureUsages,
            TextureView,
            TextureViewDescriptor,
            TextureViewDimension,
            TextureViewId,
            VertexState,
        },
        renderer::{
            RenderContext,
            RenderDevice,
            RenderQueue,
        },
        view::ViewTarget,
    },
};
use bytemuck::{
    Pod,
    Zeroable,
};

use crate::{
    gpu::{
        instance_tlas::InstanceTlasGpuBuffers,
        svo_transform::SvoTransformBuffer,
        SvoDoubleBuffer,
        SvoPageTableBuffer,
    },
    VoxelRenderSettings,
};

mod node;
mod pipeline;
#[cfg(test)]
mod tests;

pub use node::SvoRayMarchNode;
pub use pipeline::{
    queue_ray_march_pipelines,
    rebuild_ray_march_bind_groups,
    SvoRayMarchBlitBindGroup,
    SvoRayMarchBlitPipeline,
    SvoRayMarchComputeBindGroup,
    SvoRayMarchComputePipeline,
};

// Per-frame counter incremented each time ray march uniforms are written.
static FRAME_COUNTER: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

// ---------------------------------------------------------------------------
// Uniform data (matches WGSL `RayMarchUniforms`)
// ---------------------------------------------------------------------------

/// Ray march uniforms: 144 bytes packed for GPU (buffer rounded up to 256 for alignment).
const RAY_MARCH_UNIFORM_SIZE: u64 = 256; // round up to uniform alignment

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
pub struct RayMarchUniformData {
    pub inv_view_proj: [f32; 16], // 64 bytes
    pub view_proj: [f32; 16],     // 64 bytes — Phase 3a: for NDC depth output
    pub camera_pos: [f32; 3],     // 12 bytes
    pub cot_half_fov: f32,        //  4 bytes
    pub resolution: [f32; 2],     //  8 bytes
    pub screen_width: u32,        //  4 bytes
    pub frame_index: u32,         //  4 bytes — Phase 4b: temporal noise seed
    pub light_dir: [f32; 3],      // 12 bytes
    pub split_screen_ratio: f32,  //  4 bytes — 0.0 = full debug, >0 = Lit left / Debug right
    pub light_color: [f32; 3],    // 12 bytes
    pub max_bounces: u32,         //  4 bytes
    pub max_shadow_dist: f32,     //  4 bytes
    pub feature_flags: u32, //  4 bytes (bit1=shadow, bit2=reflect, bit3=lod, bit4=compact_svo, bit5=ortho)
    pub lod_threshold: f32, //  4 bytes — Phase 4b: screen-px size below which LOD stops
    pub lod_softness: f32, //  4 bytes — Phase 4b: soft-band half-width in pixels
    pub debug_view_mode: u32, // 4 bytes — 0=Lit, 1=Normals, 2=Depth, 3=Steps, 4=LOD
    pub instance_count: u32,  // 4 bytes — active dynamic VoxelVolumeInstance count
    pub secondary_lod_bias: f32, // 4 bytes — cone-widening multiplier for secondary rays
    pub _pad3: u32,           // 4 bytes (alignment pad to 16-byte boundary)
    /// `[wind_x, wind_z, time_secs, fog_density]`
    pub env_wind_time: [f32; 4], // 16 bytes
    /// `[rain_intensity, water_caustics_strength, pad0, pad1]`
    pub env_weather: [f32; 4],   // 16 bytes
} // total: 256 bytes

const _: () = assert!(
    std::mem::size_of::<RayMarchUniformData>() == 256,
    "RayMarchUniformData must be 256 bytes"
);
const _: () = assert!(
    std::mem::size_of::<RayMarchUniformData>() % 16 == 0,
    "RayMarchUniformData must be 16-byte aligned"
);

// ---------------------------------------------------------------------------
// Per-frame output buffers (colour + depth)
// ---------------------------------------------------------------------------

/// GPU outputs written by the ray march compute shader each frame.
///
/// * `color_texture` / `color_view`: `rgba16float` 2D storage texture written
///   directly via `textureStore` and sampled via `textureLoad` in the blit pass.
/// * `depth`: 1 × f32 per pixel — NDC depth for `DepthBridgeNode`.
///
/// Resized whenever the window dimensions change.
#[derive(Resource, Clone)]
pub struct SvoRayMarchBuffers {
    pub color_texture: Texture,
    pub color_view: TextureView,
    pub depth: Buffer,
    pub width: u32,
    pub height: u32,
}

impl ExtractResource for SvoRayMarchBuffers {
    type Source = SvoRayMarchBuffers;
    fn extract_resource(source: &Self::Source) -> Self {
        source.clone()
    }
}

impl SvoRayMarchBuffers {
    pub fn new(
        device: &RenderDevice,
        width: u32,
        height: u32,
    ) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let pixels = (w as u64) * (h as u64);
        let color_texture = device.create_texture(&TextureDescriptor {
            label: Some("svo_ray_march_color_tex"),
            size: Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::STORAGE_BINDING
                | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let color_view =
            color_texture.create_view(&TextureViewDescriptor::default());
        Self {
            color_texture,
            color_view,
            depth: device.create_buffer(&BufferDescriptor {
                label: Some("svo_ray_march_depth"),
                size: pixels * 4, // 1 × f32
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            width: w,
            height: h,
        }
    }
}

/// Create (or recreate on resize / render_scale change) the ray march output buffers.
pub fn init_ray_march_buffers(
    mut commands: Commands,
    device: Option<Res<RenderDevice>>,
    existing: Option<Res<SvoRayMarchBuffers>>,
    settings: Option<Res<VoxelRenderSettings>>,
    windows: Query<&Window>,
) {
    let Some(device) = device else { return };
    let Ok(window) = windows.single() else { return };
    let scale = settings.map_or(1.0, |s| s.render_scale);
    let (w, h) = crate::scaled_render_dimensions(
        window.physical_width(),
        window.physical_height(),
        scale,
    );

    if let Some(buf) = &existing {
        if buf.width == w && buf.height == h {
            return; // size unchanged
        }
    }
    commands.insert_resource(SvoRayMarchBuffers::new(&device, w, h));
}

// ---------------------------------------------------------------------------
// Uniform buffer resource
// ---------------------------------------------------------------------------

/// GPU uniform buffer for the ray march parameters.
#[derive(Resource, Clone)]
pub struct SvoRayMarchUniformBuffer(pub Buffer);

impl ExtractResource for SvoRayMarchUniformBuffer {
    type Source = SvoRayMarchUniformBuffer;
    fn extract_resource(source: &Self::Source) -> Self {
        source.clone()
    }
}

impl SvoRayMarchUniformBuffer {
    pub fn new(device: &RenderDevice) -> Self {
        Self(device.create_buffer(&BufferDescriptor {
            label: Some("svo_ray_march_uniforms"),
            size: RAY_MARCH_UNIFORM_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }))
    }
}

/// Create the uniform buffer once.
pub fn init_ray_march_uniforms(
    mut commands: Commands,
    device: Option<Res<RenderDevice>>,
    existing: Option<Res<SvoRayMarchUniformBuffer>>,
) {
    if existing.is_some() {
        return;
    }
    let Some(device) = device else { return };
    commands.insert_resource(SvoRayMarchUniformBuffer::new(&device));
}

/// Write per-frame camera + viewport uniforms.
pub fn update_ray_march_uniforms(
    camera_query: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    windows: Query<&Window>,
    render_queue: Option<Res<RenderQueue>>,
    uniform_buf: Option<Res<SvoRayMarchUniformBuffer>>,
    settings: Option<Res<VoxelRenderSettings>>,
    lighting: Option<Res<crate::VoxelLightingSettings>>,
    instance_tlas: Option<Res<InstanceTlasGpuBuffers>>,
) {
    let Some(render_queue) = render_queue else {
        return;
    };
    let Some(uniform_buf) = uniform_buf else {
        return;
    };
    let Ok((tf, proj)) = camera_query.single() else {
        return;
    };
    let Ok(window) = windows.single() else { return };
    let settings = settings
        .map(|s| *s)
        .unwrap_or_default();

    let cam_world = tf.to_matrix();
    let view_mat = cam_world.inverse();
    let proj_mat = proj.get_clip_from_view();
    let vp_mat = proj_mat * view_mat; // view_proj (used for NDC depth)
    // Factored inverse avoids f32 precision loss from inverting (proj * view)
    // when the camera is at large world coordinates (~2048) with infinite-Z.
    let inv_vp = cam_world * proj_mat.inverse();
    let cam_pos = tf.translation();

    let (scaled_w, scaled_h) = crate::scaled_render_dimensions(
        window.physical_width(),
        window.physical_height(),
        settings.render_scale,
    );
    let width = scaled_w as f32;
    let height = scaled_h as f32;

    // Derive cot_half_fov from the projection matrix.
    // For a symmetric perspective: cot_half_fov_y = proj[1][1]
    let cot_half_fov = proj_mat.y_axis.y.abs().max(1e-4);
    let mut feature_flags = settings.feature_flags();
    if matches!(proj, Projection::Orthographic(_)) {
        feature_flags |= 0x20; // FEAT_ORTHO
    }

    let lighting = lighting.map(|l| *l).unwrap_or_default();
    let light_dir = lighting.light_dir.normalize_or_zero();
    let light_dir_arr = if light_dir.length_squared() > 1e-4 {
        [light_dir.x, light_dir.y, light_dir.z]
    } else {
        [0.267, 0.802, 0.534]
    };

    let data = RayMarchUniformData {
        inv_view_proj: inv_vp.to_cols_array(),
        view_proj: vp_mat.to_cols_array(),
        camera_pos: [cam_pos.x, cam_pos.y, cam_pos.z],
        cot_half_fov,
        resolution: [width, height],
        screen_width: scaled_w,
        frame_index: FRAME_COUNTER
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        light_dir: light_dir_arr,
        split_screen_ratio: settings.split_screen_ratio.clamp(0.0, 1.0),
        light_color: lighting.light_color,
        max_bounces: 2,
        max_shadow_dist: 200.0,
        feature_flags,
        lod_threshold: settings.lod_threshold,
        lod_softness: settings.lod_softness,
        debug_view_mode: settings.debug_view_mode as u32,
        instance_count: instance_tlas.map_or(0, |b| b.instance_count),
        secondary_lod_bias: settings.secondary_lod_bias.clamp(1.0, 8.0),
        _pad3: 0,
        env_wind_time: lighting.env_wind_time,
        env_weather: lighting.env_weather,
    };

    render_queue.write_buffer(&uniform_buf.0, 0, bytemuck::bytes_of(&data));
}
