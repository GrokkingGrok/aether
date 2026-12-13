// SPDX-License-Identifier: GPL-2.0-or-later

use std::f32::consts::TAU;

use aether_effect::Update;
use aether_effect::motion::Spring;

use crate::geometry::STEP;

#[derive(Default)]
pub(crate) struct State {
    travel: f32,
    breath: Spring,
    pulse: Spring,
    density: Spring,
    roll: f32,
    spin: f32,
    flow: f32,
    threads: Spring,
    shimmer: Spring,
    glint: f32,
    depth: Spring,
    lens: f32,
    fibers: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Frame {
    screen: [f32; 4],
    camera: [f32; 4],
    phase: [f32; 4],
    light: [f32; 4],
    detail: [f32; 4],
}

impl State {
    pub(crate) fn step(&mut self, update: &Update<'_>) {
        let dt = update.dt.clamp(0.0, 0.25);
        let speed = update.feel.speed;
        let b = &update.drives.bands;
        let advance = |angle: f32, rate: f32| (angle + dt * rate).rem_euclid(TAU);
        self.lens = update.look.get("lens");
        self.fibers = update.look.get("fibers");

        // The same left action transports the camera and its frame,
        // so travelling one cell is a seamless loop on the quotient.
        self.breath.step(b[0].push, 1.1, 0.95, dt);
        self.travel =
            (self.travel + dt * (0.047 * speed + 0.19 * self.breath.value)).rem_euclid(STEP);
        self.pulse.step(b[1].push, 3.5, 0.92, dt);
        self.pulse.kick(5.0 * b[1].strike);
        self.density.step(b[2].push, 1.8, 1.0, dt);
        self.roll = advance(self.roll, 0.022 * speed + 0.12 * b[3].push);
        self.spin = advance(self.spin, 0.32 * speed + 1.9 * b[4].push);
        self.flow = advance(self.flow, 0.84 * speed + 4.6 * b[5].push);
        self.threads.step(b[6].push, 2.8, 1.0, dt);
        self.shimmer.step(b[7].push, 3.5, 1.0, dt);
        self.glint = advance(self.glint, 0.7 * speed + 5.8 * b[8].push);
        self.depth.step(b[9].push, 3.0, 1.0, dt);
    }

    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn frame(&self, width: u32, height: u32) -> Frame {
        let (s, c) = self.travel.sin_cos();
        let (sr, cr) = self.roll.sin_cos();
        let (st, ct) = self.spin.sin_cos();
        let response = |spring: Spring| spring.value / (1.0 + spring.value);
        let lens = self.lens.max(0.65) * (1.0 + 0.105 * response(self.breath));
        let short = width.min(height).max(1) as f32;
        Frame {
            screen: [short / width.max(1) as f32, short / height.max(1) as f32, 2.0 / short, lens],
            camera: [c, s, cr, sr],
            phase: [ct, st, self.flow, self.glint],
            light: [
                response(self.pulse),
                response(self.density),
                response(self.threads),
                response(self.shimmer),
            ],
            detail: [response(self.depth), self.fibers, 0.0, 0.0],
        }
    }

    pub(crate) fn show_fibers(&self) -> bool {
        self.fibers > 0.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use aether_effect::contract::Harness;
    use aether_effect::{Drives, Feel, Look};

    use super::*;
    use crate::Dodeca;

    #[test]
    fn silence_with_speed_zero_stops_every_clock() {
        let mut state = State::default();
        let update = Update {
            drives: &Drives::default(),
            feel: &Feel { speed: 0.0, ..Feel::default() },
            look: &Look::resolve(Dodeca::INFO.controls, &BTreeMap::new()),
            dt: 0.25,
            aspect: 64.0 / 27.0,
        };
        state.step(&update);
        let start = state.frame(5120, 2160);
        for _ in 0..120 {
            state.step(&update);
        }
        assert_eq!(start, state.frame(5120, 2160));
    }

    #[test]
    fn one_cell_of_travel_repeats_the_view_without_a_seam() {
        let Some(harness) = Harness::new() else {
            eprintln!("no GPU adapter; skipping");
            return;
        };
        let mut effect = Dodeca::new();
        harness.prepare(&mut effect).unwrap();
        effect.state.step(&Update {
            drives: &Drives::default(),
            feel: &Feel::default(),
            look: &Look::resolve(Dodeca::INFO.controls, &BTreeMap::new()),
            dt: 0.19,
            aspect: 16.0 / 9.0,
        });
        let mut at = |travel| {
            effect.state.travel = travel;
            harness.render(&mut effect).unwrap()
        };
        let start = at(0.0);
        let difference = |pixels: Vec<[f32; 3]>| {
            start
                .iter()
                .flatten()
                .zip(pixels.iter().flatten())
                .map(|(a, b)| (a - b).abs())
                .sum::<f32>()
        };
        let moved = difference(at(0.12));
        let wrap = difference(at(STEP));
        assert!(moved > 1.0 && wrap < 0.02 * moved, "travel: {moved}, wrap: {wrap}");
    }
}
