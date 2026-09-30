// SPDX-License-Identifier: GPL-2.0-or-later

//! Half-resolution nebula tunnel, an upsample into the shared HDR target, and
//! additive gas puffs.
//!
//! Bloom stays in the string pass. When the device cannot filter
//! `Rgba16Float`, the tunnel is tonemapped straight onto the swapchain.

use aether_nebula::{Shape, Vec3};

use crate::nebula_mesh::{self, Mesh, Vertex};
use crate::string_pass::FIELD;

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

/// What one nebula frame needs from the simulation.
pub(crate) struct Draw<'a> {
    /// Body parameters for the tunnel.
    pub shape: &'a Shape,
    /// Gas and ejection quads.
    pub mesh: &'a Mesh,
    /// Camera eye. The lens looks at the origin.
    pub eye: Vec3,
    /// Bloom multiplier. `1` is nominal. Ignored when bloom is unavailable.
    pub glow: f32,
}

/// GPU resources for the nebula.
pub(crate) struct NebulaPass {
    volume: wgpu::RenderPipeline,
    puffs: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    volume_bind: wgpu::BindGroup,
    puff_bind: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    bloom: Option<Bloom>,
    size: (u32, u32),
}

impl NebulaPass {
    /// Creates the march and, when `bloom` is set, the half-resolution target.
    ///
    /// `bloom` must match [`crate::string_pass::StringPass::has_bloom`].
    pub(crate) fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        surface_format: wgpu::TextureFormat,
        bloom: bool,
    ) -> Self {
        let volume_module = shader(device, "nebula-volume", include_str!("shaders/volume.wgsl"));
        let puff_module = shader(device, "nebula-puff", include_str!("shaders/puff.wgsl"));
        let volume_layout = uniform_layout(device, wgpu::ShaderStages::FRAGMENT);
        let puff_layout = uniform_layout(device, wgpu::ShaderStages::VERTEX);
        let uniform = uniform_buffer(device, "nebula", UNIFORM_BYTES);
        let volume_bind = uniform_bind(device, &volume_layout, &uniform);
        let puff_bind = uniform_bind(device, &puff_layout, &uniform);
        let format = if bloom { wgpu::TextureFormat::Rgba16Float } else { surface_format };
        Self {
            volume: volume_pipeline(device, &volume_layout, &volume_module, format),
            puffs: puff_pipeline(device, &puff_layout, &puff_module, format),
            uniform,
            volume_bind,
            puff_bind,
            vertices: vertex_buffer(device),
            bloom: bloom.then(|| Bloom::new(device, width, height)),
            size: (width.max(1), height.max(1)),
        }
    }

    /// Recreates the half-resolution target after a resize.
    pub(crate) fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.size = (width, height);
        if let Some(bloom) = &mut self.bloom {
            bloom.resize(device, width, height);
        }
    }

    /// Records the nebula into `hdr` when bloom exists, otherwise into `target`.
    ///
    /// `hdr` is the string pass's HDR view. The caller then runs that pass's bloom.
    pub(crate) fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        hdr: Option<&wgpu::TextureView>,
        draw: &Draw<'_>,
    ) {
        let tonemap = self.bloom.is_none();
        self.write_frame(queue, draw, tonemap);
        self.write_vertices(queue, &draw.mesh.vertices);
        let count = vertex_limit(draw.mesh.vertices.len());
        let half = self.bloom.as_ref().map(|bloom| bloom.half.clone());
        if let (Some(hdr), Some(half)) = (hdr, half) {
            self.draw_volume(encoder, &half);
            self.draw_upsample(encoder, hdr);
            self.draw_puffs(encoder, hdr, count);
        } else {
            self.draw_volume(encoder, target);
            self.draw_puffs(encoder, target, count);
        }
    }

    fn write_frame(&self, queue: &wgpu::Queue, draw: &Draw<'_>, tonemap: bool) {
        let (view_proj, inv_view_proj) = matrices(draw.eye, aspect(self.size));
        let shape = draw.shape;
        let uniform = VolumeUniform {
            inv_view_proj,
            view_proj,
            eye_time: [draw.eye.x, draw.eye.y, draw.eye.z, shape.time],
            color_scale: [shape.color[0], shape.color[1], shape.color[2], shape.scale],
            shape: [shape.evaporation, shape.folds, shape.flatness, shape.core],
            extra: [shape.burst, shape.width, shape.motion, if tonemap { 1.0 } else { 0.0 }],
            arms: [shape.arm_len, shape.phase, shape.symmetry, shape.hue_spread],
            axis_a: [shape.limbs[0].x, shape.limbs[0].y, shape.limbs[0].z, shape.freq[0]],
            axis_b: [shape.limbs[1].x, shape.limbs[1].y, shape.limbs[1].z, shape.freq[1]],
            axis_c: [shape.limbs[2].x, shape.limbs[2].y, shape.limbs[2].z, shape.freq[2]],
            drift: [shape.center.x, shape.center.y, shape.center.z, shape.sway],
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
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

    fn draw_volume(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("nebula"),
            color_attachments: &[Some(color_attachment(view, wgpu::LoadOp::Clear(FIELD)))],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.volume);
        pass.set_bind_group(0, &self.volume_bind, &[]);
        pass.draw(0..3, 0..1);
    }

    fn draw_upsample(&self, encoder: &mut wgpu::CommandEncoder, hdr: &wgpu::TextureView) {
        let Some(bloom) = &self.bloom else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("nebula-upsample"),
            color_attachments: &[Some(color_attachment(
                hdr,
                wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            ))],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&bloom.upsample);
        pass.set_bind_group(0, &bloom.blit, &[]);
        pass.draw(0..3, 0..1);
    }

    fn draw_puffs(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, count: u32) {
        if count == 0 {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("nebula-puffs"),
            color_attachments: &[Some(color_attachment(view, wgpu::LoadOp::Load))],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.puffs);
        pass.set_bind_group(0, &self.puff_bind, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.draw(0..count, 0..1);
    }
}

struct Bloom {
    upsample: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    half: wgpu::TextureView,
    blit: wgpu::BindGroup,
}

impl Bloom {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let layout = texture_layout(device);
        let upsample = fullscreen_pipeline(device, &layout);
        let sampler = linear_sampler(device);
        let half = half_view(device, width, height);
        let blit = texture_bind(device, &layout, &half, &sampler);
        Self { upsample, layout, sampler, half, blit }
    }

    fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.half = half_view(device, width, height);
        self.blit = texture_bind(device, &self.layout, &self.half, &self.sampler);
    }
}

fn matrices(eye: Vec3, aspect_ratio: f32) -> ([[f32; 4]; 4], [[f32; 4]; 4]) {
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
    let view_proj = clip * projection * view;
    (view_proj.to_cols_array_2d(), view_proj.inverse().to_cols_array_2d())
}

fn aspect(size: (u32, u32)) -> f32 {
    f32_u32(size.0) / f32_u32(size.1.max(1))
}

fn volume_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let pipeline_layout = pipeline_layout(device, "nebula-volume", layout);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("nebula-volume"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module,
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
            module,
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

fn puff_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let pipeline_layout = pipeline_layout(device, "nebula-puffs", layout);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("nebula-puffs"),
        layout: Some(&pipeline_layout),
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
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(ADDITIVE),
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
) -> wgpu::RenderPipeline {
    let module = shader(device, "nebula-upsample", include_str!("shaders/copy.wgsl"));
    let pipeline_layout = pipeline_layout(device, "nebula-upsample", layout);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("nebula-upsample"),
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
                format: wgpu::TextureFormat::Rgba16Float,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

fn pipeline_layout(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::BindGroupLayout,
) -> wgpu::PipelineLayout {
    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[layout],
        push_constant_ranges: &[],
    })
}

fn shader(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

fn uniform_layout(device: &wgpu::Device, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("nebula"),
        entries: &[buffer_entry(0, visibility)],
    })
}

fn texture_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("nebula-upsample"),
        entries: &[texture_entry(0), sampler_entry(1)],
    })
}

fn uniform_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("nebula"),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
    })
}

fn texture_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("nebula-upsample"),
        layout,
        entries: &[texture_binding(0, view), sampler_binding(1, sampler)],
    })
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

fn texture_binding(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) }
}

fn sampler_binding(binding: u32, sampler: &wgpu::Sampler) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::Sampler(sampler) }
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
    let count = u64::try_from(nebula_mesh::MAX_VERTICES).unwrap_or(1);
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("nebula-puffs"),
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

fn half_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("nebula-half"),
            size: wgpu::Extent3d {
                width: (width / 2).max(1),
                height: (height / 2).max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn linear_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("nebula-linear"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    })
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

fn vertex_limit(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(0).min(u32::try_from(nebula_mesh::MAX_VERTICES).unwrap_or(0))
}

/// `value` is a pixel size below `2^24`, so it is an exact `f32`.
#[allow(clippy::cast_precision_loss)]
fn f32_u32(value: u32) -> f32 {
    value as f32
}

/// Bytes in [`VolumeUniform`]. `volume.wgsl` and `puff.wgsl` declare the same struct.
const UNIFORM_BYTES: u64 = 272;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct VolumeUniform {
    inv_view_proj: [[f32; 4]; 4],
    view_proj: [[f32; 4]; 4],
    eye_time: [f32; 4],
    color_scale: [f32; 4],
    shape: [f32; 4],
    extra: [f32; 4],
    arms: [f32; 4],
    axis_a: [f32; 4],
    axis_b: [f32; 4],
    axis_c: [f32; 4],
    drift: [f32; 4],
}

#[cfg(test)]
mod tests {
    use super::{VolumeUniform, matrices};
    use aether_analysis::FeatureFrame;
    use aether_nebula::{MAX_ARM, body_scale, camera_eye};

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

    fn unproject(inverse: [[f32; 4]; 4], ndc: [f32; 3]) -> [f32; 3] {
        let [x, y, z] = ndc;
        let mut world = [0.0; 4];
        let component = [x, y, z, 1.0];
        for column in 0..4 {
            for row in 0..4 {
                world[row] += inverse[column][row] * component[column];
            }
        }
        let w = world[3];
        [world[0] / w, world[1] / w, world[2] / w]
    }

    #[test]
    fn the_body_sits_inside_the_view() {
        let eye = camera_eye(0.0, 1.0);
        let scale = body_scale(&FeatureFrame::default());
        assert!(eye.length() > scale + 0.5, "eye {} scale {scale}", eye.length());
        let (view_proj, inverse) = matrices(eye, 16.0 / 9.0);
        let origin = project(view_proj, [0.0, 0.0, 0.0]);
        assert!(origin[2] > 0.0 && origin[2] < 1.0, "{origin:?}");
        assert!(origin[0].abs() < 0.35 && origin[1].abs() < 0.85, "{origin:?}");
        let shell = project(view_proj, [scale, 0.0, 0.0]);
        assert!(shell[0].abs() < 1.0 && shell[1].abs() < 1.0, "{shell:?}");
        assert!(shell[2] > 0.0 && shell[2] < 1.0, "{shell:?}");
        let tip = project(view_proj, [MAX_ARM, 0.0, 0.0]);
        assert!(tip[0].abs() < 1.0 && tip[1].abs() < 1.0, "{tip:?}");
        assert!(tip[2] > 0.0 && tip[2] < 1.0, "{tip:?}");
        let back = unproject(inverse, origin);
        assert!(back[0].abs() < 1.0e-3 && back[1].abs() < 1.0e-3, "{back:?}");
        assert!(back[2].abs() < 1.0e-3, "{back:?}");
    }

    #[test]
    fn the_uniform_is_the_shader_struct() {
        assert_eq!(std::mem::size_of::<VolumeUniform>(), 272);
    }

    #[test]
    fn the_nebula_shaders_validate() {
        for source in [include_str!("shaders/volume.wgsl"), include_str!("shaders/puff.wgsl")] {
            let module = wgpu::naga::front::wgsl::parse_str(source).expect("shader parses");
            let mut validator = wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::default(),
            );
            validator.validate(&module).expect("shader validates");
        }
    }
}
