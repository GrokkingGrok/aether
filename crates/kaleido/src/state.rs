// SPDX-License-Identifier: GPL-2.0-or-later

//! Everything the kaleidoscope remembers between frames.
//!
//! Music only ever changes rates and spring targets here, so the picture moves
//! continuously however jumpy the sound is.

use std::f32::consts::{FRAC_PI_8, PI, SQRT_2, TAU};

use aether_effect::Update;
use aether_effect::color::PALETTES;
use aether_effect::motion::{Spring, drift};

use crate::{MAX_STEPS, ResolveUniform, WedgeUniform};

/// How many shockwave rings can be in flight at once.
pub(crate) const RINGS: usize = 4;

/// Texel padding around the fundamental wedge for seamless bilinear sampling.
pub(crate) const WEDGE_MARGIN: u32 = 3;

/// The fold is the identity this far from its mirrors, softness included.
const ANCHOR_MARGIN: f32 = 0.05;
/// Most softness the folds get, in world units.
const SOFTNESS_MAX: f32 = 0.04;
/// Room left on screen for ripple and shockwave displacement.
const DISPLACEMENT_SLACK: f32 = 1.1;

const DEPTH_FADE: f32 = 0.12;
const FEATURE: f32 = 0.08;
const ESCAPE: f32 = 6.0;

#[derive(Debug, Clone, Copy, Default)]
struct Ring {
    radius: f32,
    strength: f32,
}

/// Geometry of the fundamental wedge texture for a given output size and mirror count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WedgeKey {
    pub width: u32,
    pub height: u32,
    pub mirrors: u32,
}

/// Concrete pixel dimensions of the fundamental wedge texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WedgeSize {
    pub width: u32,
    pub height: u32,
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

    /// Cache key for the fundamental wedge texture.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(crate) fn wedge_key(&self, width: u32, height: u32) -> WedgeKey {
        WedgeKey { width, height, mirrors: self.mirrors.round().clamp(3.0, 12.0) as u32 }
    }

    /// Required dimensions of the fundamental wedge texture.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(crate) fn wedge_size(key: WedgeKey) -> WedgeSize {
        let h = key.height.max(1) as f32;
        let pixel = 2.0 / h;
        let aspect = key.width.max(1) as f32 / h;
        let r_max = (aspect * aspect + 1.0).sqrt();
        let half_wedge = PI / key.mirrors as f32;
        let pad = 2 * WEDGE_MARGIN;
        let width = ((r_max / pixel).ceil() as u32 + pad).max(1);
        let height = ((r_max * half_wedge.sin() / pixel).ceil() as u32 + pad).max(1);
        WedgeSize { width, height }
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

    /// Uniforms for both passes of this frame.
    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn uniforms(
        &self,
        width: u32,
        height: u32,
        wedge_size: WedgeSize,
    ) -> (WedgeUniform, ResolveUniform) {
        let anchor = self.anchor();
        let scale = self.scale();
        let inv_scale = 1.0 / scale;
        let aspect = width.max(1) as f32 / height.max(1) as f32;
        let pixel = 2.0 / height.max(1) as f32;
        let zoom = self.zoom.fract();
        let curl = self.curl.value;
        let soft = self.softness.value.clamp(0.001, SOFTNESS_MAX);
        let halo = self.halo.value.max(0.0);

        // The zoom only stays seamless while the most zoomed-out view keeps
        // inside the region where the fold leaves points alone.
        let reach = (self.aspect * self.aspect + 1.0).sqrt() * DISPLACEMENT_SLACK;
        let world_per_screen = 0.9 * ANCHOR_MARGIN * scale / reach;
        debug_assert!(anchor[1] - SOFTNESS_MAX >= ANCHOR_MARGIN);
        debug_assert!((anchor[0] - anchor[1]) / SQRT_2 - SOFTNESS_MAX >= ANCHOR_MARGIN);

        let depth_scale = world_per_screen * scale.powf(-zoom);
        let (curl_sin, curl_cos) = curl.sin_cos();
        let (init_sin, init_cos) = (-curl * zoom).sin_cos();

        let width_px = pixel * (1.0 + 0.5 * halo);
        let glow_width = pixel * (4.0 + 10.0 * halo);

        let mut rings = [[0.0; 4]; RINGS];
        let mut active_rings = 0_u32;
        for ring in &self.rings {
            if ring.strength > 1e-4 {
                rings[active_rings as usize] =
                    [ring.radius, ring.strength, 1.0 / (0.04 + 0.06 * ring.radius), 0.0];
                active_rings += 1;
            }
        }

        let mut weights = [[0.0; 4]; MAX_STEPS];
        let mut growth = depth_scale;
        let mut max_weighted = 0_u32;
        for (index, slot) in weights.iter_mut().enumerate() {
            let x = index as f32 - zoom;
            let feature = FEATURE / (growth * pixel);
            let w = smoothstep(-1.0, 0.0, x)
                * (-DEPTH_FADE * x.max(0.0)).exp()
                * smoothstep(1.5, 6.0, feature);
            let w_line = w * smoothstep(5.0, 18.0, feature);
            *slot = [w, w_line, x * 0.07, 1.0 / growth];
            if w > 0.0 {
                max_weighted = u32::try_from(index + 1).unwrap_or(32);
            }
            growth *= scale;
        }

        let mirrors = self.mirrors.round().clamp(3.0, 12.0);
        let wedge = TAU / mirrors;
        let half_wedge = PI / mirrors;
        let (hw_sin, hw_cos) = half_wedge.sin_cos();
        let r_max = (aspect * aspect + 1.0).sqrt();
        let pad = WEDGE_MARGIN as f32 * pixel;
        let apex_x = -pad / (half_wedge * 0.5).tan();
        let apex_y = -pad;
        let r_fan = (r_max + pad + apex_x.hypot(apex_y)) / (half_wedge / 8.0).cos();

        let ww = wedge_size.width as f32;
        let wh = wedge_size.height as f32;
        let uv_scale_x = 1.0 / (pixel * ww);
        let uv_scale_y = 1.0 / (pixel * wh);
        let uv_offset_x = WEDGE_MARGIN as f32 / ww;
        let uv_offset_y = WEDGE_MARGIN as f32 / wh;

        let palette_row = (self.palette + 0.5) / PALETTES.len().max(1) as f32;
        let (spin_sin, spin_cos) = self.spin.sin_cos();

        let wedge_uniform = WedgeUniform {
            frame: [1.0 / aspect, pixel, zoom, self.time],
            anchor: [anchor[0], anchor[1], scale, inv_scale],
            rot_scale: [
                scale * curl_cos,
                scale * curl_sin,
                depth_scale * init_cos,
                depth_scale * init_sin,
            ],
            fold_params: [soft, 1.0 / (2.0 * soft), 0.5 * soft, 0.5 / pixel],
            escape_params: [
                (ESCAPE * inv_scale) * (ESCAPE * inv_scale),
                1.0 / scale.ln(),
                1.0 / (width_px * 1.6),
                1.0 / glow_width,
            ],
            color: [
                self.palette_phase,
                palette_row,
                self.core.value.max(0.0),
                self.sparkle.value.max(0.0),
            ],
            shine: [halo, self.ripple_phase, self.ripple.value.max(0.0), self.flash],
            wedge_geo: [wedge, half_wedge, -hw_sin, hw_cos],
            wedge_uv: [uv_scale_x, uv_scale_y, uv_offset_x, uv_offset_y],
            fan: [apex_x, apex_y, r_fan, WEDGE_MARGIN as f32],
            counts: [max_weighted, active_rings, 0, 0],
            rings,
            weights,
        };

        let resolve_uniform = ResolveUniform {
            screen: [aspect, pixel, spin_cos, spin_sin],
            fold: [wedge, 1.0 / wedge, half_wedge, 0.0],
            uv: [uv_scale_x, uv_scale_y, uv_offset_x, uv_offset_y],
        };

        (wedge_uniform, resolve_uniform)
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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
