// SPDX-License-Identifier: GPL-2.0-or-later

//! The string's render pass: lit ribbon, additive effects, and bloom.
//!
//! The scene is drawn into an HDR target. A half-resolution blur is added
//! back and tonemapped onto the swapchain. When the device cannot filter
//! `Rgba16Float`, the same scene is drawn straight to the swapchain.
//! The nebula, the ferrofluid, and accrete draw into that same HDR target, then
//! the caller runs [`StringPass::encode_bloom`].

use aether_string::Vec3;

use crate::mesh::{MAX_VERTICES, Mesh, Scene, Vertex};

/// Clear color of the idle field, and of the string's background.
pub(crate) const FIELD: wgpu::Color = wgpu::Color { r: 0.015, g: 0.016, b: 0.02, a: 1.0 };

const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];

const ADDITIVE: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// GPU resources for the quantum string.
pub(crate) struct StringPass {
    ribbon: wgpu::RenderPipeline,
    additive: wgpu::RenderPipeline,
    camera: wgpu::Buffer,
    camera_bind: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    depth: wgpu::TextureView,
    post: Option<Post>,
    size: (u32, u32),
}

impl StringPass {
    /// Creates the pipelines and, when the device allows it, the bloom targets.
    pub(crate) fn new(
        device: &wgpu::Device,
        adapter: &wgpu::Adapter,
        width: u32,
        height: u32,
        surface_format: wgpu::TextureFormat,
    ) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("string"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/string.wgsl").into()),
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("string-camera"),
            entries: &[buffer_entry(0, wgpu::ShaderStages::VERTEX)],
        });
        let camera = uniform_buffer(device, "string-camera", 64);
        let camera_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("string-camera"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera.as_entire_binding() }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("string"),
            bind_group_layouts: &[&camera_layout],
            push_constant_ranges: &[],
        });
        let post =
            bloom_supported(adapter).then(|| Post::new(device, width, height, surface_format));
        if post.is_none() {
            eprintln!("aether: bloom unavailable, drawing without it");
        }
        let scene_format =
            if post.is_some() { wgpu::TextureFormat::Rgba16Float } else { surface_format };
        Self {
            ribbon: scene_pipeline(device, &layout, &module, "fs_ribbon", scene_format, None, true),
            additive: scene_pipeline(
                device,
                &layout,
                &module,
                "fs_add",
                scene_format,
                Some(ADDITIVE),
                false,
            ),
            camera,
            camera_bind,
            vertices: vertex_buffer(device),
            depth: depth_view(device, width, height),
            post,
            size: (width.max(1), height.max(1)),
        }
    }

    /// Whether the bloom targets exist on this device.
    pub(crate) fn has_bloom(&self) -> bool {
        self.post.is_some()
    }

    /// The HDR scene target, when bloom is available.
    ///
    /// The nebula and the ferrofluid draw into this view, then the caller runs
    /// [`Self::encode_bloom`].
    pub(crate) fn hdr_view(&self) -> Option<wgpu::TextureView> {
        self.post.as_ref().map(|post| post.targets.hdr.clone())
    }

    /// Blurs `glow` out of the HDR target and tonemaps it onto `target`.
    pub(crate) fn encode_bloom(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        glow: f32,
    ) {
        self.draw_bloom(encoder, queue, target, glow);
    }

    /// Recreates the depth and bloom targets after a resize.
    pub(crate) fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.size = (width, height);
        self.depth = depth_view(device, width, height);
        if let Some(post) = &mut self.post {
            post.resize(device, width, height);
        }
    }

    /// Records the string, then bloom, into `target`.
    pub(crate) fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        scene: &Scene<'_>,
    ) {
        self.write_camera(queue, scene.eye);
        self.write_vertices(queue, &scene.mesh.vertices);
        if self.post.is_some() {
            self.draw_hdr(encoder, scene.mesh);
            self.draw_bloom(encoder, queue, target, scene.glow);
        } else {
            self.draw_scene(encoder, target, scene.mesh);
        }
    }

    fn write_camera(&self, queue: &wgpu::Queue, eye: Vec3) {
        let uniform = CameraUniform { view_proj: view_proj(eye, aspect(self.size)) };
        queue.write_buffer(&self.camera, 0, bytemuck::bytes_of(&uniform));
    }

    fn write_vertices(&self, queue: &wgpu::Queue, vertices: &[Vertex]) {
        if vertices.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(vertices);
        let capacity = usize::try_from(self.vertices.size()).unwrap_or(0);
        let end = bytes.len().min(capacity);
        if end > 0 {
            queue.write_buffer(&self.vertices, 0, &bytes[..end]);
        }
    }

    fn draw_hdr(&self, encoder: &mut wgpu::CommandEncoder, mesh: &Mesh) {
        let Some(hdr) = self.post.as_ref().map(|post| post.targets.hdr.clone()) else {
            return;
        };
        self.draw_scene(encoder, &hdr, mesh);
    }

    fn draw_bloom(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        glow: f32,
    ) {
        let Some(post) = &self.post else {
            return;
        };
        post.encode(encoder, queue, target, glow);
    }

    fn draw_scene(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        color: &wgpu::TextureView,
        mesh: &Mesh,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("string"),
            color_attachments: &[Some(color_attachment(color, wgpu::LoadOp::Clear(FIELD)))],
            depth_stencil_attachment: Some(depth_attachment(&self.depth)),
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.ribbon);
        pass.set_bind_group(0, &self.camera_bind, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        let total = vertex_limit(mesh.vertices.len());
        let opaque = mesh.opaque_count.min(total);
        if opaque > 0 {
            pass.draw(0..opaque, 0..1);
        }
        if total > opaque {
            pass.set_pipeline(&self.additive);
            pass.draw(opaque..total, 0..1);
        }
    }
}

struct Post {
    copy: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    copy_layout: wgpu::BindGroupLayout,
    blur_layout: wgpu::BindGroupLayout,
    composite_layout: wgpu::BindGroupLayout,
    blur_h: wgpu::Buffer,
    blur_v: wgpu::Buffer,
    tone: wgpu::Buffer,
    sampler: wgpu::Sampler,
    targets: Targets,
}

impl Post {
    fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        surface_format: wgpu::TextureFormat,
    ) -> Self {
        let copy_layout = texture_layout(device, "downsample");
        let blur_layout = blur_layout(device);
        let composite_layout = composite_layout(device);
        let copy = fullscreen_pipeline(
            device,
            &copy_layout,
            include_str!("shaders/copy.wgsl"),
            "copy",
            wgpu::TextureFormat::Rgba16Float,
        );
        let blur = fullscreen_pipeline(
            device,
            &blur_layout,
            include_str!("shaders/blur.wgsl"),
            "blur",
            wgpu::TextureFormat::Rgba16Float,
        );
        let composite = fullscreen_pipeline(
            device,
            &composite_layout,
            include_str!("shaders/composite.wgsl"),
            "composite",
            surface_format,
        );
        let blur_h = uniform_buffer(device, "blur-h", 16);
        let blur_v = uniform_buffer(device, "blur-v", 16);
        let tone = uniform_buffer(device, "tone", 16);
        let sampler = linear_sampler(device);
        let targets = Targets::new(&TargetInputs {
            device,
            sampler: &sampler,
            copy_layout: &copy_layout,
            blur_layout: &blur_layout,
            composite_layout: &composite_layout,
            blur_h: &blur_h,
            blur_v: &blur_v,
            tone: &tone,
            width,
            height,
        });
        Self {
            copy,
            blur,
            composite,
            copy_layout,
            blur_layout,
            composite_layout,
            blur_h,
            blur_v,
            tone,
            sampler,
            targets,
        }
    }

    fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.targets = Targets::new(&TargetInputs {
            device,
            sampler: &self.sampler,
            copy_layout: &self.copy_layout,
            blur_layout: &self.blur_layout,
            composite_layout: &self.composite_layout,
            blur_h: &self.blur_h,
            blur_v: &self.blur_v,
            tone: &self.tone,
            width,
            height,
        });
    }

    fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        glow: f32,
    ) {
        let half = (self.targets.half_width, self.targets.half_height);
        queue.write_buffer(&self.blur_h, 0, bytemuck::bytes_of(&blur_uniform([1.0, 0.0], half)));
        queue.write_buffer(&self.blur_v, 0, bytemuck::bytes_of(&blur_uniform([0.0, 1.0], half)));
        queue.write_buffer(
            &self.tone,
            0,
            bytemuck::bytes_of(&ToneUniform { glow: [glow, 0.0, 0.0, 0.0] }),
        );
        draw_fullscreen(
            encoder,
            "downsample",
            &self.targets.half_a,
            &self.copy,
            &self.targets.downsample,
        );
        draw_fullscreen(encoder, "blur-h", &self.targets.half_b, &self.blur, &self.targets.blur_h);
        draw_fullscreen(encoder, "blur-v", &self.targets.half_a, &self.blur, &self.targets.blur_v);
        draw_fullscreen(encoder, "composite", target, &self.composite, &self.targets.composite);
    }
}

struct Targets {
    hdr: wgpu::TextureView,
    half_a: wgpu::TextureView,
    half_b: wgpu::TextureView,
    downsample: wgpu::BindGroup,
    blur_h: wgpu::BindGroup,
    blur_v: wgpu::BindGroup,
    composite: wgpu::BindGroup,
    half_width: u32,
    half_height: u32,
}

struct TargetInputs<'a> {
    device: &'a wgpu::Device,
    sampler: &'a wgpu::Sampler,
    copy_layout: &'a wgpu::BindGroupLayout,
    blur_layout: &'a wgpu::BindGroupLayout,
    composite_layout: &'a wgpu::BindGroupLayout,
    blur_h: &'a wgpu::Buffer,
    blur_v: &'a wgpu::Buffer,
    tone: &'a wgpu::Buffer,
    width: u32,
    height: u32,
}

impl Targets {
    fn new(inputs: &TargetInputs<'_>) -> Self {
        let half_width = (inputs.width / 2).max(1);
        let half_height = (inputs.height / 2).max(1);
        let hdr = color_view(inputs.device, "hdr", inputs.width, inputs.height);
        let half_a = color_view(inputs.device, "bloom-a", half_width, half_height);
        let half_b = color_view(inputs.device, "bloom-b", half_width, half_height);
        let downsample =
            texture_bind(inputs.device, inputs.copy_layout, "downsample", &hdr, inputs.sampler);
        let blur_h = blur_bind(
            inputs.device,
            inputs.blur_layout,
            "blur-h",
            &half_a,
            inputs.sampler,
            inputs.blur_h,
        );
        let blur_v = blur_bind(
            inputs.device,
            inputs.blur_layout,
            "blur-v",
            &half_b,
            inputs.sampler,
            inputs.blur_v,
        );
        let composite = composite_bind(inputs, &hdr, &half_a);
        Self { hdr, half_a, half_b, downsample, blur_h, blur_v, composite, half_width, half_height }
    }
}

fn composite_bind(
    inputs: &TargetInputs<'_>,
    hdr: &wgpu::TextureView,
    bloom: &wgpu::TextureView,
) -> wgpu::BindGroup {
    inputs.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("composite"),
        layout: inputs.composite_layout,
        entries: &[
            texture_binding(0, hdr),
            sampler_binding(1, inputs.sampler),
            texture_binding(2, bloom),
            sampler_binding(3, inputs.sampler),
            wgpu::BindGroupEntry { binding: 4, resource: inputs.tone.as_entire_binding() },
        ],
    })
}

fn draw_fullscreen(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(color_attachment(view, wgpu::LoadOp::Clear(wgpu::Color::BLACK)))],
        depth_stencil_attachment: None,
        occlusion_query_set: None,
        timestamp_writes: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

fn scene_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    fragment: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    depth_write: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[vertex_layout()],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24Plus,
            depth_write_enabled: depth_write,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

fn fullscreen_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    source: &str,
    label: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let module = shader(device, label, source);
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[layout],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

fn shader(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

fn texture_layout(device: &wgpu::Device, label: &str) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[texture_entry(0), sampler_entry(1)],
    })
}

fn blur_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("blur"),
        entries: &[
            texture_entry(0),
            sampler_entry(1),
            buffer_entry(2, wgpu::ShaderStages::FRAGMENT),
        ],
    })
}

fn composite_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("composite"),
        entries: &[
            texture_entry(0),
            sampler_entry(1),
            texture_entry(2),
            sampler_entry(3),
            buffer_entry(4, wgpu::ShaderStages::FRAGMENT),
        ],
    })
}

fn texture_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[texture_binding(0, view), sampler_binding(1, sampler)],
    })
}

fn blur_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    uniform: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            texture_binding(0, view),
            sampler_binding(1, sampler),
            wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
        ],
    })
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn buffer_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_binding(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) }
}

fn sampler_binding(binding: u32, sampler: &wgpu::Sampler) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::Sampler(sampler) }
}

fn color_attachment(
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPassColorAttachment<'_> {
    wgpu::RenderPassColorAttachment {
        view,
        resolve_target: None,
        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
    }
}

fn depth_attachment(view: &wgpu::TextureView) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(1.0),
            store: wgpu::StoreOp::Store,
        }),
        stencil_ops: None,
    }
}

fn color_view(device: &wgpu::Device, label: &str, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: extent(width, height),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("string-depth"),
            size: extent(width, height),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24Plus,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 }
}

fn uniform_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn vertex_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    let stride = u64::try_from(std::mem::size_of::<Vertex>()).unwrap_or(32);
    let count = u64::try_from(MAX_VERTICES).unwrap_or(1);
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("string-vertices"),
        size: stride * count,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: u64::try_from(std::mem::size_of::<Vertex>()).unwrap_or(32),
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

fn linear_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("string-linear"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    })
}

fn bloom_supported(adapter: &wgpu::Adapter) -> bool {
    let features = adapter.get_texture_format_features(wgpu::TextureFormat::Rgba16Float);
    let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    features.allowed_usages.contains(usage)
        && features.flags.contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
}

fn vertex_limit(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(0).min(u32::try_from(MAX_VERTICES).unwrap_or(0))
}

fn view_proj(eye: Vec3, aspect_ratio: f32) -> [[f32; 4]; 4] {
    let eye = glam::Vec3::new(eye.x, eye.y, eye.z);
    let view = glam::Mat4::look_at_rh(eye, glam::Vec3::ZERO, glam::Vec3::Y);
    let projection =
        glam::Mat4::perspective_rh(50.0_f32.to_radians(), aspect_ratio.max(0.01), 0.05, 40.0);
    let clip = glam::Mat4::from_cols(
        glam::Vec4::new(1.0, 0.0, 0.0, 0.0),
        glam::Vec4::new(0.0, 1.0, 0.0, 0.0),
        glam::Vec4::new(0.0, 0.0, 0.5, 0.0),
        glam::Vec4::new(0.0, 0.0, 0.5, 1.0),
    );
    (clip * projection * view).to_cols_array_2d()
}

fn aspect(size: (u32, u32)) -> f32 {
    f32_u32(size.0) / f32_u32(size.1.max(1))
}

fn blur_uniform(direction: [f32; 2], size: (u32, u32)) -> BlurUniform {
    BlurUniform { direction, texel: [1.0 / f32_u32(size.0.max(1)), 1.0 / f32_u32(size.1.max(1))] }
}

/// `value` is a pixel size below `2^24`, so it is an exact `f32`.
#[allow(clippy::cast_precision_loss)]
fn f32_u32(value: u32) -> f32 {
    value as f32
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlurUniform {
    direction: [f32; 2],
    texel: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ToneUniform {
    glow: [f32; 4],
}

#[cfg(test)]
mod tests {
    use super::view_proj;
    use aether_string::camera_eye;

    fn project(matrix: [[f32; 4]; 4], point: [f32; 3]) -> [f32; 3] {
        let [x, y, z] = point;
        let mut clip = [0.0; 4];
        for column in 0..4 {
            let component = [x, y, z, 1.0][column];
            for row in 0..4 {
                clip[row] += matrix[column][row] * component;
            }
        }
        let w = clip[3];
        [clip[0] / w, clip[1] / w, clip[2] / w]
    }

    #[test]
    fn the_rest_loop_sits_inside_the_view() {
        let matrix = view_proj(camera_eye(0.0, 1.0), 16.0 / 9.0);
        let origin = project(matrix, [0.0, 0.0, 0.0]);
        assert!(origin[2] > 0.0 && origin[2] < 1.0, "{origin:?}");
        assert!(origin[0].abs() < 0.25 && origin[1].abs() < 0.55, "{origin:?}");
        let side = project(matrix, [0.92, 0.0, 0.0]);
        assert!(side[0].abs() < 1.0 && side[1].abs() < 1.0, "{side:?}");
        assert!(side[2] > 0.0 && side[2] < 1.0, "{side:?}");
    }
}
