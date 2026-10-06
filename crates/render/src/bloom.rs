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
    width: u32,
    height: u32,
    down: FullscreenPass,
    up: FullscreenPass,
}

pub(crate) struct Bloom {
    levels: Vec<Level>,
    source_size: (u32, u32),
}

impl Bloom {
    pub(crate) fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let add = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        };
        let layout = PassLayout { uniform_bytes: 16, textures: 1 };
        let mut levels = Vec::new();
        let (mut w, mut h) = (width.max(1), height.max(1));
        while levels.is_empty() || (levels.len() < MAX_LEVELS && w >= 16 && h >= 16) {
            w = w.div_ceil(2);
            h = h.div_ceil(2);
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("bloom"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            levels.push(Level {
                view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
                width: w,
                height: h,
                down: FullscreenPass::new(device, shader!("bloom_down"), layout, HDR_FORMAT, None),
                up: FullscreenPass::new(device, shader!("bloom_up"), layout, HDR_FORMAT, Some(add)),
            });
        }
        Self { levels, source_size: (width.max(1), height.max(1)) }
    }

    pub(crate) fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) {
        let mut source = scene;
        let mut size = self.source_size;
        for (index, level) in self.levels.iter_mut().enumerate() {
            level.down.refresh(device);
            level.up.refresh(device);
            let step = Step {
                texel: [
                    1.0 / size_f32(size.0),
                    1.0 / size_f32(size.1),
                    if index == 0 { 1.0 } else { 0.0 },
                    0.0,
                ],
            };
            level.down.draw(
                device,
                queue,
                encoder,
                &level.view,
                Some(wgpu::Color::BLACK),
                bytemuck::bytes_of(&step),
                &[(source, sampler)],
            );
            source = &level.view;
            size = (level.width, level.height);
        }
        for pair in (1..self.levels.len()).rev() {
            let (larger, smaller) = self.levels.split_at(pair);
            let (target, from) = (&larger[pair - 1], &smaller[0]);
            let step =
                Step { texel: [1.0 / size_f32(from.width), 1.0 / size_f32(from.height), 0.0, 0.0] };
            target.up.draw(
                device,
                queue,
                encoder,
                &target.view,
                None,
                bytemuck::bytes_of(&step),
                &[(&from.view, sampler)],
            );
        }
    }

    /// The finished bloom at half resolution.
    pub(crate) fn result(&self) -> &wgpu::TextureView {
        &self.levels[0].view
    }
}

/// Texture sizes are far below `2^24`.
#[allow(clippy::cast_precision_loss)]
const fn size_f32(size: u32) -> f32 {
    size as f32
}
