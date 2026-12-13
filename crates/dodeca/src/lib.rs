// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! A flight through the Poincaré dodecahedral space.
//!
//! Lift the camera and the field to S³ instead of marching through faces
//! per screen pixel. One additive draw expands the quotient edges and
//! fiber strands into narrow, antialiased HDR strips in the camera frame.

mod geometry;
mod state;

use aether_effect::pass::{FullscreenPass, PassLayout};
use aether_effect::{
    Control, ControlKind, Effect, EffectFrame, EffectInfo, Gpu, HDR_FORMAT, Update, shader,
};

use geometry::Geometry;
use state::{Frame, State};

const EDGE_STEPS: u32 = 10;
const NEAR_STEPS: u32 = 448;
const FAR_STEPS: u32 = 96;
const NEAR_STRANDS: u32 = 5;

static INFO: EffectInfo = EffectInfo {
    id: "dodeca",
    name: "Dodeca",
    accent: [52, 197, 255],
    band_roles: [
        "Flight: pushes the camera through the portals and breathes the lens",
        "Pulse: kicks light the pentagonal edges",
        "Energy: brightens the circulating field",
        "Roll: gently turns the camera through each cell",
        "Spin: rotates the electric and magnetic strands",
        "Flow: sends light along the closed fibers",
        "Threads: brings out the fine polarization filaments",
        "Shimmer: lights the etched lines along each portal",
        "Glints: sweeps highlights along the edges",
        "Depth: lifts the distant cells out of the dark",
    ],
    controls: &[
        Control {
            id: "lens",
            label: "Lens",
            help: "Pull back for a wider view or move closer to the central portals.",
            kind: ControlKind::Slider { min: 0.65, max: 1.6, default: 1.0 },
        },
        Control {
            id: "fibers",
            label: "Fibers",
            help: "Balance the glowing field strands against the pentagonal portals.",
            kind: ControlKind::Slider { min: 0.0, max: 2.0, default: 1.0 },
        },
    ],
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    frame: Frame,
    sampling: [u32; 4],
    geometry: Geometry,
}

struct Resources {
    pass: FullscreenPass,
    bind: wgpu::BindGroup,
    uniform: Uniform,
}

/// A view inside the spherical 120-cell.
#[derive(Default)]
pub struct Dodeca {
    state: State,
    resources: Option<Resources>,
}

impl Dodeca {
    /// Menu entry and panel controls.
    pub const INFO: &'static EffectInfo = &INFO;

    /// Start at the center of a cell looking through a pentagonal face.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Effect for Dodeca {
    fn info(&self) -> &'static EffectInfo {
        &INFO
    }

    fn prepare(&mut self, gpu: &Gpu<'_>) {
        let blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        };
        let pass = FullscreenPass::new(
            gpu.device,
            shader!("dodeca"),
            PassLayout { uniform_bytes: size_of::<Uniform>() as u64, textures: 0 },
            HDR_FORMAT,
            Some(blend),
        );
        let bind = pass.bind_group(gpu.device, &[]);
        let uniform = Uniform {
            frame: self.state.frame(1, 1),
            sampling: [EDGE_STEPS, NEAR_STEPS, FAR_STEPS, NEAR_STRANDS],
            geometry: Geometry::new(),
        };
        self.resources = Some(Resources { pass, bind, uniform });
    }

    fn update(&mut self, update: &Update<'_>) {
        self.state.step(update);
    }

    fn render(&mut self, frame: &mut EffectFrame<'_>) {
        let Some(res) = self.resources.as_mut() else {
            return;
        };
        res.pass.refresh(frame.device);
        res.uniform.frame = self.state.frame(frame.width, frame.height);
        // Ten unique edges and five portal bevels per cell. Antipodes
        // share a fiber, leaving five near lifts and 55 distant ones.
        let portals = 120 * (10 + 5) * EDGE_STEPS;
        let strands = if self.state.show_fibers() {
            5 * NEAR_STRANDS * NEAR_STEPS + 55 * FAR_STEPS
        } else {
            0
        };
        res.pass.draw_vertices_bound(
            frame.queue,
            frame.encoder,
            frame.target,
            Some(wgpu::Color { r: 0.00008, g: 0.00012, b: 0.00065, a: 1.0 }),
            bytemuck::bytes_of(&res.uniform),
            &res.bind,
            0..6 * (portals + strands),
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shader_validates() {
        let source = aether_effect::shader!("dodeca");
        aether_effect::pass::validate(source.label, source.embedded).unwrap();
    }
}
