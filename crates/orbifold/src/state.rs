// SPDX-License-Identifier: GPL-2.0-or-later

use std::f32::consts::{GOLDEN_RATIO, TAU};

use aether_effect::Update;
use aether_effect::motion::Spring;
use glam::{Mat3, Vec3};

#[repr(C)]
#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy, Debug, PartialEq)]
pub(crate) struct FieldUniform {
    phase: [f32; 4],
    light: [f32; 4],
    detail: [f32; 4],
}

#[repr(C)]
#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy, Debug, PartialEq)]
pub(crate) struct ResolveUniform {
    screen: [f32; 4],
    axes: [[f32; 4]; 3],
}

#[derive(Default)]
pub(crate) struct State {
    breath: Spring,
    energy: Spring,
    swell: Spring,
    orbit: f32,
    view: Mat3,
    tau: f32,
    fiber: f32,
    focus: Spring,
    electric: Spring,
    magnetic: Spring,
    shimmer: Spring,
    glint: f32,
    zoom: f32,
    harmonics: f32,
}

impl State {
    pub(crate) fn step(&mut self, update: &Update<'_>) {
        let dt = update.dt.clamp(0.0, 0.25);
        let speed = update.feel.speed;
        let b = &update.drives.bands;
        self.zoom = update.look.get("zoom");
        self.harmonics = update.look.get("harmonics");

        self.breath.step(b[0].push, 1.5, 0.85, dt);
        self.energy.step(b[1].push, 3.5, 1.0, dt);
        self.energy.kick(5.0 * b[1].strike);
        self.swell.step(b[2].push, 1.1, 0.9, dt);

        // Integrate speeds, never positions. In silence all clocks follow
        // Feel.speed, including at zero when the host suspends drawing.
        let advance = |angle: f32, rate: f32| (angle + dt * rate).rem_euclid(TAU);
        self.orbit = advance(self.orbit, 0.026 * speed + 0.14 * b[3].push);
        self.tau = advance(self.tau, 0.18 * speed + 1.25 * b[4].push);
        self.fiber = advance(self.fiber, -0.27 * speed - 1.55 * b[5].push);
        self.focus.step(b[6].push, 2.0, 1.0, dt);
        self.electric.step(b[7].push, 3.0, 1.0, dt);
        self.magnetic.step(b[8].push, 3.0, 1.0, dt);
        self.shimmer.step(b[9].push, 4.0, 1.0, dt);
        self.glint = advance(self.glint, 0.71 * speed + 5.0 * b[9].push);

        // Look down a vertex of (0, 1, φ) and its cyclic permutations.
        let vertex = Vec3::new(0.0, 1.0, GOLDEN_RATIO).normalize();
        let basis = Mat3::from_cols(Vec3::X.cross(vertex), Vec3::X, vertex);
        self.view = basis
            * Mat3::from_rotation_y(0.62 * self.orbit.sin())
            * Mat3::from_rotation_z(self.orbit);
    }

    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn uniforms(&self, width: u32, height: u32) -> (FieldUniform, ResolveUniform) {
        let (sin, cos) = self.tau.sin_cos();
        let response = |s: Spring| s.value / (1.0 + s.value);
        let field = FieldUniform {
            phase: [cos, sin, self.fiber, self.glint],
            light: [
                response(self.energy),
                response(self.swell),
                response(self.focus),
                response(self.shimmer),
            ],
            detail: [response(self.electric), response(self.magnetic), self.harmonics, 0.0],
        };

        let radius = self.zoom.max(0.6) * (0.86 + 0.24 * response(self.breath));
        let pixel = 2.0 / (radius * width.min(height).max(1) as f32);
        let resolve = ResolveUniform {
            screen: [width as f32 * 0.5, height as f32 * 0.5, pixel, 0.0],
            axes: self.view.to_cols_array_2d().map(|[x, y, z]| [x, y, z, 0.0]),
        };
        (field, resolve)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use aether_effect::contract::Harness;
    use aether_effect::{Drives, Feel, Look};

    use super::*;
    use crate::Orbifold;

    #[test]
    fn zero_speed_in_silence_is_static() {
        let mut state = State::default();
        let update = Update {
            drives: &Drives::default(),
            feel: &Feel { speed: 0.0, ..Feel::default() },
            look: &Look::resolve(Orbifold::INFO.controls, &BTreeMap::new()),
            dt: 0.25,
            aspect: 64.0 / 27.0,
        };
        state.step(&update);
        let before = state.uniforms(5120, 2160);
        for _ in 0..120 {
            state.step(&update);
        }
        assert_eq!(before, state.uniforms(5120, 2160));
    }

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn field_is_invariant_under_the_three_icosahedral_rotations() {
        let Some(harness) = Harness::new() else {
            eprintln!("no GPU adapter; skipping");
            return;
        };
        let mut effect = Orbifold::new();
        harness.prepare(&mut effect).unwrap();
        effect.state.step(&Update {
            drives: &Drives::default(),
            feel: &Feel::default(),
            look: &Look::resolve(Orbifold::INFO.controls, &BTreeMap::new()),
            dt: 0.2,
            aspect: 16.0 / 9.0,
        });
        let view = effect.state.view;
        let reference = harness.render(&mut effect).unwrap();
        let mut difference = |rotation: Mat3| {
            effect.state.view = rotation * view;
            let pixels = harness.render(&mut effect).unwrap();
            reference
                .iter()
                .flatten()
                .zip(pixels.iter().flatten())
                .map(|(a, b)| (a - b).abs())
                .sum::<f32>()
                / reference.len() as f32
        };
        // Edge midpoint, face center and vertex in the same coordinates
        // as the shader. A generic rotation must still move the picture.
        for (axis, order) in
            [(Vec3::Z, 2.0), (Vec3::ONE, 3.0), (Vec3::new(0.0, 1.0, GOLDEN_RATIO), 5.0)]
        {
            let error = difference(Mat3::from_axis_angle(axis.normalize(), TAU / order));
            assert!(error < 0.001, "order {order} changed the picture by {error}");
        }
        assert!(difference(Mat3::from_rotation_y(0.3)) > 0.01);
    }
}
