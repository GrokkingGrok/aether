// SPDX-License-Identifier: GPL-2.0-or-later

//! Half-resolution march of the accrete body, then an upsample into the shared
//! HDR target.
//!
//! Bloom stays in the string pass. When the device cannot filter
//! `Rgba16Float`, the body is tonemapped straight onto the swapchain. A ray
//! that misses the body writes the idle field, so the frame stays empty
//! around the creature.

use aether_accrete::{Snapshot, Vec3};

use crate::string_pass::FIELD;

/// What one accrete frame needs from the simulation.
pub(crate) struct Draw<'a> {
    /// Kernels, eye, and merge width.
    pub snapshot: &'a Snapshot,
    /// Bloom multiplier. `1` is nominal. Ignored when bloom is unavailable.
    pub glow: f32,
}

/// GPU resources for the body.
pub(crate) struct AccretePass {
    march: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    bloom: Option<Bloom>,
    size: (u32, u32),
}

impl AccretePass {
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
        let module = shader(device, "accrete", include_str!("shaders/accrete.wgsl"));
        let layout = uniform_layout(device);
        let uniform = uniform_buffer(device, UNIFORM_BYTES);
        let bind = uniform_bind(device, &layout, &uniform);
        let format = if bloom { wgpu::TextureFormat::Rgba16Float } else { surface_format };
        Self {
            march: march_pipeline(device, &layout, &module, format),
            uniform,
            bind,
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

    /// Records the body into `hdr` when bloom exists, otherwise into `target`.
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
        let half = self.bloom.as_ref().map(|bloom| bloom.half.clone());
        if let (Some(hdr), Some(half)) = (hdr, half) {
            self.draw_march(encoder, &half);
            self.draw_upsample(encoder, hdr);
        } else {
            self.draw_march(encoder, target);
        }
    }

    fn write_frame(&self, queue: &wgpu::Queue, draw: &Draw<'_>, tonemap: bool) {
        let body = draw.snapshot;
        let inv_view_proj = inverse_view(body.eye, aspect(self.size));
        let light = light_dir(body.turn);
        let mut kernels = [[0.0_f32; 4]; 96];
        let count = body.limbs.len().min(48);
        for (index, limb) in body.limbs.iter().take(count).enumerate() {
            let pair = index * 2;
            kernels[pair] = [limb.position.x, limb.position.y, limb.position.z, limb.radius];
            kernels[pair + 1] = [limb.color[0], limb.color[1], limb.color[2], 0.0];
        }
        let uniform = BodyUniform {
            inv_view_proj,
            eye_time: [body.eye.x, body.eye.y, body.eye.z, body.turn],
            shape: [
                body.merge,
                if body.symmetry { 1.0 } else { 0.0 },
                if tonemap { 1.0 } else { 0.0 },
                f32_usize(count),
            ],
            light_dir: [light[0], light[1], light[2], 0.0],
            kernels,
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
    }

    fn draw_march(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("accrete"),
            color_attachments: &[Some(color_attachment(view, wgpu::LoadOp::Clear(FIELD)))],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.march);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
    }

    fn draw_upsample(&self, encoder: &mut wgpu::CommandEncoder, hdr: &wgpu::TextureView) {
        let Some(bloom) = &self.bloom else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("accrete-upsample"),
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

fn light_dir(turn: f32) -> [f32; 3] {
    let angle = turn * 0.4;
    [angle.sin() * 0.5, 0.82, angle.cos() * 0.55]
}

fn inverse_view(eye: Vec3, aspect_ratio: f32) -> [[f32; 4]; 4] {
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
    (clip * projection * view).inverse().to_cols_array_2d()
}

fn aspect(size: (u32, u32)) -> f32 {
    f32_u32(size.0) / f32_u32(size.1.max(1))
}

fn march_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let pipeline_layout = pipeline_layout(device, layout);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("accrete"),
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

fn fullscreen_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let module = shader(device, "accrete-upsample", include_str!("shaders/copy.wgsl"));
    let pipeline_layout = pipeline_layout(device, layout);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("accrete-upsample"),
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

fn pipeline_layout(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> wgpu::PipelineLayout {
    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("accrete"),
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

fn uniform_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("accrete"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

fn texture_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("accrete-upsample"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

fn uniform_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("accrete"),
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
        label: Some("accrete-upsample"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

fn uniform_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("accrete"),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn half_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("accrete-half"),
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
        label: Some("accrete-linear"),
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

/// `value` is a pixel size below `2^24`, so it is an exact `f32`.
#[allow(clippy::cast_precision_loss)]
fn f32_u32(value: u32) -> f32 {
    value as f32
}

#[allow(clippy::cast_precision_loss)]
fn f32_usize(value: usize) -> f32 {
    u32::try_from(value).map_or(0.0, f32_u32)
}

/// Bytes in [`BodyUniform`]. `accrete.wgsl` declares the same struct.
const UNIFORM_BYTES: u64 = 1648;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BodyUniform {
    inv_view_proj: [[f32; 4]; 4],
    eye_time: [f32; 4],
    shape: [f32; 4],
    light_dir: [f32; 4],
    kernels: [[f32; 4]; 96],
}

#[cfg(test)]
mod tests {
    use super::{BodyUniform, UNIFORM_BYTES, inverse_view};
    use aether_accrete::{MAX_EXTENT, camera_eye};

    fn project(inverse: [[f32; 4]; 4], point: [f32; 3]) -> [f32; 3] {
        let forward = glam::Mat4::from_cols_array_2d(&inverse).inverse();
        let clip = forward * glam::Vec4::new(point[0], point[1], point[2], 1.0);
        let w = clip.w;
        [clip.x / w, clip.y / w, clip.z / w]
    }

    #[test]
    fn the_body_sits_inside_the_view() {
        let eye = camera_eye(0.0);
        assert!(eye.length() > MAX_EXTENT + 1.5, "eye {} cap {MAX_EXTENT}", eye.length());
        let inverse = inverse_view(eye, 16.0 / 9.0);
        let origin = project(inverse, [0.0, 0.0, 0.0]);
        assert!(origin[2] > 0.0 && origin[2] < 1.0, "{origin:?}");
        assert!(origin[0].abs() < 0.2 && origin[1].abs() < 0.2, "{origin:?}");
        let shell = project(inverse, [MAX_EXTENT, 0.0, 0.0]);
        assert!(shell[0].abs() < 1.0 && shell[1].abs() < 1.0, "{shell:?}");
        assert!(shell[2] > 0.0 && shell[2] < 1.0, "{shell:?}");
    }

    #[test]
    fn the_uniform_matches_the_shader() {
        assert_eq!(std::mem::size_of::<BodyUniform>(), 1648);
        assert_eq!(UNIFORM_BYTES, 1648);
    }

    #[test]
    fn the_accrete_shader_validates() {
        let module = wgpu::naga::front::wgsl::parse_str(include_str!("shaders/accrete.wgsl"))
            .expect("shader parses");
        let mut validator = wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::default(),
        );
        validator.validate(&module).expect("shader validates");
    }
}
