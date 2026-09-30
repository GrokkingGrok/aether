// SPDX-License-Identifier: GPL-2.0-or-later

//! Ferrofluid: additive droplet mask, then a lit surface.
//!
//! Bloom stays in the string pass. When the device cannot filter
//! `Rgba16Float`, the surface is tonemapped straight onto the swapchain.
//! The magnet itself is not drawn.

use crate::ferro_mesh::{self, Mesh, Vertex};
use crate::string_pass::FIELD;

const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2];

const ADDITIVE: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// What one ferrofluid frame needs from the simulation.
pub(crate) struct Draw<'a> {
    /// Droplet quads.
    pub mesh: &'a Mesh,
    /// Specular color. The body stays dark.
    pub highlight: [f32; 3],
    /// Bloom strength. The string pass applies it after this surface.
    pub glow: f32,
}

/// GPU resources for the ferrofluid.
pub(crate) struct FerroPass {
    splat: wgpu::RenderPipeline,
    shade: wgpu::RenderPipeline,
    vertices: wgpu::Buffer,
    uniform: wgpu::Buffer,
    shade_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    mask: wgpu::TextureView,
    shade_bind: wgpu::BindGroup,
    mask_format: wgpu::TextureFormat,
}

impl FerroPass {
    /// Creates the mask and the shade pass.
    ///
    /// `bloom` must match [`crate::string_pass::StringPass::has_bloom`].
    pub(crate) fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        surface_format: wgpu::TextureFormat,
        bloom: bool,
    ) -> Self {
        let splat_module = shader(device, "ferro-splat", include_str!("shaders/ferro_splat.wgsl"));
        let shade_module = shader(device, "ferro-shade", include_str!("shaders/ferro_shade.wgsl"));
        let shade_layout = shade_layout(device);
        let uniform = uniform_buffer(device);
        let sampler = linear_sampler(device);
        let mask_format =
            if bloom { wgpu::TextureFormat::Rgba16Float } else { wgpu::TextureFormat::Rgba8Unorm };
        let mask = mask_view(device, width.max(1), height.max(1), mask_format);
        let shade_bind = shade_bind(device, &shade_layout, &mask, &sampler, &uniform);
        let shade_format = if bloom { wgpu::TextureFormat::Rgba16Float } else { surface_format };
        Self {
            splat: splat_pipeline(device, &splat_module, mask_format),
            shade: shade_pipeline(device, &shade_layout, &shade_module, shade_format),
            vertices: vertex_buffer(device),
            uniform,
            shade_layout,
            sampler,
            mask,
            shade_bind,
            mask_format,
        }
    }

    /// Recreates the mask after a resize.
    pub(crate) fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.mask = mask_view(device, width, height, self.mask_format);
        self.shade_bind =
            shade_bind(device, &self.shade_layout, &self.mask, &self.sampler, &self.uniform);
    }

    /// Records the fluid into `hdr` when bloom exists, otherwise into `target`.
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
        let tonemap = hdr.is_none();
        self.write_frame(queue, draw, tonemap);
        self.write_vertices(queue, &draw.mesh.vertices);
        self.draw_splat(encoder, vertex_limit(draw.mesh.vertices.len()));
        let output = hdr.unwrap_or(target);
        self.draw_shade(encoder, output);
    }

    fn write_frame(&self, queue: &wgpu::Queue, draw: &Draw<'_>, tonemap: bool) {
        let uniform = ShadeUniform {
            highlight: [
                draw.highlight[0],
                draw.highlight[1],
                draw.highlight[2],
                if tonemap { 1.0 } else { 0.0 },
            ],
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

    fn draw_splat(&self, encoder: &mut wgpu::CommandEncoder, count: u32) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ferro-splat"),
            color_attachments: &[Some(color_attachment(
                &self.mask,
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            ))],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.splat);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        if count > 0 {
            pass.draw(0..count, 0..1);
        }
    }

    fn draw_shade(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ferro-shade"),
            color_attachments: &[Some(color_attachment(view, wgpu::LoadOp::Clear(FIELD)))],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.shade);
        pass.set_bind_group(0, &self.shade_bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ShadeUniform {
    highlight: [f32; 4],
}

fn splat_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("ferro-splat-layout"),
        bind_group_layouts: &[],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ferro-splat"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[vertex_layout()],
        },
        primitive: wgpu::PrimitiveState::default(),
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

fn shade_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("ferro-shade-layout"),
        bind_group_layouts: &[layout],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ferro-shade"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

fn shade_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ferro-shade"),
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
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

fn shade_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    uniform: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ferro-shade"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
        ],
    })
}

fn uniform_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ferro-shade"),
        size: u64::try_from(std::mem::size_of::<ShadeUniform>()).unwrap_or(16),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn vertex_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    let stride = u64::try_from(std::mem::size_of::<Vertex>()).unwrap_or(16);
    let count = u64::try_from(ferro_mesh::MAX_VERTICES).unwrap_or(1);
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ferro-drops"),
        size: stride * count,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: u64::try_from(std::mem::size_of::<Vertex>()).unwrap_or(16),
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

fn mask_view(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("ferro-mask"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn linear_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("ferro-linear"),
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

fn shader(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

fn vertex_limit(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(0).min(u32::try_from(ferro_mesh::MAX_VERTICES).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::ShadeUniform;

    #[test]
    fn the_shade_uniform_matches_the_shader() {
        assert_eq!(std::mem::size_of::<ShadeUniform>(), 16);
    }

    #[test]
    fn the_ferro_shaders_validate() {
        for source in
            [include_str!("shaders/ferro_splat.wgsl"), include_str!("shaders/ferro_shade.wgsl")]
        {
            let module = wgpu::naga::front::wgsl::parse_str(source).expect("shader parses");
            let mut validator = wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::default(),
            );
            validator.validate(&module).expect("shader validates");
        }
    }
}
