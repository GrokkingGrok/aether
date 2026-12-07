// SPDX-License-Identifier: GPL-2.0-or-later

//! Bloom down a chain of half-size targets and back up.
//!
//! Each step down is a 13-tap filter; the first one weights its samples by
//! inverse brightness so a single hot pixel cannot flicker into a big halo.
//! Each step up is a 9-tap tent added onto the next larger level.

use aether_effect::pass::{FullscreenPass, PassLayout};
use aether_effect::{HDR_FORMAT, shader};

/// The most levels the chain uses. The smallest is 1/64 of the output.
const MAX_LEVELS: usize = 6;

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Step {
    /// Source texel size in xy, first-step flag in z.
    texel: [f32; 4],
}

struct Level {
    view: wgpu::TextureView,
    down_bind: wgpu::BindGroup,
    up_bind: Option<wgpu::BindGroup>,
}

pub(crate) struct Bloom {
    format: wgpu::TextureFormat,
    down: FullscreenPass,
    up: FullscreenPass,
    levels: Vec<Level>,
}

impl Bloom {
    pub(crate) fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        scene: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> Self {
        let format = if device.features().contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE) {
            wgpu::TextureFormat::Rg11b10Ufloat
        } else {
            HDR_FORMAT
        };
        let add = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        };
        let layout = PassLayout { uniform_bytes: 16, textures: 1 };
        let down = FullscreenPass::new(device, shader!("bloom_down"), layout, format, None);
        let up = FullscreenPass::new(device, shader!("bloom_up"), layout, format, Some(add));
        let mut bloom = Self { format, down, up, levels: Vec::new() };
        bloom.resize(device, width, height, scene, sampler);
        bloom
    }

    pub(crate) fn resize(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        scene: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) {
        let mut textures = Vec::new();
        let (mut w, mut h) = (width.max(1), height.max(1));
        while textures.is_empty() || (textures.len() < MAX_LEVELS && w >= 16 && h >= 16) {
            w = w.div_ceil(2);
            h = h.div_ceil(2);
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("bloom"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            textures.push((view, w, h));
        }

        let mut levels = Vec::with_capacity(textures.len());
        let mut source_size = (width.max(1), height.max(1));
        for index in 0..textures.len() {
            let source_view = if index == 0 { scene } else { &textures[index - 1].0 };
            let down_step = Step {
                texel: [
                    1.0 / size_f32(source_size.0),
                    1.0 / size_f32(source_size.1),
                    if index == 0 { 1.0 } else { 0.0 },
                    0.0,
                ],
            };
            let down_uniform = static_uniform(device, "bloom-down-step", &down_step);
            let down_bind =
                self.down.bind_group_with_uniform(device, &down_uniform, &[(source_view, sampler)]);
            let up_bind = textures.get(index + 1).map(|(smaller_view, sw, sh)| {
                let up_step = Step { texel: [1.0 / size_f32(*sw), 1.0 / size_f32(*sh), 0.0, 0.0] };
                let up_uniform = static_uniform(device, "bloom-up-step", &up_step);
                self.up.bind_group_with_uniform(device, &up_uniform, &[(smaller_view, sampler)])
            });
            source_size = (textures[index].1, textures[index].2);
            levels.push((down_bind, up_bind));
        }
        self.levels = textures
            .into_iter()
            .zip(levels)
            .map(|((view, _, _), (down_bind, up_bind))| Level { view, down_bind, up_bind })
            .collect();
    }

    pub(crate) fn render(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder) {
        self.down.refresh(device);
        self.up.refresh(device);
        for level in &self.levels {
            self.down.draw_with_bind(
                encoder,
                &level.view,
                Some(wgpu::Color::BLACK),
                &level.down_bind,
            );
        }
        for level in self.levels.iter().rev().skip(1) {
            if let Some(up_bind) = &level.up_bind {
                self.up.draw_with_bind(encoder, &level.view, None, up_bind);
            }
        }
    }

    /// The finished bloom at half resolution.
    pub(crate) fn result(&self) -> &wgpu::TextureView {
        &self.levels[0].view
    }
}

fn static_uniform(device: &wgpu::Device, label: &str, step: &Step) -> wgpu::Buffer {
    let bytes = bytemuck::bytes_of(step);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes.len() as u64,
        usage: wgpu::BufferUsages::UNIFORM,
        mapped_at_creation: true,
    });
    buffer
        .slice(..)
        .get_mapped_range_mut()
        .expect("mapped-at-creation uniform buffer")
        .copy_from_slice(bytes);
    buffer.unmap();
    buffer
}

/// Texture sizes are far below `2^24`.
#[allow(clippy::cast_precision_loss)]
const fn size_f32(size: u32) -> f32 {
    size as f32
}
