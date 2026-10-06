// SPDX-License-Identifier: GPL-2.0-or-later

//! Everything the kaleidoscope remembers between frames.
//!
//! Music only ever changes rates and spring targets here, so the picture moves
//! continuously however jumpy the sound is.

use std::f32::consts::{FRAC_PI_8, SQRT_2, TAU};

use aether_effect::Update;
use aether_effect::motion::{Spring, drift};

use crate::Uniform;

/// How many shockwave rings can be in flight at once.
pub(crate) const RINGS: usize = 4;

/// The fold is the identity this far from its mirrors, softness included.
const ANCHOR_MARGIN: f32 = 0.05;
/// Most softness the folds get, in world units.
const SOFTNESS_MAX: f32 = 0.04;
/// Room left on screen for ripple and shockwave displacement.
const DISPLACEMENT_SLACK: f32 = 1.1;

#[derive(Debug, Clone, Copy, Default)]
struct Ring {
    radius: f32,
    strength: f32,
}

/// The kaleidoscope's motion.
#[derive(Debug, Clone)]
pub(crate) struct State {
    time: f32,
    aspect: f32,
    zoom: f32,
    zoom_rate: Spring,
    rings: [Ring; RINGS],
    core: Spring,
    morph: f32,
    spin: f32,
    spin_rate: Spring,
    curl: Spring,
    palette_phase: f32,
    palette: f32,
    mirrors: f32,
    softness: Spring,
    ripple_phase: f32,
    ripple: Spring,
    flash: f32,
    sparkle: Spring,
    halo: Spring,
}

impl Default for State {
    fn default() -> Self {
        Self {
            time: 0.0,
            aspect: 16.0 / 9.0,
            zoom: 0.0,
            zoom_rate: Spring::at(0.0),
            rings: [Ring::default(); RINGS],
            core: Spring::at(0.0),
            morph: 0.0,
            spin: 0.0,
            spin_rate: Spring::at(0.0),
            curl: Spring::at(0.42),
            palette_phase: 0.0,
            palette: 0.0,
            mirrors: 6.0,
            softness: Spring::at(SOFTNESS_MAX),
            ripple_phase: 0.0,
            ripple: Spring::at(0.0),
            flash: 0.0,
            sparkle: Spring::at(0.0),
            halo: Spring::at(0.0),
        }
    }
}

impl State {
    /// Advances by one frame.
    pub(crate) fn step(&mut self, update: &Update<'_>) {
        let dt = update.dt.clamp(0.0, 0.25);
        let speed = update.feel.speed;
        let bands = &update.drives.bands;
        self.time += dt * speed;
        self.aspect = update.aspect.max(0.1);
        self.palette = update.look.get("palette");
        self.mirrors = update.look.get("mirrors").round().clamp(3.0, 12.0);

        // Surge: the sub pushes the zoom on, kicks lunge into it.
        let surge = bands[0];
        self.zoom_rate.step(0.09 * speed + 0.6 * surge.push, 0.9, 1.0, dt);
        self.zoom_rate.kick(surge.strike * 1.4);
        self.zoom += self.zoom_rate.value.max(-0.05) * dt;
        self.zoom = self.zoom.rem_euclid(4096.0);

        // Pulse: kicks send rings out from the center and light the core.
        let pulse = bands[1];
        for ring in &mut self.rings {
            ring.radius += dt * (0.9 + 0.8 * ring.strength);
            ring.strength *= (-dt * 1.8).exp();
        }
        if pulse.strike > 0.06 {
            let weakest = self
                .rings
                .iter_mut()
                .min_by(|a, b| a.strength.total_cmp(&b.strength))
                .expect("there are rings");
            *weakest = Ring { radius: 0.0, strength: pulse.strike.min(2.0) };
        }
        self.core.step(pulse.level, 2.5, 1.0, dt);

        // Morph: the bass line walks the anchor through the wedge.
        self.morph += dt * (0.02 * speed + 0.22 * bands[2].push);

        // Spin: turns the whole mandala; which way drifts slowly.
        let spin = bands[3];
        let direction = if drift(self.time * 0.017, 9.0) >= 0.0 { 1.0 } else { -1.0 };
        self.spin_rate.step(direction * (0.03 * speed + 0.55 * spin.push), 0.6, 1.0, dt);
        self.spin_rate.kick(direction * spin.strike * 0.9);
        self.spin = (self.spin + self.spin_rate.value * dt).rem_euclid(TAU);

        // Curl: twists the copies into spirals.
        let base_curl = 0.42 + 0.3 * drift(self.time * 0.031 + self.morph * 0.4, 2.2);
        self.curl.step(base_curl + 0.5 * bands[4].push, 0.7, 1.0, dt);

        // Color flow.
        self.palette_phase =
            (self.palette_phase + dt * (0.012 * speed + 0.16 * bands[5].push)).rem_euclid(1.0);

        // Facets: presence crisps the folds.
        let facets = bands[6].push.min(1.5) / 1.5;
        self.softness.step(SOFTNESS_MAX * (1.0 - facets) + 0.002, 1.4, 1.0, dt);

        // Ripple: a shimmer that runs outward.
        let ripple = bands[7];
        self.ripple_phase =
            (self.ripple_phase + dt * (1.5 + 7.0 * ripple.push)).rem_euclid(TAU * 64.0);
        self.ripple.step(ripple.push, 3.0, 1.0, dt);
        self.flash = (self.flash * (-dt * 7.0).exp()).max(ripple.strike.min(2.0));

        self.sparkle.step(bands[8].push, 3.0, 1.0, dt);
        self.halo.step(bands[9].push, 2.0, 1.0, dt);
    }

    #[cfg(test)]
    pub(crate) fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom;
    }

    /// The fixed point of the folding map, inside the fold's wedge.
    fn anchor(&self) -> [f32; 2] {
        let radius = 0.65 + 0.15 * drift(self.morph, 1.3);
        let angle = FRAC_PI_8 + 0.2 * drift(self.morph * 0.8, 4.1);
        [radius * angle.cos(), radius * angle.sin()]
    }

    /// How much each fold step magnifies.
    fn scale(&self) -> f32 {
        1.8 + 0.2 * drift(self.time * 0.019 + self.morph * 0.15, 7.7)
    }

    /// The shader's view of this frame.
    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn uniform(&self, width: u32, height: u32) -> Uniform {
        let anchor = self.anchor();
        let scale = self.scale();
        // The zoom only stays seamless while the most zoomed-out view keeps
        // inside the region where the fold leaves points alone.
        let reach = (self.aspect * self.aspect + 1.0).sqrt() * DISPLACEMENT_SLACK;
        let world_per_screen = 0.9 * ANCHOR_MARGIN * scale / reach;
        debug_assert!(anchor[1] - SOFTNESS_MAX >= ANCHOR_MARGIN);
        debug_assert!((anchor[0] - anchor[1]) / SQRT_2 - SOFTNESS_MAX >= ANCHOR_MARGIN);
        let mut rings = [[0.0; 4]; RINGS];
        for (slot, ring) in rings.iter_mut().zip(&self.rings) {
            *slot = [ring.radius, ring.strength, 0.0, 0.0];
        }
        Uniform {
            frame: [
                width as f32 / height.max(1) as f32,
                2.0 / height.max(1) as f32,
                self.zoom.fract(),
                self.time,
            ],
            anchor: [anchor[0], anchor[1], scale, world_per_screen],
            fold: [
                self.curl.value,
                self.softness.value.clamp(0.001, SOFTNESS_MAX),
                self.mirrors,
                self.spin,
            ],
            color: [
                self.palette_phase,
                self.palette,
                self.core.value.max(0.0),
                self.sparkle.value.max(0.0),
            ],
            shine: [
                self.halo.value.max(0.0),
                self.ripple_phase,
                self.ripple.value.max(0.0),
                self.flash,
            ],
            rings,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::SQRT_2;

    use super::{ANCHOR_MARGIN, SOFTNESS_MAX, State};

    #[test]
    fn the_anchor_never_leaves_the_seamless_region() {
        let mut state = State::default();
        for step in 0..20_000_u16 {
            state.morph = f32::from(step) * 0.05;
            let [x, y] = state.anchor();
            assert!(y - SOFTNESS_MAX >= ANCHOR_MARGIN, "too near the floor at {x}, {y}");
            assert!(
                (x - y) / SQRT_2 - SOFTNESS_MAX >= ANCHOR_MARGIN,
                "too near the diagonal at {x}, {y}"
            );
        }
    }
}
