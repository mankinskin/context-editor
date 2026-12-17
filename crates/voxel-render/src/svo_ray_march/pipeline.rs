use super::*;

/// Compute bind group layout matching `svo_ray_march.wgsl` group(0).
fn compute_bind_group_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor::new(
        "bgl_svo_ray_march_compute",
        &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 3,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 4,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::StorageTexture {
                    access: StorageTextureAccess::WriteOnly,
                    format: TextureFormat::Rgba16Float,
                    view_dimension: TextureViewDimension::D2,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 5,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 6,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 7,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 8,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    )
}

/// Empty placeholder layout for group 0 in the blit pipeline.
fn blit_dummy_group0_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor::new("bgl_svo_blit_group0_empty", &[])
}

/// Blit bind group layout matching `svo_ray_march.wgsl` group(1).
fn blit_bind_group_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor::new(
        "bgl_svo_ray_march_blit",
        &[BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: false },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    )
}

/// Cached compute pipeline for the ray march dispatch.
#[derive(Resource)]
pub struct SvoRayMarchComputePipeline(pub CachedComputePipelineId);

/// Cached render pipeline for the blit pass.
#[derive(Resource)]
pub struct SvoRayMarchBlitPipeline(pub CachedRenderPipelineId);

/// Pre-built compute bind group (rebuilt each frame because buffers can resize).
#[derive(Resource)]
pub struct SvoRayMarchComputeBindGroup(pub BindGroup);

/// Pre-built blit bind group (rebuilt each frame because buffers can resize).
/// Holds group 1 followed by the required empty group 0.
#[derive(Resource)]
pub struct SvoRayMarchBlitBindGroup(pub BindGroup, pub BindGroup);

/// Queue both pipelines for compilation once the primary `Camera3d` view
/// target is available, matching its color format and MSAA sample count.
pub fn queue_ray_march_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    asset_server: Res<AssetServer>,
    existing_cmp: Option<Res<SvoRayMarchComputePipeline>>,
    existing_blit: Option<Res<SvoRayMarchBlitPipeline>>,
    views: Query<(&ViewTarget, &Msaa), With<Camera3d>>,
) {
    let shader = asset_server
        .load("embedded://voxel_render/svo_ray_march.wgsl");

    if existing_cmp.is_none() {
        let id =
            pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
                label: Some("svo_ray_march_compute".into()),
                layout: vec![compute_bind_group_layout()],
                push_constant_ranges: vec![],
                shader: shader.clone(),
                shader_defs: vec![],
                entry_point: Some("ray_march_main".into()),
                zero_initialize_workgroup_memory: true,
            });
        commands.insert_resource(SvoRayMarchComputePipeline(id));
    }

    if existing_blit.is_none() {
        let Ok((view_target, msaa)) = views.single() else {
            return;
        };
        let id =
            pipeline_cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("svo_ray_march_blit".into()),
                layout: vec![
                    blit_dummy_group0_layout(),
                    blit_bind_group_layout(),
                ],
                push_constant_ranges: vec![],
                vertex: VertexState {
                    shader: shader.clone(),
                    shader_defs: vec![],
                    entry_point: Some("blit_vs".into()),
                    buffers: vec![],
                },
                fragment: Some(FragmentState {
                    shader,
                    shader_defs: vec![],
                    entry_point: Some("blit_fs".into()),
                    targets: vec![Some(ColorTargetState {
                        format: view_target.main_texture_format(),
                        blend: Some(BlendState {
                            color: BlendComponent {
                                src_factor: BlendFactor::One,
                                dst_factor: BlendFactor::Zero,
                                operation: BlendOperation::Add,
                            },
                            alpha: BlendComponent::OVER,
                        }),
                        write_mask: ColorWrites::ALL,
                    })],
                }),
                primitive: PrimitiveState::default(),
                depth_stencil: None,
                multisample: MultisampleState {
                    count: msaa.samples(),
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                zero_initialize_workgroup_memory: false,
            });
        commands.insert_resource(SvoRayMarchBlitPipeline(id));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ComputeBindGroupKey {
    svo: BufferId,
    uniforms: BufferId,
    svo_tf: BufferId,
    depth: BufferId,
    color_view: TextureViewId,
    page_table: BufferId,
    instance_node_pool: BufferId,
    instances: BufferId,
    tlas_nodes: BufferId,
}

/// Rebuild both bind groups only when bound buffer/texture view IDs change.
pub fn rebuild_ray_march_bind_groups(
    mut commands: Commands,
    device: Res<RenderDevice>,
    pipeline_cache: Res<PipelineCache>,
    rm_buffers: Option<Res<SvoRayMarchBuffers>>,
    rm_uniforms: Option<Res<SvoRayMarchUniformBuffer>>,
    svo: Option<Res<SvoDoubleBuffer>>,
    svo_tf: Option<Res<SvoTransformBuffer>>,
    page_table_buf: Option<Res<SvoPageTableBuffer>>,
    instance_tlas: Option<Res<InstanceTlasGpuBuffers>>,
    existing_compute: Option<Res<SvoRayMarchComputeBindGroup>>,
    existing_blit: Option<Res<SvoRayMarchBlitBindGroup>>,
    mut cached_compute_key: Local<Option<ComputeBindGroupKey>>,
    mut cached_blit_view: Local<Option<TextureViewId>>,
) {
    let Some(rm_buffers) = rm_buffers else { return };
    let Some(rm_uniforms) = rm_uniforms else {
        return;
    };
    let Some(svo) = svo else { return };
    let Some(svo_tf) = svo_tf else { return };
    let Some(instance_tlas) = instance_tlas else {
        return;
    };

    let page_table_buffer = page_table_buf
        .as_ref()
        .map(|page_table| &page_table.buffer)
        .unwrap_or_else(|| svo.read_source());

    let compute_key = ComputeBindGroupKey {
        svo: svo.read_source().id(),
        uniforms: rm_uniforms.0.id(),
        svo_tf: svo_tf.0.id(),
        depth: rm_buffers.depth.id(),
        color_view: rm_buffers.color_view.id(),
        page_table: page_table_buffer.id(),
        instance_node_pool: instance_tlas.node_pool.id(),
        instances: instance_tlas.instances.id(),
        tlas_nodes: instance_tlas.tlas_nodes.id(),
    };

    if existing_compute.is_none() || *cached_compute_key != Some(compute_key) {
        let layout =
            pipeline_cache.get_bind_group_layout(&compute_bind_group_layout());
        let bind_group = device.create_bind_group(
            "bg_svo_ray_march_compute",
            &layout,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: svo.read_source().as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: rm_uniforms.0.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: svo_tf.0.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: rm_buffers.depth.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::TextureView(
                        &rm_buffers.color_view,
                    ),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: page_table_buffer.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 6,
                    resource: instance_tlas.node_pool.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 7,
                    resource: instance_tlas.instances.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 8,
                    resource: instance_tlas.tlas_nodes.as_entire_binding(),
                },
            ],
        );
        commands.insert_resource(SvoRayMarchComputeBindGroup(bind_group));
        *cached_compute_key = Some(compute_key);
    }

    let blit_view_id = rm_buffers.color_view.id();
    if existing_blit.is_none() || *cached_blit_view != Some(blit_view_id) {
        let layout =
            pipeline_cache.get_bind_group_layout(&blit_bind_group_layout());
        let bind_group = device.create_bind_group(
            "bg_svo_ray_march_blit",
            &layout,
            &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(&rm_buffers.color_view),
            }],
        );
        let empty_group = if let Some(existing) = existing_blit.as_ref() {
            existing.1.clone()
        } else {
            let empty_layout = pipeline_cache
                .get_bind_group_layout(&blit_dummy_group0_layout());
            device.create_bind_group(
                "bg_svo_blit_group0_empty",
                &empty_layout,
                &[],
            )
        };
        commands.insert_resource(SvoRayMarchBlitBindGroup(
            bind_group,
            empty_group,
        ));
        *cached_blit_view = Some(blit_view_id);
    }
}
