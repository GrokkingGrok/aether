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
//! A screen-space kaleidoscope of 3 to 12 mirrors is folded on top.

mod state;

use aether_effect::color::PaletteTexture;
use aether_effect::pass::{FullscreenPass, PassLayout};
use aether_effect::{
    Control, ControlKind, Effect, EffectFrame, EffectInfo, Gpu, HDR_FORMAT, Update, shader,
};

use state::State;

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

/// The uniform block, matching `Kaleido` in `kaleido.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Uniform {
    /// Aspect, screen units per pixel, zoom fraction, time.
    pub frame: [f32; 4],
    /// Anchor x and y, scale, world units per screen unit.
    pub anchor: [f32; 4],
    /// Curl, fold softness, mirror count, spin.
    pub fold: [f32; 4],
    /// Palette phase, palette row, core glow, sparkle.
    pub color: [f32; 4],
    /// Halo, ripple phase, ripple amount, ripple flash.
    pub shine: [f32; 4],
    /// Shockwave rings: radius, strength, unused, unused.
    pub rings: [[f32; 4]; state::RINGS],
}

/// The kaleidoscope effect.
#[derive(Default)]
pub struct Kaleido {
    state: State,
    pass: Option<FullscreenPass>,
    palettes: Option<PaletteTexture>,
}

impl Kaleido {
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
        let layout = PassLayout { uniform_bytes: size_of::<Uniform>() as u64, textures: 1 };
        self.pass =
            Some(FullscreenPass::new(gpu.device, shader!("kaleido"), layout, HDR_FORMAT, None));
        self.palettes = Some(PaletteTexture::new(gpu.device, gpu.queue));
    }

    fn update(&mut self, update: &Update<'_>) {
        self.state.step(update);
    }

    fn render(&mut self, frame: &mut EffectFrame<'_>) {
        let (Some(pass), Some(palettes)) = (self.pass.as_mut(), self.palettes.as_ref()) else {
            return;
        };
        pass.refresh(frame.device);
        let uniform = self.state.uniform(frame.width, frame.height);
        pass.draw(
            frame.device,
            frame.queue,
            frame.encoder,
            frame.target,
            Some(wgpu::Color::BLACK),
            bytemuck::bytes_of(&uniform),
            &[(&palettes.view, &palettes.sampler)],
        );
    }
}

#[cfg(test)]
mod tests {
    use aether_effect::pass::validate;

    #[test]
    fn the_shader_validates() {
        if let Err(error) = validate("kaleido", include_str!("shaders/kaleido.wgsl")) {
            panic!("{error}");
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
    fn the_uniform_is_a_whole_number_of_vectors() {
        assert_eq!(size_of::<super::Uniform>() % 16, 0);
        assert_eq!(size_of::<super::Uniform>(), 144);
    }
}
