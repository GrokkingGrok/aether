// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! An endless self-similar kaleidoscope zoom steered by the music.
//!
//! The fractal is one folding map, iterated per pixel:
//!
//! `q -> anchor + scale * rotate(curl) * (fold(q) - anchor)`
//!
//! `fold` mirrors the plane into one wedge, and `anchor` sits inside that
//! wedge, so `anchor` is always a fixed point of the map. Zooming into the
//! anchor by `scale` (turning by `curl` as it goes) therefore shows exactly
//! the same picture as one more iteration. The shader only ever draws a
//! fraction of one such step, so the zoom never runs out of precision, and
//! the anchor, scale, and curl drift and follow the music, so it never repeats.
//!
//! A screen-space kaleidoscope of 3 to 12 mirrors is folded on top. Because
//! every term in the shade function is invariant under that 2M-fold symmetry,
//! Pass 1 shades only one fundamental wedge (clipped by a 4-triangle fan) into
//! an HDR wedge target, and Pass 2 folds the screen onto that wedge with one
//! bilinear lookup per pixel.

mod state;

use aether_effect::color::PaletteTexture;
use aether_effect::pass::{FullscreenPass, PassLayout, linear_sampler};
use aether_effect::{
    Control, ControlKind, Effect, EffectFrame, EffectInfo, Gpu, HDR_FORMAT, Update, shader,
};

use state::{State, WedgeKey, WedgeSize};

/// Maximum fractal iterations per pixel.
pub(crate) const MAX_STEPS: usize = 32;

/// Number of vertices in the 4-triangle wedge fan.
const FAN_VERTICES: u32 = 12;

static INFO: EffectInfo = EffectInfo {
    id: "kaleido",
    name: "Kaleidoscope",
    accent: [168, 120, 236],
    band_roles: [
        "Surge: pushes the zoom forward; hits lunge into it",
        "Pulse: kicks send shockwave rings out from the center",
        "Morph: the bass line reshapes the fractal",
        "Spin: turns the whole kaleidoscope",
        "Curl: twists the arms into spirals",
        "Color flow: moves the palette through the bands",
        "Facets: sharpens the folds from liquid to crystal",
        "Ripple: a fine shimmer that runs outward",
        "Sparkle: glints on the bright filaments",
        "Halo: glow and an iridescent sheen",
    ],
    controls: &[
        Control {
            id: "palette",
            label: "Palette",
            help: "The colors the fractal flows through.",
            kind: ControlKind::Palette { default: 0 },
        },
        Control {
            id: "mirrors",
            label: "Mirrors",
            help: "How many wedges the kaleidoscope folds the picture into.",
            kind: ControlKind::Stepper { min: 3, max: 12, default: 6 },
        },
    ],
};

/// Uniform block for Pass 1 (`kaleido_wedge.wgsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct WedgeUniform {
    pub frame: [f32; 4],
    pub anchor: [f32; 4],
    pub rot_scale: [f32; 4],
    pub fold_params: [f32; 4],
    pub escape_params: [f32; 4],
    pub color: [f32; 4],
    pub shine: [f32; 4],
    pub wedge_geo: [f32; 4],
    pub wedge_uv: [f32; 4],
    pub fan: [f32; 4],
    pub counts: [u32; 4],
    pub rings: [[f32; 4]; state::RINGS],
    pub weights: [[f32; 4]; MAX_STEPS],
}

/// Uniform block for Pass 2 (`kaleido_resolve.wgsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ResolveUniform {
    pub screen: [f32; 4],
    pub fold: [f32; 4],
    pub uv: [f32; 4],
}

struct WedgeTarget {
    key: WedgeKey,
    size: WedgeSize,
    view: wgpu::TextureView,
    resolve_bind: wgpu::BindGroup,
}

struct Resources {
    wedge_pass: FullscreenPass,
    wedge_bind: wgpu::BindGroup,
    resolve_pass: FullscreenPass,
    wedge_sampler: wgpu::Sampler,
    wedge_target: Option<WedgeTarget>,
}

/// The kaleidoscope effect.
#[derive(Default)]
pub struct Kaleido {
    state: State,
    resources: Option<Resources>,
}

impl Kaleido {
    /// Static description of the kaleidoscope effect.
    pub const INFO: &'static EffectInfo = &INFO;

    /// A kaleidoscope at its starting point.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Effect for Kaleido {
    fn info(&self) -> &'static EffectInfo {
        &INFO
    }

    fn prepare(&mut self, gpu: &Gpu<'_>) {
        let wedge_layout =
            PassLayout { uniform_bytes: size_of::<WedgeUniform>() as u64, textures: 1 };
        let resolve_layout =
            PassLayout { uniform_bytes: size_of::<ResolveUniform>() as u64, textures: 1 };
        let wedge_pass = FullscreenPass::new(
            gpu.device,
            shader!("kaleido_wedge"),
            wedge_layout,
            HDR_FORMAT,
            None,
        );
        let resolve_pass = FullscreenPass::new(
            gpu.device,
            shader!("kaleido_resolve"),
            resolve_layout,
            HDR_FORMAT,
            None,
        );
        let palettes = PaletteTexture::new(gpu.device, gpu.queue);
        let wedge_bind = wedge_pass.bind_group(gpu.device, &[(&palettes.view, &palettes.sampler)]);
        let wedge_sampler = linear_sampler(gpu.device, "kaleido-wedge");
        self.resources = Some(Resources {
            wedge_pass,
            wedge_bind,
            resolve_pass,
            wedge_sampler,
            wedge_target: None,
        });
    }

    fn update(&mut self, update: &Update<'_>) {
        self.state.step(update);
    }

    fn render(&mut self, frame: &mut EffectFrame<'_>) {
        let Some(res) = self.resources.as_mut() else {
            return;
        };
        res.wedge_pass.refresh(frame.device);
        res.resolve_pass.refresh(frame.device);

        let key = self.state.wedge_key(frame.width, frame.height);
        let needs_rebuild = res.wedge_target.as_ref().is_none_or(|target| target.key != key);
        if needs_rebuild {
            let size = State::wedge_size(key);
            let texture = frame.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("kaleido-wedge"),
                size: wgpu::Extent3d {
                    width: size.width,
                    height: size.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let resolve_bind =
                res.resolve_pass.bind_group(frame.device, &[(&view, &res.wedge_sampler)]);
            res.wedge_target = Some(WedgeTarget { key, size, view, resolve_bind });
        }
        let target = res.wedge_target.as_ref().expect("wedge target initialized");
        let (wedge_uniform, resolve_uniform) =
            self.state.uniforms(frame.width, frame.height, target.size);

        res.wedge_pass.draw_vertices_bound(
            frame.queue,
            frame.encoder,
            &target.view,
            Some(wgpu::Color::BLACK),
            bytemuck::bytes_of(&wedge_uniform),
            &res.wedge_bind,
            0..FAN_VERTICES,
        );
        res.resolve_pass.draw_bound(
            frame.queue,
            frame.encoder,
            frame.target,
            Some(wgpu::Color::BLACK),
            bytemuck::bytes_of(&resolve_uniform),
            &target.resolve_bind,
        );
    }
}

#[cfg(test)]
mod tests {
    use aether_effect::pass::validate;

    #[test]
    fn the_shaders_validate() {
        for (name, source) in [
            ("kaleido_wedge", include_str!("shaders/kaleido_wedge.wgsl")),
            ("kaleido_resolve", include_str!("shaders/kaleido_resolve.wgsl")),
        ] {
            if let Err(error) = validate(name, source) {
                panic!("{error}");
            }
        }
    }

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn one_zoom_level_later_is_the_same_picture() {
        use aether_effect::contract::Harness;

        let Some(harness) = Harness::new() else {
            eprintln!("no GPU adapter; skipping");
            return;
        };
        let at = |zoom: f32| {
            let mut effect = super::Kaleido::new();
            harness.prepare(&mut effect).expect("prepares");
            effect.state.set_zoom(zoom);
            harness.render(&mut effect).expect("renders")
        };
        let difference = |a: &[[f32; 3]], b: &[[f32; 3]]| {
            let sum: f32 = a
                .iter()
                .zip(b)
                .map(|(x, y)| (0..3).map(|c| (x[c] - y[c]).abs()).sum::<f32>())
                .sum();
            sum / a.len() as f32
        };
        let start = at(3.0);
        let wrapped = difference(&start, &at(2.999_99));
        let moved = difference(&start, &at(3.05));
        assert!(moved > 1e-3, "the zoom should move the picture ({moved})");
        assert!(wrapped < moved * 0.02, "the zoom loop shows a seam: {wrapped} against {moved}");
    }

    #[test]
    fn the_uniforms_are_whole_numbers_of_vectors() {
        assert_eq!(size_of::<super::WedgeUniform>() % 16, 0);
        assert_eq!(size_of::<super::ResolveUniform>() % 16, 0);
    }
}
