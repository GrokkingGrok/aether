// SPDX-License-Identifier: GPL-2.0-or-later

//! Full-resolution march of the ferrofluid into the shared HDR target.
//!
//! Bloom stays in the string pass. When the device cannot filter
//! `Rgba16Float`, the fluid is tonemapped straight onto the swapchain. The
//! field and its poles are never drawn. Only the spikes they raise are.

use aether_ferro::{MAX_DROPS, Snapshot, Vec3};

use crate::string_pass::FIELD;

/// What one ferrofluid frame needs from the simulation.
pub(crate) struct Draw<'a> {
    /// Drops, globs, field, and eye.
    pub snapshot: &'a Snapshot,
    /// Bloom multiplier. `1` is nominal. Ignored when bloom is unavailable.
    pub glow: f32,
}

/// GPU resources for the ferrofluid.
pub(crate) struct FerroPass {
    march: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    /// The march target is the shared HDR buffer, so the shader skips its tonemap.
    hdr: bool,
    size: (u32, u32),
}

impl FerroPass {
    /// Creates the full-resolution march.
    ///
    /// `bloom` must match [`crate::string_pass::StringPass::has_bloom`]. When
    /// it is set, the fluid is drawn into the shared HDR target.
    pub(crate) fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        surface_format: wgpu::TextureFormat,
        bloom: bool,
    ) -> Self {
        let format = if bloom { wgpu::TextureFormat::Rgba16Float } else { surface_format };
        Self::with_format(device, width, height, format, bloom)
    }

    fn with_format(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        hdr: bool,
    ) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ferro"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/ferro.wgsl").into()),
        });
        let layout = uniform_layout(device);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ferro"),
            size: UNIFORM_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ferro"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        Self {
            march: march_pipeline(device, &layout, &module, format),
            uniform,
            bind,
            hdr,
            size: (width.max(1), height.max(1)),
        }
    }

    /// Records the viewport size used for the lens and the silhouette.
    pub(crate) fn resize(&mut self, _device: &wgpu::Device, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.size = (width, height);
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
        if self.hdr
            && let Some(hdr) = hdr
        {
            queue.write_buffer(
                &self.uniform,
                0,
                bytemuck::bytes_of(&self.uniform_for(draw, false)),
            );
            self.draw_march(encoder, hdr);
            return;
        }
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&self.uniform_for(draw, true)));
        self.draw_march(encoder, target);
    }

    fn uniform_for(&self, draw: &Draw<'_>, tonemap: bool) -> FluidUniform {
        let shot = draw.snapshot;
        let mut drops = [[0.0_f32; 4]; DROP_SLOTS];
        let count = shot.drops.len().min(MAX_DROPS);
        for (index, drop) in shot.drops.iter().take(count).enumerate() {
            let first = index * 3;
            drops[first] = [drop.position.x, drop.position.y, drop.position.z, drop.radius];
            drops[first + 1] = [drop.color[0], drop.color[1], drop.color[2], 0.0];
            drops[first + 2] = [drop.center.x, drop.center.y, drop.center.z, drop.reach];
        }
        let mut poles = [[0.0_f32; 4]; 4];
        for (slot, pole) in poles.iter_mut().zip(&shot.poles) {
            *slot = [pole.position.x, pole.position.y, pole.position.z, pole.strength];
        }
        poles[3] = [shot.axis.x, shot.axis.y, shot.axis.z, shot.stretch];
        let spikes = shot.spikes;
        FluidUniform {
            inv_view_proj: inverse_view(shot.eye, aspect(self.size)),
            eye: [shot.eye.x, shot.eye.y, shot.eye.z, shot.time],
            look: [
                f32_usize(count),
                if tonemap { 1.0 } else { 0.0 },
                f32_u32(self.size.1),
                shot.blend,
            ],
            spikes: [spikes.height, spikes.density, spikes.shimmer, spikes.phase],
            relief: [shot.spread, TERRACES, CONTOUR, shot.sparkle],
            poles,
            drops,
        }
    }

    fn draw_march(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ferro"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(FIELD),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.march);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Relief terraces per glob reach.
const TERRACES: f32 = 4.0;
/// How dark the contour lines between terraces are.
const CONTOUR: f32 = 0.3;
/// Three vec4 slots per drop.
const DROP_SLOTS: usize = MAX_DROPS * 3;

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
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("ferro"),
        bind_group_layouts: &[layout],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ferro"),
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

fn uniform_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ferro"),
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

/// `value` is a pixel size below `2^24`, so it is an exact `f32`.
#[allow(clippy::cast_precision_loss)]
fn f32_u32(value: u32) -> f32 {
    value as f32
}

fn f32_usize(value: usize) -> f32 {
    u32::try_from(value).map_or(0.0, f32_u32)
}

/// Bytes in [`FluidUniform`]. `ferro.wgsl` declares the same struct.
const UNIFORM_BYTES: u64 = 2880;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FluidUniform {
    inv_view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    look: [f32; 4],
    spikes: [f32; 4],
    relief: [f32; 4],
    poles: [[f32; 4]; 4],
    drops: [[f32; 4]; DROP_SLOTS],
}

#[cfg(test)]
mod tests {
    use super::{FluidUniform, UNIFORM_BYTES, inverse_view};
    use aether_ferro::camera_eye;

    fn project(inverse: [[f32; 4]; 4], point: [f32; 3]) -> [f32; 3] {
        let forward = glam::Mat4::from_cols_array_2d(&inverse).inverse();
        let clip = forward * glam::Vec4::new(point[0], point[1], point[2], 1.0);
        [clip.x / clip.w, clip.y / clip.w, clip.z / clip.w]
    }

    #[test]
    fn the_fluid_sits_inside_the_view() {
        let inverse = inverse_view(camera_eye(0.0), 16.0 / 9.0);
        let origin = project(inverse, [0.0, 0.0, 0.0]);
        assert!(origin[2] > 0.0 && origin[2] < 1.0, "{origin:?}");
        assert!(origin[0].abs() < 0.1 && origin[1].abs() < 0.1, "{origin:?}");
        let side = project(inverse, [3.0, 0.0, 0.0]);
        assert!(side[0].abs() < 1.0, "{side:?}");
        let top = project(inverse, [0.0, 1.64, 0.0]);
        assert!(top[1].abs() < 1.0, "{top:?}");
    }

    #[test]
    fn the_uniform_matches_the_shader() {
        assert_eq!(std::mem::size_of::<FluidUniform>(), 2880);
        assert_eq!(UNIFORM_BYTES, 2880);
    }

    #[test]
    fn the_ferro_shader_validates() {
        let module = wgpu::naga::front::wgsl::parse_str(include_str!("shaders/ferro.wgsl"))
            .expect("shader parses");
        let mut validator = wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::default(),
        );
        validator.validate(&module).expect("shader validates");
    }
}
