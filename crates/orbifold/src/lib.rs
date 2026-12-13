// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! A stereographic field map of the Seifert base of S³/I*.
//!
//! The central ±1 of the binary icosahedral group acts along the Hopf fiber.
//! On the base this leaves 60 rotations, not 120 reflections. Shade one
//! oriented (2,3,5) domain, then rotate each screen sample into that domain.
//! Keeping both halves of the domain lets a spiral cross a mirror line
//! without reversing its handedness.

mod state;

use aether_effect::pass::{FullscreenPass, PassLayout, linear_sampler};
use aether_effect::{
    Control, ControlKind, Effect, EffectFrame, EffectInfo, Gpu, HDR_FORMAT, Update, shader,
};

use state::{FieldUniform, ResolveUniform, State};

static INFO: EffectInfo = EffectInfo {
    id: "orbifold",
    name: "Orbifold",
    accent: [41, 215, 248],
    band_roles: [
        "Breath: expands the sphere with the sub-bass",
        "Energy: lights the field on each kick",
        "Swell: bends the broad harmonic contours",
        "Orbit: rolls the sphere through the field of view",
        "Spin: turns the electric and magnetic waves together",
        "Flow: winds the spirals around the symmetry points",
        "Focus: sharpens the phase contours",
        "Threads: brings out the electric filaments",
        "Crossing: lights the perpendicular magnetic filaments",
        "Shimmer: sends glints along the threads",
    ],
    controls: &[
        Control {
            id: "zoom",
            label: "Zoom",
            help: "Move closer to the vortices or pull back to see more of the sphere.",
            kind: ControlKind::Slider { min: 0.6, max: 1.8, default: 1.0 },
        },
        Control {
            id: "harmonics",
            label: "Harmonics",
            help: "How densely the fine phase contours run between vortices.",
            kind: ControlKind::Stepper { min: 2, max: 10, default: 5 },
        },
    ],
};

struct Domain {
    short_side: u32,
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

struct Resources {
    field: FullscreenPass,
    field_bind: wgpu::BindGroup,
    resolve: FullscreenPass,
    sampler: wgpu::Sampler,
    domain: Option<Domain>,
}

/// The rotating icosahedral field.
#[derive(Default)]
pub struct Orbifold {
    state: State,
    resources: Option<Resources>,
}

impl Orbifold {
    /// The menu entry, band roles and Look controls.
    pub const INFO: &'static EffectInfo = &INFO;

    /// Starts at the north fivefold vertex.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Effect for Orbifold {
    fn info(&self) -> &'static EffectInfo {
        &INFO
    }

    fn prepare(&mut self, gpu: &Gpu<'_>) {
        let field = FullscreenPass::new(
            gpu.device,
            shader!("orbifold_field"),
            PassLayout { uniform_bytes: size_of::<FieldUniform>() as u64, textures: 0 },
            HDR_FORMAT,
            None,
        );
        let field_bind = field.bind_group(gpu.device, &[]);
        let resolve = FullscreenPass::new(
            gpu.device,
            shader!("orbifold_resolve"),
            PassLayout { uniform_bytes: size_of::<ResolveUniform>() as u64, textures: 1 },
            HDR_FORMAT,
            None,
        );
        self.resources = Some(Resources {
            field,
            field_bind,
            resolve,
            sampler: linear_sampler(gpu.device, "orbifold"),
            domain: None,
        });
    }

    fn update(&mut self, update: &Update<'_>) {
        self.state.step(update);
    }

    fn render(&mut self, frame: &mut EffectFrame<'_>) {
        let Some(res) = self.resources.as_mut() else {
            return;
        };
        res.field.refresh(frame.device);
        res.resolve.refresh(frame.device);

        // The stereographic sector fits in [-.01,.29] × [-.21,.21],
        // including a filtering margin. Keep its density fixed as bass
        // and zoom change, so only a window resize can reallocate it.
        let short_side = frame.width.min(frame.height).max(256);
        if res.domain.as_ref().is_none_or(|d| d.short_side != short_side) {
            let texture = frame.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("orbifold-domain"),
                size: wgpu::Extent3d {
                    width: (short_side * 30).div_ceil(100),
                    height: (short_side * 42).div_ceil(100),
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
            let bind = res.resolve.bind_group(frame.device, &[(&view, &res.sampler)]);
            res.domain = Some(Domain { short_side, view, bind });
        }
        let domain = res.domain.as_ref().expect("domain initialized");
        let (field, resolve) = self.state.uniforms(frame.width, frame.height);
        res.field.draw_bound(
            frame.queue,
            frame.encoder,
            &domain.view,
            Some(wgpu::Color::BLACK),
            bytemuck::bytes_of(&field),
            &res.field_bind,
        );
        res.resolve.draw_bound(
            frame.queue,
            frame.encoder,
            frame.target,
            Some(wgpu::Color::BLACK),
            bytemuck::bytes_of(&resolve),
            &domain.bind,
        );
    }
}

#[cfg(test)]
mod tests {
    use aether_effect::pass::validate;

    #[test]
    fn shaders_validate() {
        for source in
            [aether_effect::shader!("orbifold_field"), aether_effect::shader!("orbifold_resolve")]
        {
            validate(source.label, source.embedded).unwrap();
        }
    }
}
