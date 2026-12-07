// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! The shared frame: HDR effect, cross-fade, bloom, tonemap, and the panel.
//!
//! Every frame goes the same way whatever the effect:
//!
//! 1. The current effect draws into a full-resolution HDR target.
//! 2. While switching, the previous effect draws into a second target that is
//!    faded over the first.
//! 3. Bloom: the HDR image is halved down a chain of smaller targets, then
//!    blurred back up and added to itself.
//! 4. Finish: `AgX` tonemapping, sRGB encoding, and a fine dither so smooth
//!    gradients never band, written to the output.
//! 5. The egui panel is painted on top by [`UiLayer`].

mod bloom;
mod ui;

use aether_effect::pass::{FullscreenPass, PassLayout, linear_sampler};
use aether_effect::{Effect, EffectFrame, HDR_FORMAT, shader};

pub use ui::{UiLayer, UiPaint};

use bloom::Bloom;

/// How strongly Glow 1 adds the blurred image back.
const BLOOM_AT_GLOW_ONE: f32 = 0.09;

/// What to draw this frame.
pub struct Layers<'a> {
    /// The effect being shown.
    pub effect: &'a mut dyn Effect,
    /// The effect being faded out and how much of it is left, from 1 to 0.
    pub fading: Option<(&'a mut dyn Effect, f32)>,
    /// The Glow slider, from 0 to 2.
    pub glow: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FinishUniform {
    /// Bloom strength, sRGB encode flag, frame counter, unused.
    settings: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MixUniform {
    amount: [f32; 4],
}

/// The engine's frame pipeline for one output size and format.
pub struct Renderer {
    output_format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    scene: Target,
    /// Allocated lazily only while cross-fading between two effects.
    fade: Option<(Target, wgpu::BindGroup)>,
    bloom: Bloom,
    mix: FullscreenPass,
    finish: FullscreenPass,
    finish_bind: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    frame: u32,
}

struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Target {
    fn new(device: &wgpu::Device, label: &str, width: u32, height: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self { texture, view }
    }
}

impl Renderer {
    /// Builds the pipeline for an output of `width` by `height` in `output_format`.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        output_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        let over = wgpu::BlendState::ALPHA_BLENDING;
        let mix = FullscreenPass::new(
            device,
            shader!("mix"),
            PassLayout { uniform_bytes: 16, textures: 1 },
            HDR_FORMAT,
            Some(over),
        );
        let finish = FullscreenPass::new(
            device,
            shader!("finish"),
            PassLayout { uniform_bytes: 16, textures: 2 },
            output_format,
            None,
        );
        let sampler = linear_sampler(device, "frame");
        let scene = Target::new(device, "scene", width, height);
        let bloom = Bloom::new(device, width, height, &scene.view, &sampler);
        let finish_bind =
            finish.bind_group(device, &[(&scene.view, &sampler), (bloom.result(), &sampler)]);
        Self {
            output_format,
            width: width.max(1),
            height: height.max(1),
            scene,
            fade: None,
            bloom,
            mix,
            finish,
            finish_bind,
            sampler,
            frame: 0,
        }
    }

    /// The output format this renderer writes.
    #[must_use]
    pub fn output_format(&self) -> wgpu::TextureFormat {
        self.output_format
    }

    /// Rebuilds the targets for a new output size. Zero sizes are ignored.
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if width == 0 || height == 0 || (width == self.width && height == self.height) {
            return;
        }
        self.width = width;
        self.height = height;
        self.scene = Target::new(device, "scene", width, height);
        self.fade = None;
        self.bloom.resize(device, width, height, &self.scene.view, &self.sampler);
        self.finish_bind = self.finish.bind_group(
            device,
            &[(&self.scene.view, &self.sampler), (self.bloom.result(), &self.sampler)],
        );
    }

    /// Records one whole frame into `output`.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        layers: Layers<'_>,
    ) {
        self.frame = self.frame.wrapping_add(1);
        self.mix.refresh(device);
        self.finish.refresh(device);
        draw_effect(
            device,
            queue,
            encoder,
            &self.scene.view,
            self.width,
            self.height,
            layers.effect,
        );
        if let Some((old, left)) = layers.fading {
            let (fade, mix_bind) = self.fade.get_or_insert_with(|| {
                let target = Target::new(device, "fade", self.width, self.height);
                let bind = self.mix.bind_group(device, &[(&target.view, &self.sampler)]);
                (target, bind)
            });
            draw_effect(device, queue, encoder, &fade.view, self.width, self.height, old);
            let uniform = MixUniform { amount: [left.clamp(0.0, 1.0), 0.0, 0.0, 0.0] };
            self.mix.draw_bound(
                queue,
                encoder,
                &self.scene.view,
                None,
                bytemuck::bytes_of(&uniform),
                mix_bind,
            );
        } else {
            self.fade = None;
        }
        let strength = layers.glow.clamp(0.0, 2.0) * BLOOM_AT_GLOW_ONE;
        if strength > 1e-4 {
            self.bloom.render(device, encoder);
        }
        let srgb = if self.output_format.is_srgb() { 0.0 } else { 1.0 };
        let uniform = FinishUniform { settings: [strength, srgb, frame_f32(self.frame % 64), 0.0] };
        self.finish.draw_bound(
            queue,
            encoder,
            output,
            Some(wgpu::Color::BLACK),
            bytemuck::bytes_of(&uniform),
            &self.finish_bind,
        );
    }

    /// The HDR scene texture, for tools that read it back.
    #[must_use]
    pub fn scene_texture(&self) -> &wgpu::Texture {
        &self.scene.texture
    }
}

fn draw_effect(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    width: u32,
    height: u32,
    effect: &mut dyn Effect,
) {
    let mut frame = EffectFrame { device, queue, encoder, target, width, height };
    effect.render(&mut frame);
}

/// The frame counter is wrapped below 64.
#[allow(clippy::cast_precision_loss)]
const fn frame_f32(frame: u32) -> f32 {
    frame as f32
}

#[cfg(test)]
mod tests {
    use aether_effect::pass::validate;

    #[test]
    fn the_frame_shaders_validate() {
        for (name, source) in [
            ("mix", include_str!("shaders/mix.wgsl")),
            ("finish", include_str!("shaders/finish.wgsl")),
            ("bloom_down", include_str!("shaders/bloom_down.wgsl")),
            ("bloom_up", include_str!("shaders/bloom_up.wgsl")),
        ] {
            if let Err(error) = validate(name, source) {
                panic!("{error}");
            }
        }
    }
}
