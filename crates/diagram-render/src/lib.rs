//! `diagram-render` — Shared 3D line, debug vector, AABB, circle, and X-ray
//! gizmo renderer integrated after `voxel_render::VoxelRenderLabel::DepthBridge`.

pub mod buffer;

pub use buffer::{
    DiagramDrawBuffer,
    DiagramVertex,
};

use bevy::{
    core_pipeline::core_3d::graph::{
        Core3d,
        Node3d,
    },
    prelude::*,
    render::{
        extract_resource::{
            ExtractResource,
            ExtractResourcePlugin,
        },
        render_graph::{
            Node,
            NodeRunError,
            RenderGraph,
            RenderGraphContext,
            RenderLabel,
        },
        render_resource::{
            BindGroup,
            BindGroupEntry,
            BindGroupLayoutDescriptor,
            BindGroupLayoutEntry,
            BindingType,
            BlendState,
            Buffer,
            BufferBindingType,
            BufferDescriptor,
            BufferUsages,
            CachedRenderPipelineId,
            ColorTargetState,
            ColorWrites,
            CompareFunction,
            DepthBiasState,
            DepthStencilState,
            FragmentState,
            LoadOp,
            MultisampleState,
            Operations,
            PipelineCache,
            PrimitiveState,
            PrimitiveTopology,
            RenderPassDepthStencilAttachment,
            RenderPassDescriptor,
            RenderPipelineDescriptor,
            ShaderStages,
            StencilState,
            StoreOp,
            TextureFormat,
            VertexAttribute,
            VertexFormat,
            VertexState,
            VertexStepMode,
        },
        renderer::{
            RenderContext,
            RenderDevice,
            RenderQueue,
        },
        view::{
            ViewDepthTexture,
            ViewTarget,
        },
        Render,
        RenderApp,
        RenderSystems,
    },
};
#[cfg(feature = "voxel-depth-bridge")]
use voxel_render::{
    depth_bridge::SvoDepthTexture,
    VoxelRenderLabel,
};

/// Maximum vertices per pass (depth-tested or X-ray) per frame.
pub const MAX_DIAGRAM_VERTICES: usize = 65_536;

const DIAGRAM_UNIFORM_SIZE: u64 = 80; // mat4x4f (64) + vec3f camera_pos (12) + pad (4)

/// Render-graph label for the shared 3D diagram & X-ray gizmo pass.
#[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
pub enum DiagramRenderLabel {
    DiagramLines,
}

/// GPU buffers extracted to the render world each frame.
#[derive(Resource, Clone)]
pub struct DiagramGpuBuffers {
    pub depth_vertex_buf: Buffer,
    pub xray_vertex_buf: Buffer,
    pub uniform_buf: Buffer,
    pub depth_vertex_count: u32,
    pub xray_vertex_count: u32,
}

impl ExtractResource for DiagramGpuBuffers {
    type Source = DiagramGpuBuffers;

    fn extract_resource(source: &Self::Source) -> Self {
        source.clone()
    }
}

#[derive(Resource)]
struct DiagramRenderPipelines {
    depth_pipeline: CachedRenderPipelineId,
    xray_pipeline: CachedRenderPipelineId,
}

#[derive(Resource)]
struct DiagramBindGroup(BindGroup);

fn init_diagram_buffers(
    mut commands: Commands,
    device: Option<Res<RenderDevice>>,
    existing: Option<Res<DiagramGpuBuffers>>,
) {
    if existing.is_some() {
        return;
    }
    let Some(device) = device else { return };
    let vtx_bytes =
        (MAX_DIAGRAM_VERTICES * core::mem::size_of::<DiagramVertex>()) as u64;

    let depth_vertex_buf = device.create_buffer(&BufferDescriptor {
        label: Some("diagram_depth_vertices"),
        size: vtx_bytes,
        usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let xray_vertex_buf = device.create_buffer(&BufferDescriptor {
        label: Some("diagram_xray_vertices"),
        size: vtx_bytes,
        usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let uniform_buf = device.create_buffer(&BufferDescriptor {
        label: Some("diagram_uniforms"),
        size: DIAGRAM_UNIFORM_SIZE,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    commands.insert_resource(DiagramGpuBuffers {
        depth_vertex_buf,
        xray_vertex_buf,
        uniform_buf,
        depth_vertex_count: 0,
        xray_vertex_count: 0,
    });
}

fn upload_diagram_data(
    mut draw_buf: ResMut<DiagramDrawBuffer>,
    gpu_bufs: Option<ResMut<DiagramGpuBuffers>>,
    camera_query: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    render_queue: Option<Res<RenderQueue>>,
) {
    let Some(render_queue) = render_queue else {
        draw_buf.clear();
        return;
    };
    let Some(mut gpu_bufs) = gpu_bufs else {
        draw_buf.clear();
        return;
    };

    let depth_slice = &draw_buf.depth_vertices
        [..draw_buf.depth_vertices.len().min(MAX_DIAGRAM_VERTICES)];
    let xray_slice = &draw_buf.xray_vertices
        [..draw_buf.xray_vertices.len().min(MAX_DIAGRAM_VERTICES)];

    gpu_bufs.depth_vertex_count = depth_slice.len() as u32;
    gpu_bufs.xray_vertex_count = xray_slice.len() as u32;

    if !depth_slice.is_empty() {
        render_queue.write_buffer(
            &gpu_bufs.depth_vertex_buf,
            0,
            bytemuck::cast_slice(depth_slice),
        );
    }
    if !xray_slice.is_empty() {
        render_queue.write_buffer(
            &gpu_bufs.xray_vertex_buf,
            0,
            bytemuck::cast_slice(xray_slice),
        );
    }

    if !depth_slice.is_empty() || !xray_slice.is_empty() {
        if let Ok((tf, proj)) = camera_query.single() {
            // Camera-relative view-projection: subtract camera_pos in the
            // vertex shader before rotating/projecting to eliminate f32
            // jitter at large world coordinates (~2048).
            let (_scale, rot, cam_pos) = tf.to_scale_rotation_translation();
            let view_rel = Mat4::from_quat(rot.inverse());
            let vp_rel = proj.get_clip_from_view() * view_rel;
            let mut data = [0.0f32; 20];
            data[..16].copy_from_slice(&vp_rel.to_cols_array());
            data[16] = cam_pos.x;
            data[17] = cam_pos.y;
            data[18] = cam_pos.z;
            render_queue.write_buffer(
                &gpu_bufs.uniform_buf,
                0,
                bytemuck::cast_slice(&data),
            );
        }
    }

    draw_buf.clear();
}

fn diagram_bind_group_layout_descriptor() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor::new(
        "diagram_lines_bgl",
        &[BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::VERTEX,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: core::num::NonZeroU64::new(
                    DIAGRAM_UNIFORM_SIZE,
                ),
            },
            count: None,
        }],
    )
}

fn queue_diagram_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    asset_server: Res<AssetServer>,
    existing: Option<Res<DiagramRenderPipelines>>,
    views: Query<&ViewTarget, With<Camera3d>>,
) {
    if existing.is_some() {
        return;
    }
    let Ok(view_target) = views.single() else {
        return;
    };
    let shader =
        asset_server.load("embedded://diagram_render/diagram_lines.wgsl");
    let bgl = diagram_bind_group_layout_descriptor();
    let vertex_layout = bevy::mesh::VertexBufferLayout {
        array_stride: core::mem::size_of::<DiagramVertex>() as u64,
        step_mode: VertexStepMode::Vertex,
        attributes: vec![
            VertexAttribute {
                format: VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            VertexAttribute {
                format: VertexFormat::Float32x4,
                offset: 12,
                shader_location: 1,
            },
        ],
    };

    let make_desc = |label: &'static str, depth_stencil: Option<DepthStencilState>| {
        RenderPipelineDescriptor {
            label: Some(label.into()),
            layout: vec![bgl.clone()],
            push_constant_ranges: vec![],
            vertex: VertexState {
                shader: shader.clone(),
                shader_defs: vec![],
                entry_point: Some("vs_main".into()),
                buffers: vec![vertex_layout.clone()],
            },
            primitive: PrimitiveState {
                topology: PrimitiveTopology::LineList,
                ..default()
            },
            depth_stencil,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                shader_defs: vec![],
                entry_point: Some("fs_main".into()),
                targets: vec![Some(ColorTargetState {
                    format: view_target.main_texture_format(),
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            zero_initialize_workgroup_memory: false,
        }
    };

    let depth_pipeline = pipeline_cache.queue_render_pipeline(make_desc(
        "diagram_lines_depth_pipeline",
        Some(DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: false,
            depth_compare: CompareFunction::GreaterEqual,
            stencil: StencilState::default(),
            bias: DepthBiasState::default(),
        }),
    ));
    let xray_pipeline = pipeline_cache.queue_render_pipeline(make_desc(
        "diagram_lines_xray_pipeline",
        None,
    ));

    commands.insert_resource(DiagramRenderPipelines {
        depth_pipeline,
        xray_pipeline,
    });
}

fn rebuild_diagram_bind_group(
    mut commands: Commands,
    device: Res<RenderDevice>,
    buffers: Option<Res<DiagramGpuBuffers>>,
    existing: Option<Res<DiagramBindGroup>>,
) {
    if existing.is_some() {
        return;
    }
    let Some(buffers) = buffers else { return };
    let bgl = device.create_bind_group_layout(
        Some("diagram_lines_bgl"),
        &diagram_bind_group_layout_descriptor().entries,
    );
    let bg = device.create_bind_group(
        Some("diagram_lines_bg"),
        &bgl,
        &[BindGroupEntry {
            binding: 0,
            resource: buffers.uniform_buf.as_entire_binding(),
        }],
    );
    commands.insert_resource(DiagramBindGroup(bg));
}

struct DiagramRenderNode {
    view_query:
        QueryState<(&'static ViewTarget, Option<&'static ViewDepthTexture>), With<Camera3d>>,
}

impl FromWorld for DiagramRenderNode {
    fn from_world(world: &mut World) -> Self {
        Self {
            view_query: world.query_filtered(),
        }
    }
}

impl Node for DiagramRenderNode {
    fn update(
        &mut self,
        world: &mut World,
    ) {
        self.view_query.update_archetypes(world);
    }

    fn run(
        &self,
        _graph: &mut RenderGraphContext,
        render_context: &mut RenderContext,
        world: &World,
    ) -> Result<(), NodeRunError> {
        let Some(pipelines) = world.get_resource::<DiagramRenderPipelines>()
        else {
            return Ok(());
        };
        let Some(bind_group) = world.get_resource::<DiagramBindGroup>() else {
            return Ok(());
        };
        let Some(pipeline_cache) = world.get_resource::<PipelineCache>() else {
            return Ok(());
        };
        let Some(buffers) = world.get_resource::<DiagramGpuBuffers>() else {
            return Ok(());
        };
        if buffers.depth_vertex_count == 0 && buffers.xray_vertex_count == 0 {
            return Ok(());
        }
        let binding = self.view_query.query_manual(world);
        let Ok((view_target, view_depth)) = binding.single() else {
            return Ok(());
        };

        // Pass 1: depth-tested lines (occluded by SVO DepthBridge if present,
        // otherwise by Bevy's standard ViewDepthTexture for mesh-only apps).
        if buffers.depth_vertex_count > 0 {
            if let Some(depth_pipe) =
                pipeline_cache.get_render_pipeline(pipelines.depth_pipeline)
            {
                let target_size = view_target.main_texture().size();
                #[cfg(feature = "voxel-depth-bridge")]
                let svo_depth_view = world
                    .get_resource::<SvoDepthTexture>()
                    .filter(|dt| {
                        dt.width == target_size.width
                            && dt.height == target_size.height
                    })
                    .map(|dt| &dt.view);
                #[cfg(not(feature = "voxel-depth-bridge"))]
                let svo_depth_view: Option<&bevy::render::render_resource::TextureView> = None;

                let depth_view = svo_depth_view.or_else(|| {
                    view_depth
                        .filter(|vd| {
                            let sz = vd.texture.size();
                            sz.width == target_size.width
                                && sz.height == target_size.height
                        })
                        .map(|vd| vd.view())
                });

                if let Some(depth_view) = depth_view {
                    let color_attachment =
                        view_target.get_unsampled_color_attachment();
                    let depth_attachment = RenderPassDepthStencilAttachment {
                        view: depth_view,
                        depth_ops: Some(Operations {
                            load: LoadOp::Load,
                            store: StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    };
                    let mut pass = render_context
                        .command_encoder()
                        .begin_render_pass(&RenderPassDescriptor {
                            label: Some("diagram_lines_depth_pass"),
                            color_attachments: &[Some(color_attachment)],
                            depth_stencil_attachment: Some(depth_attachment),
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        });
                    pass.set_pipeline(depth_pipe);
                    pass.set_bind_group(0, &bind_group.0, &[]);
                    pass.set_vertex_buffer(
                        0,
                        *buffers.depth_vertex_buf.slice(..),
                    );
                    pass.draw(0..buffers.depth_vertex_count, 0..1);
                }
            }
        }

        // Pass 2: X-ray lines (always on top).
        if buffers.xray_vertex_count > 0 {
            if let Some(xray_pipe) =
                pipeline_cache.get_render_pipeline(pipelines.xray_pipeline)
            {
                let color_attachment =
                    view_target.get_unsampled_color_attachment();
                let mut pass = render_context
                    .command_encoder()
                    .begin_render_pass(&RenderPassDescriptor {
                        label: Some("diagram_lines_xray_pass"),
                        color_attachments: &[Some(color_attachment)],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                pass.set_pipeline(xray_pipe);
                pass.set_bind_group(0, &bind_group.0, &[]);
                pass.set_vertex_buffer(0, *buffers.xray_vertex_buf.slice(..));
                pass.draw(0..buffers.xray_vertex_count, 0..1);
            }
        }

        Ok(())
    }
}

/// Registers the shared 3D diagram & X-ray gizmo renderer after
/// [`VoxelRenderLabel::DepthBridge`] and before [`Node3d::Tonemapping`].
///
/// Requires [`voxel_render::VoxelRenderPlugin`] to be added first.
pub struct DiagramRenderPlugin;

impl Plugin for DiagramRenderPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        bevy::asset::embedded_asset!(app, "diagram_lines.wgsl");

        app.init_resource::<DiagramDrawBuffer>();
        app.add_systems(
            PostUpdate,
            (init_diagram_buffers, upload_diagram_data)
                .chain()
                .after(bevy::transform::TransformSystems::Propagate)
                .after(bevy::camera::CameraUpdateSystems),
        );
        app.add_plugins(ExtractResourcePlugin::<DiagramGpuBuffers>::default());

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };

        render_app.add_systems(
            Render,
            (queue_diagram_pipelines, rebuild_diagram_bind_group)
                .chain()
                .in_set(RenderSystems::Queue),
        );

        let node = DiagramRenderNode::from_world(render_app.world_mut());
        let mut graph = render_app.world_mut().resource_mut::<RenderGraph>();
        let core3d = graph.sub_graph_mut(Core3d);
        core3d.add_node(DiagramRenderLabel::DiagramLines, node);

        #[cfg(feature = "voxel-depth-bridge")]
        let hooked_to_voxel =
            core3d.get_node_state(VoxelRenderLabel::DepthBridge).is_ok();
        #[cfg(not(feature = "voxel-depth-bridge"))]
        let hooked_to_voxel = false;

        if hooked_to_voxel {
            #[cfg(feature = "voxel-depth-bridge")]
            core3d.add_node_edge(
                VoxelRenderLabel::DepthBridge,
                DiagramRenderLabel::DiagramLines,
            );
        } else {
            core3d.add_node_edge(
                Node3d::EndMainPass,
                DiagramRenderLabel::DiagramLines,
            );
        }
        core3d.add_node_edge(
            DiagramRenderLabel::DiagramLines,
            Node3d::Tonemapping,
        );
    }
}

#[cfg(test)]
mod shader_tests {
    use naga::valid::{
        Capabilities,
        ValidationFlags,
        Validator,
    };

    #[test]
    fn diagram_lines_wgsl_is_valid() {
        let source = include_str!("diagram_lines.wgsl");
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| {
            panic!(
                "WGSL parse failed for diagram_lines.wgsl:\n{}",
                e.emit_to_string(source)
            )
        });
        let mut validator =
            Validator::new(ValidationFlags::all(), Capabilities::all());
        validator.validate(&module).unwrap_or_else(|e| {
            panic!(
                "WGSL validation failed for diagram_lines.wgsl:\n{}",
                e.emit_to_string(source)
            )
        });
    }
}
