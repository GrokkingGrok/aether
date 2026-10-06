// SPDX-License-Identifier: GPL-2.0-or-later

//! A plain effect that proves the contract: ten stripes, one per band.

use crate::color::PaletteTexture;
use crate::pass::{FullscreenPass, PassLayout};
use crate::{
    BAND_COUNT, Control, ControlKind, Effect, EffectFrame, EffectInfo, Gpu, HDR_FORMAT, Update,
};

static INFO: EffectInfo = EffectInfo {
    id: "test-pattern",
    name: "Test pattern",
    accent: [150, 150, 160],
    band_roles: ["Stripe 1"; BAND_COUNT],
    controls: &[Control {
        id: "palette",
        label: "Palette",
        help: "Colors of the stripes.",
        kind: ControlKind::Palette { default: 0 },
    }],
};

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    glow: [f32; 12],
    phase: [f32; 4],
}

/// Ten vertical stripes. Each band brightens its stripe and turns its color.
///
/// It exists for the engine's own tests and as the smallest example of an
/// effect; the registry does not list it.
#[derive(Debug, Default)]
pub struct TestPattern {
    pass: Option<FullscreenPass>,
    palettes: Option<PaletteTexture>,
    glow: [f32; BAND_COUNT],
    turn: [f32; BAND_COUNT],
    palette: f32,
    drift: f32,
}

impl TestPattern {
    /// A test pattern with nothing built yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Effect for TestPattern {
    fn info(&self) -> &'static EffectInfo {
        &INFO
    }

    fn prepare(&mut self, gpu: &Gpu<'_>) {
        let layout = PassLayout { uniform_bytes: 64, textures: 1 };
        self.pass = Some(FullscreenPass::new(
            gpu.device,
            crate::shader!("test_pattern"),
            layout,
            HDR_FORMAT,
            None,
        ));
        self.palettes = Some(PaletteTexture::new(gpu.device, gpu.queue));
    }

    fn update(&mut self, update: &Update<'_>) {
        for (index, band) in update.drives.bands.iter().enumerate() {
            self.glow[index] = band.push;
            self.turn[index] = (self.turn[index] + band.push * update.dt * 0.5).fract();
        }
        self.drift = (self.drift + update.feel.speed * update.dt * 0.05).fract();
        self.palette = update.look.get("palette");
    }

    fn render(&mut self, frame: &mut EffectFrame<'_>) {
        let (Some(pass), Some(palettes)) = (self.pass.as_mut(), self.palettes.as_ref()) else {
            return;
        };
        pass.refresh(frame.device);
        let mut uniform = Uniform { glow: [0.0; 12], phase: [self.drift, self.palette, 0.0, 0.0] };
        uniform.glow[..BAND_COUNT].copy_from_slice(&self.glow);
        uniform.glow[10] = self.turn.iter().sum();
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
