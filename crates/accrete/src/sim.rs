// SPDX-License-Identifier: GPL-2.0-or-later

//! Kernels of one body, moved by a curl field and eased in size by the sound.
//!
//! Low bands swell the limbs and let them reach. Highs thin them and pull
//! them back in. An onset pushes in proportion to itself. Touching limbs mix
//! hue. The Color slider drifts hue, and `0` holds each limb's own color.

use aether_analysis::FeatureFrame;

use crate::vec3::Vec3;

/// How far a kernel center plus its radius may sit from the origin.
///
/// The camera sits outside this, so the body stays an object in the frame.
pub const MAX_EXTENT: f32 = 1.12;

/// Rest distance of the eye from the origin.
const CAMERA_DISTANCE: f32 = 3.6;

const MAX_RADIUS: f32 = 0.36;
const BASE_LIMBS: f32 = 24.0;
const MAX_LIMBS: usize = 48;

/// One kernel the march turns into part of the surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limb {
    /// Center of the kernel.
    pub position: Vec3,
    /// Radius of the kernel.
    pub radius: f32,
    /// Surface color, after mixing and drift.
    pub color: [f32; 3],
}

/// Knobs shared with the panel.
///
/// `particles` is the limb budget. `0` clears the body. A lower budget
/// resorbs the extra limbs while motion is running, and drops them at once
/// when motion is `0`. `color` is hue drift, and `0` holds each limb's color.
/// `motion` scales the flow and the camera. `0` freezes positions, radii,
/// births, and hues. `symmetry` folds the surface in the march. `seed`
/// changes the flow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Limb budget. `1` is 24 kernels, capped at 48. `0` clears the body.
    pub particles: f32,
    /// Hue drift in turns per second at full travel. `0` holds each hue.
    pub color: f32,
    /// Flow and camera speed. `0` freezes the body.
    pub motion: f32,
    /// Folds the surface across x in the march.
    pub symmetry: bool,
    /// Curl permutation. Changing it does not move the kernels by itself.
    pub seed: u32,
}

impl Default for Look {
    fn default() -> Self {
        Self { particles: 1.0, color: 0.0, motion: 1.0, symmetry: false, seed: 1 }
    }
}

/// What one frame of the march needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// Kernels, in order. Empty when the budget is zero.
    pub limbs: Vec<Limb>,
    /// Eye position. The lens looks at the origin.
    pub eye: Vec3,
    /// Smooth-union radius. Mids widen it.
    pub merge: f32,
    /// Whether the march folds x.
    pub symmetry: bool,
    /// Camera phase. Motion `0` stops this advancing.
    pub turn: f32,
}

#[derive(Debug, Clone, Copy)]
struct Kernel {
    position: Vec3,
    velocity: Vec3,
    radius: f32,
    hue: f32,
}

/// The body.
#[derive(Debug, Clone)]
pub struct AccreteSim {
    kernels: Vec<Kernel>,
    /// How many kernels the current budget keeps. The tail above this shrinks away.
    budget: usize,
    time: f32,
    turn: f32,
    surge: f32,
    merge: f32,
    color: f32,
    seed: u32,
    symmetry: bool,
}

impl Default for AccreteSim {
    fn default() -> Self {
        Self::new()
    }
}

impl AccreteSim {
    /// A compact body at the silence size.
    ///
    /// Limbs start on the core and overlap it, so the first frame is one body.
    #[must_use]
    pub fn new() -> Self {
        let mut sim = Self {
            kernels: Vec::new(),
            budget: 0,
            time: 0.0,
            turn: 0.0,
            surge: 0.0,
            merge: 0.03,
            color: 0.0,
            seed: 1,
            symmetry: false,
        };
        let count = limb_count(1.0);
        sim.budget = count;
        for index in 0..count {
            sim.kernels.push(kernel_at_start(index, sim.seed));
        }
        sim
    }

    /// Advances the body by `dt` seconds.
    pub fn step(&mut self, frame: &FeatureFrame, look: Look, dt: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.color = if look.color.is_finite() { look.color.clamp(0.0, 1.0) } else { 0.0 };
        self.seed = look.seed;
        self.symmetry = look.symmetry;
        let motion = positive(look.motion);
        self.time += dt;
        self.turn += dt * motion;
        let count = limb_count(look.particles);
        if count == 0 {
            self.kernels.clear();
            self.budget = 0;
            return;
        }
        self.budget = count;
        while self.kernels.len() < count {
            let index = self.kernels.len();
            self.kernels.push(self.sprout(index));
        }
        if motion < 1.0e-6 {
            self.kernels.truncate(count);
            return;
        }
        self.integrate(frame, motion, dt);
        mix_hues(&mut self.kernels, dt);
    }

    /// The current picture.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let turn = self.turn;
        let symmetry = self.symmetry;
        let merge = self.merge;
        Snapshot {
            limbs: self
                .kernels
                .iter()
                .map(|kernel| Limb {
                    position: kernel.position,
                    radius: kernel.radius,
                    color: hsv(kernel.hue, 0.72, 1.0),
                })
                .collect(),
            eye: camera_eye(turn),
            merge,
            symmetry,
            turn,
        }
    }

    fn sprout(&self, index: usize) -> Kernel {
        let host =
            self.kernels.first().map_or_else(|| home_point(self.seed), |kernel| kernel.position);
        let core_radius = self.kernels.first().map_or(0.2, |kernel| kernel.radius);
        let dir = direction(index, self.seed);
        let radius = 0.045;
        Kernel {
            position: contain(host.add(dir.scale(core_radius + radius * 0.5))),
            velocity: Vec3::default(),
            radius,
            hue: initial_hue(index),
        }
    }

    fn integrate(&mut self, frame: &FeatureFrame, motion: f32, dt: f32) {
        let low = low_energy(frame);
        let high = high_energy(frame);
        let onset = onset_sum(frame);
        self.surge = (self.surge * (-dt / 0.35).exp()).max(onset);
        let mid = positive(frame.bands.mid);
        self.merge = (0.018 + mid * 0.05).clamp(0.016, 0.09);
        let speed = (0.28 + low * 0.7 + self.surge * 1.1) * motion;
        let reach = (0.48 + low * 0.22).min(0.72);
        let permutation = self.seed;
        let home = home_point(permutation);
        let drift = dt * self.color * (0.04 + positive(frame.centroid) * 0.08);
        let anchor = Anchor {
            home,
            core: self.kernels.first().map_or(home, |kernel| kernel.position),
            core_radius: self.kernels.first().map_or(0.2, |kernel| kernel.radius),
            reach,
        };
        let pushes: Vec<Vec3> = (0..self.kernels.len())
            .map(|index| separate(&self.kernels, index, permutation))
            .collect();
        for (index, kernel) in self.kernels.iter_mut().enumerate() {
            let retiring = index >= self.budget;
            let goal = if retiring { 0.02 } else { radius_goal(index, low, high, self.surge) };
            let ease = 1.0 - (-dt / if retiring { 0.32 } else { 0.55 }).exp();
            let floor = if retiring { 0.02 } else { 0.04 };
            kernel.radius =
                (kernel.radius + (goal - kernel.radius) * ease).clamp(floor, MAX_RADIUS);
            let mut velocity = kernel.velocity.scale((-dt / 0.45).exp());
            let accel = flow(kernel.position, permutation, high)
                .scale(speed)
                .add(homeward(kernel, index, self.surge, motion, retiring, anchor));
            let push = pushes.get(index).copied().unwrap_or_default();
            velocity = velocity.add(accel.add(push).scale(dt));
            kernel.velocity = velocity;
            kernel.position = contain(kernel.position.add(velocity.scale(dt)));
            if drift > 0.0 && !retiring {
                kernel.hue = (kernel.hue + drift).rem_euclid(1.0);
            }
        }
        while self.kernels.len() > self.budget {
            let tiny = self.kernels.last().is_some_and(|kernel| kernel.radius <= 0.03);
            if !tiny {
                break;
            }
            self.kernels.pop();
        }
    }
}

/// Where a limb is sprung from.
#[derive(Clone, Copy)]
struct Anchor {
    home: Vec3,
    core: Vec3,
    core_radius: f32,
    reach: f32,
}

/// Eye position for a slow drift around the origin.
///
/// `turn` is time scaled by motion, so a frozen body keeps the same eye.
/// The camera looks at the origin with up as positive Y.
#[must_use]
pub fn camera_eye(turn: f32) -> Vec3 {
    let yaw = 0.07 * turn;
    let elevation = 0.22 + (turn * 0.11).sin() * 0.035;
    let horizontal = CAMERA_DISTANCE * elevation.cos();
    Vec3::new(yaw.sin() * horizontal, CAMERA_DISTANCE * elevation.sin(), yaw.cos() * horizontal)
}

fn homeward(
    kernel: &Kernel,
    index: usize,
    surge: f32,
    motion: f32,
    retiring: bool,
    anchor: Anchor,
) -> Vec3 {
    if index == 0 {
        let offset = kernel.position.sub(anchor.home);
        return offset.scale(-1.1);
    }
    let offset = kernel.position.sub(anchor.core);
    let away = offset.length();
    let outward = if away < 1.0e-4 { direction(index, 1) } else { offset.scale(1.0 / away) };
    let want = anchor.core_radius + kernel.radius * 0.55;
    let mut accel = outward.scale(-(away - want) * 1.6);
    if away > anchor.reach {
        accel = accel.add(outward.scale(-(away - anchor.reach) * 3.0));
    }
    if retiring {
        accel = accel.add(outward.scale(-1.4));
    }
    let kick = if surge > 0.0 { surge * 0.45 * motion } else { 0.0 };
    accel.add(outward.scale(kick))
}

/// Pushes overlapping limbs apart so they do not sink into one or two piles.
fn separate(kernels: &[Kernel], index: usize, seed: u32) -> Vec3 {
    if index == 0 || index >= kernels.len() {
        return Vec3::default();
    }
    let here = &kernels[index];
    let mut push = Vec3::default();
    for (other_index, other) in kernels.iter().enumerate() {
        if other_index == index {
            continue;
        }
        let delta = here.position.sub(other.position);
        let dist = delta.length();
        let limit = (here.radius + other.radius) * if other_index == 0 { 0.5 } else { 0.82 };
        if dist < 1.0e-4 {
            push = push.add(direction(index, seed).scale(0.3));
            continue;
        }
        if dist < limit {
            let overlap = (limit - dist).min(0.2);
            push = push.add(delta.scale(overlap / dist * 7.0));
        }
    }
    let length = push.length();
    if length > 1.4 { push.scale(1.4 / length) } else { push }
}

/// Where the body prefers to sit. The seed moves this point. It does not teleport the kernels.
fn home_point(seed: u32) -> Vec3 {
    let angle = f32_u32(seed % 64) * 0.2;
    Vec3::new(angle.cos() * 0.22, 0.0, angle.sin() * 0.22)
}

fn kernel_at_start(index: usize, seed: u32) -> Kernel {
    Kernel {
        position: initial_position(index, seed),
        velocity: Vec3::default(),
        radius: radius_goal(index, 0.0, 0.0, 0.0),
        hue: initial_hue(index),
    }
}

fn initial_position(index: usize, seed: u32) -> Vec3 {
    let home = home_point(seed);
    if index == 0 {
        return home;
    }
    let dir = direction(index, seed);
    let core_radius = radius_goal(0, 0.0, 0.0, 0.0);
    let limb_radius = radius_goal(index, 0.0, 0.0, 0.0);
    let spread = unit_from(u32_from(index), seed.wrapping_add(9));
    let distance = core_radius + limb_radius * (0.35 + spread * 0.5);
    contain(home.add(dir.scale(distance)))
}

fn direction(index: usize, seed: u32) -> Vec3 {
    let along = unit_from(u32_from(index), seed) * std::f32::consts::TAU;
    let height = unit_from(u32_from(index), seed.wrapping_add(3)) * 2.0 - 1.0;
    let ring = (1.0 - height * height).max(0.0).sqrt();
    Vec3::new(along.cos() * ring, height, along.sin() * ring)
}

fn initial_hue(index: usize) -> f32 {
    (f32_usize(index) * 0.17).rem_euclid(1.0)
}

fn radius_goal(index: usize, low: f32, high: f32, surge: f32) -> f32 {
    let base = if index == 0 { 0.26 } else { 0.075 + unit_from(u32_from(index), 11) * 0.045 };
    let grown = base * (0.72 + low * 1.05 + surge * 0.4);
    let eased = grown / (1.0 + high * 1.5);
    let cap = if index == 0 { MAX_RADIUS } else { 0.16 };
    eased.clamp(0.04, cap)
}

fn contain(position: Vec3) -> Vec3 {
    let limit = MAX_EXTENT - MAX_RADIUS;
    let length = position.length();
    if length > limit { position.scale(limit / length) } else { position }
}

fn flow(position: Vec3, seed: u32, high: f32) -> Vec3 {
    let shifted = position.add(seed_shift(seed));
    let broad = curl(shifted.scale(0.85), seed);
    let fine = curl(shifted.scale(1.9), seed.wrapping_add(17));
    broad.scale(0.9).add(fine.scale(0.22 * (0.25 + high)))
}

fn seed_shift(seed: u32) -> Vec3 {
    let turn = f32_u32(seed % 128) * 0.2;
    Vec3::new(turn.sin() * 3.0, f32_u32((seed / 3) % 64) * 0.15, turn.cos() * 3.0)
}

fn curl(position: Vec3, seed: u32) -> Vec3 {
    let span = 0.18;
    let dx = potential_delta(position, Vec3::new(span, 0.0, 0.0), seed);
    let dy = potential_delta(position, Vec3::new(0.0, span, 0.0), seed);
    let dz = potential_delta(position, Vec3::new(0.0, 0.0, span), seed);
    Vec3::new(dy.z - dz.y, dz.x - dx.z, dx.y - dy.x).scale(1.0 / (2.0 * span))
}

fn potential_delta(position: Vec3, offset: Vec3, seed: u32) -> Vec3 {
    potential(position.add(offset), seed).sub(potential(position.sub(offset), seed))
}

fn potential(position: Vec3, seed: u32) -> Vec3 {
    Vec3::new(noise(position, 0, seed), noise(position, 1, seed), noise(position, 2, seed))
}

fn noise(position: Vec3, lane: u32, seed: u32) -> f32 {
    let x0 = floor_i32(position.x);
    let y0 = floor_i32(position.y);
    let z0 = floor_i32(position.z);
    let tx = fade(position.x - f32_i32(x0));
    let ty = fade(position.y - f32_i32(y0));
    let tz = fade(position.z - f32_i32(z0));
    let x1 = x0.saturating_add(1);
    let y1 = y0.saturating_add(1);
    let z1 = z0.saturating_add(1);
    let c00 = lerp(sample(x0, y0, z0, lane, seed), sample(x1, y0, z0, lane, seed), tx);
    let c10 = lerp(sample(x0, y1, z0, lane, seed), sample(x1, y1, z0, lane, seed), tx);
    let c01 = lerp(sample(x0, y0, z1, lane, seed), sample(x1, y0, z1, lane, seed), tx);
    let c11 = lerp(sample(x0, y1, z1, lane, seed), sample(x1, y1, z1, lane, seed), tx);
    lerp(lerp(c00, c10, ty), lerp(c01, c11, ty), tz)
}

#[allow(clippy::cast_precision_loss)]
fn sample(x: i32, y: i32, z: i32, lane: u32, seed: u32) -> f32 {
    let mut mixed = wrapping_u32(x).wrapping_mul(0x9E37_79B1)
        ^ wrapping_u32(y).wrapping_mul(0x85EB_CA6B)
        ^ wrapping_u32(z).wrapping_mul(0xC2B2_AE35)
        ^ lane.wrapping_mul(0x1656_67B1)
        ^ seed.wrapping_mul(0x27D4_EB2D);
    mixed ^= mixed >> 16;
    mixed = mixed.wrapping_mul(0x7FEB_352D);
    mixed ^= mixed >> 15;
    (mixed >> 8) as f32 / 16_777_216.0
}

fn fade(value: f32) -> f32 {
    value * value * (3.0 - 2.0 * value)
}

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

fn mix_hues(kernels: &mut [Kernel], dt: f32) {
    let count = kernels.len();
    let mut hues: Vec<f32> = kernels.iter().map(|kernel| kernel.hue).collect();
    for left in 0..count {
        for right in (left + 1)..count {
            let reach = (kernels[left].radius + kernels[right].radius) * 0.65;
            let dist = kernels[left].position.sub(kernels[right].position).length();
            if reach < 1.0e-3 || dist >= reach {
                continue;
            }
            let t = ((1.0 - dist / reach) * dt * 6.0).min(0.35);
            let blended = mix_hue(hues[left], hues[right], 0.5);
            hues[left] = mix_hue(hues[left], blended, t);
            hues[right] = mix_hue(hues[right], blended, t);
        }
    }
    for (kernel, hue) in kernels.iter_mut().zip(hues) {
        kernel.hue = hue;
    }
}

/// Blends two hues. Exact opposites travel through green, so yellow and blue
/// meet as green instead of cancelling.
fn mix_hue(from: f32, to: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let mut delta = (to - from).rem_euclid(1.0);
    if delta > 0.5 {
        delta -= 1.0;
    }
    if (delta.abs() - 0.5).abs() < 1.0e-4 {
        let forward = circular_distance((from + 0.25).rem_euclid(1.0), 1.0 / 3.0);
        let back = circular_distance((from - 0.25).rem_euclid(1.0), 1.0 / 3.0);
        delta = if forward <= back { 0.5 } else { -0.5 };
    }
    (from + delta * t).rem_euclid(1.0)
}

fn circular_distance(from: f32, to: f32) -> f32 {
    let delta = (from - to).abs().rem_euclid(1.0);
    delta.min(1.0 - delta)
}

fn hsv(hue: f32, sat: f32, value: f32) -> [f32; 3] {
    let sector = hue.rem_euclid(1.0) * 6.0;
    let whole = sector.floor();
    let frac = sector - whole;
    let down = value * (1.0 - sat);
    let fade_channel = value * (1.0 - sat * frac);
    let rise = value * (1.0 - sat * (1.0 - frac));
    if whole < 1.0 {
        [value, rise, down]
    } else if whole < 2.0 {
        [fade_channel, value, down]
    } else if whole < 3.0 {
        [down, value, rise]
    } else if whole < 4.0 {
        [down, fade_channel, value]
    } else if whole < 5.0 {
        [rise, down, value]
    } else {
        [value, down, fade_channel]
    }
}

fn limb_count(particles: f32) -> usize {
    let scaled = if particles.is_finite() { particles.clamp(0.0, 2.0) } else { 0.0 };
    let rounded = (scaled * BASE_LIMBS).round();
    if rounded < 0.5 { 0 } else { usize_from_f32(rounded).min(MAX_LIMBS) }
}

fn low_energy(frame: &FeatureFrame) -> f32 {
    positive(frame.bands.bass)
        + positive(frame.bands.sub) * 0.55
        + positive(frame.bands.low_mid) * 0.35
        + positive(frame.loudness) * 1.2
}

fn high_energy(frame: &FeatureFrame) -> f32 {
    positive(frame.bands.air) + positive(frame.bands.high_mid) * 0.45
}

fn onset_sum(frame: &FeatureFrame) -> f32 {
    let onset = &frame.onset;
    positive(onset.sub)
        + positive(onset.bass)
        + positive(onset.low_mid)
        + positive(onset.mid)
        + positive(onset.high_mid)
        + positive(onset.air)
}

fn positive(value: f32) -> f32 {
    if value.is_finite() { value.max(0.0) } else { 0.0 }
}

fn f32_usize(value: usize) -> f32 {
    u32::try_from(value).map_or(0.0, f32_u32)
}

fn u32_from(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

#[allow(clippy::cast_precision_loss)]
fn f32_u32(value: u32) -> f32 {
    value as f32
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn usize_from_f32(value: f32) -> usize {
    value as u32 as usize
}

#[allow(clippy::cast_precision_loss)]
fn f32_i32(value: i32) -> f32 {
    value as f32
}

#[allow(clippy::cast_possible_truncation)]
fn floor_i32(value: f32) -> i32 {
    value.floor() as i32
}

#[allow(clippy::cast_sign_loss)]
fn wrapping_u32(value: i32) -> u32 {
    value as u32
}

#[allow(clippy::cast_precision_loss)]
fn unit_from(bits: u32, lane: u32) -> f32 {
    let mut mixed = bits.wrapping_mul(0x9E37_79B1) ^ lane.wrapping_mul(0x85EB_CA6B);
    mixed ^= mixed >> 16;
    mixed = mixed.wrapping_mul(0x7FEB_352D);
    mixed ^= mixed >> 15;
    (mixed >> 8) as f32 / 16_777_216.0
}

#[cfg(test)]
mod tests {
    use super::{AccreteSim, Look, MAX_EXTENT, Vec3, hsv, mix_hue};
    use aether_analysis::{Bands, FeatureFrame};

    fn bass() -> FeatureFrame {
        FeatureFrame {
            bands: Bands { bass: 1.0, sub: 0.7, ..Bands::default() },
            loudness: 0.25,
            ..FeatureFrame::default()
        }
    }

    fn run(frame: &FeatureFrame, look: Look, steps: usize) -> AccreteSim {
        let mut sim = AccreteSim::new();
        for _ in 0..steps {
            sim.step(frame, look, 1.0 / 60.0);
        }
        sim
    }

    fn mass(sim: &AccreteSim) -> f32 {
        sim.kernels.iter().map(|kernel| kernel.radius).sum()
    }

    fn travel(before: &[Vec3], sim: &AccreteSim) -> f32 {
        let mut sum = 0.0;
        let mut count = 0.0;
        for (start, kernel) in before.iter().zip(&sim.kernels) {
            sum += start.sub(kernel.position).length();
            count += 1.0;
        }
        if count == 0.0 { 0.0 } else { sum / count }
    }

    #[test]
    fn motion_zero_holds_the_body() {
        let look = Look::default();
        let mut sim = AccreteSim::new();
        sim.step(&bass(), look, 1.0 / 60.0);
        let positions: Vec<Vec3> = sim.kernels.iter().map(|kernel| kernel.position).collect();
        let radii: Vec<f32> = sim.kernels.iter().map(|kernel| kernel.radius).collect();
        let hues: Vec<f32> = sim.kernels.iter().map(|kernel| kernel.hue).collect();
        let frozen = Look { motion: 0.0, ..look };
        for _ in 0..30 {
            sim.step(&bass(), frozen, 1.0 / 60.0);
        }
        for (before, kernel) in positions.iter().zip(&sim.kernels) {
            let delta = before.sub(kernel.position).length();
            assert!(delta < 1.0e-5, "{delta}");
        }
        for (before, kernel) in radii.iter().zip(&sim.kernels) {
            assert!((before - kernel.radius).abs() < 1.0e-5, "{}", kernel.radius);
        }
        for (before, kernel) in hues.iter().zip(&sim.kernels) {
            assert!((before - kernel.hue).abs() < 1.0e-5, "{}", kernel.hue);
        }
    }

    #[test]
    fn a_louder_low_end_grows_more_body() {
        let look = Look::default();
        let quiet = mass(&run(&FeatureFrame::default(), look, 180));
        let loud = mass(&run(&bass(), look, 180));
        assert!(loud > quiet + 1.0, "loud {loud} quiet {quiet}");
    }

    #[test]
    fn silence_still_moves() {
        let sim = run(&FeatureFrame::default(), Look::default(), 120);
        let start = AccreteSim::new();
        let before: Vec<Vec3> = start.kernels.iter().map(|kernel| kernel.position).collect();
        let moved = travel(&before, &sim);
        assert!(moved > 0.02, "moved {moved}");
    }

    #[test]
    fn a_small_onset_moves_less_than_a_large_one() {
        let look = Look::default();
        let mut small = AccreteSim::new();
        let mut large = AccreteSim::new();
        for _ in 0..12 {
            small.step(&FeatureFrame::default(), look, 1.0 / 60.0);
            large.step(&FeatureFrame::default(), look, 1.0 / 60.0);
        }
        let before: Vec<Vec3> = small.kernels.iter().map(|kernel| kernel.position).collect();
        let tick = FeatureFrame {
            onset: Bands { bass: 0.05, ..Bands::default() },
            ..FeatureFrame::default()
        };
        let hit = FeatureFrame {
            onset: Bands { bass: 0.9, ..Bands::default() },
            ..FeatureFrame::default()
        };
        for _ in 0..36 {
            small.step(&tick, look, 1.0 / 60.0);
            large.step(&hit, look, 1.0 / 60.0);
        }
        let soft = travel(&before, &small);
        let hard = travel(&before, &large);
        assert!(hard > soft + 0.01, "hard {hard} soft {soft}");
    }

    #[test]
    fn particles_zero_clears_the_body() {
        let shot = run(&bass(), Look { particles: 0.0, ..Look::default() }, 3);
        assert!(shot.snapshot().limbs.is_empty());
    }

    #[test]
    fn the_body_stays_inside_the_cap() {
        let sim = run(&bass(), Look::default(), 200);
        assert!(!sim.kernels.is_empty());
        for kernel in &sim.kernels {
            let extent = kernel.position.length() + kernel.radius;
            assert!(extent <= MAX_EXTENT + 1.0e-3, "{extent}");
        }
    }

    #[test]
    fn yellow_and_blue_make_green() {
        let hue = mix_hue(1.0 / 6.0, 2.0 / 3.0, 0.5);
        let rgb = hsv(hue, 0.85, 1.0);
        assert!(rgb[1] > rgb[0] + 0.25, "{rgb:?} hue {hue}");
        assert!(rgb[1] > rgb[2], "{rgb:?}");
    }

    #[test]
    fn overlapping_limbs_mix_yellow_and_blue() {
        let mut sim = AccreteSim::new();
        sim.kernels = vec![
            super::Kernel {
                position: Vec3::new(0.1, 0.0, 0.0),
                velocity: Vec3::default(),
                radius: 0.2,
                hue: 1.0 / 6.0,
            },
            super::Kernel {
                position: Vec3::new(0.1, 0.02, 0.0),
                velocity: Vec3::default(),
                radius: 0.2,
                hue: 2.0 / 3.0,
            },
        ];
        let look = Look { particles: 2.0 / 24.0, ..Look::default() };
        for _ in 0..50 {
            sim.step(&FeatureFrame::default(), look, 1.0 / 60.0);
        }
        let rgb = hsv(sim.kernels[0].hue, 0.85, 1.0);
        assert!(rgb[1] > rgb[0] + 0.15, "{rgb:?} hue {}", sim.kernels[0].hue);
        assert!((sim.kernels[0].hue - sim.kernels[1].hue).abs() < 0.1);
    }

    #[test]
    fn color_zero_holds_a_lone_hue_and_a_higher_value_drifts() {
        let mut held = AccreteSim::new();
        held.kernels.truncate(1);
        let hue = held.kernels[0].hue;
        let still = Look { particles: 1.0 / 24.0, color: 0.0, ..Look::default() };
        for _ in 0..60 {
            held.step(&FeatureFrame::default(), still, 1.0 / 60.0);
        }
        assert!((held.kernels[0].hue - hue).abs() < 1.0e-5, "{}", held.kernels[0].hue);
        let mut moving = AccreteSim::new();
        moving.kernels.truncate(1);
        let start = moving.kernels[0].hue;
        let drift = Look { particles: 1.0 / 24.0, color: 1.0, ..Look::default() };
        for _ in 0..60 {
            moving.step(&bass(), drift, 1.0 / 60.0);
        }
        assert!((moving.kernels[0].hue - start).abs() > 0.02, "{}", moving.kernels[0].hue);
    }

    #[test]
    fn symmetry_reaches_the_snapshot() {
        let look = Look { symmetry: true, ..Look::default() };
        let sim = run(&FeatureFrame::default(), look, 2);
        assert!(sim.snapshot().symmetry);
        let plain = run(&FeatureFrame::default(), Look::default(), 2);
        assert!(!plain.snapshot().symmetry);
    }

    #[test]
    fn two_seeds_diverge_without_a_jump_when_the_seed_changes() {
        let first = run(&FeatureFrame::default(), Look { seed: 1, ..Look::default() }, 90);
        let second = run(&FeatureFrame::default(), Look { seed: 7, ..Look::default() }, 90);
        let moved = travel(
            &first.kernels.iter().map(|kernel| kernel.position).collect::<Vec<_>>(),
            &second,
        );
        assert!(moved > 0.02, "moved {moved}");
        let mut sim = run(&FeatureFrame::default(), Look::default(), 20);
        let before = sim.kernels[0].position;
        let count = sim.kernels.len();
        sim.step(&FeatureFrame::default(), Look { seed: 9, ..Look::default() }, 1.0 / 60.0);
        assert_eq!(sim.kernels.len(), count);
        assert!(before.sub(sim.kernels[0].position).length() < 0.05);
    }

    #[test]
    fn settled_limbs_do_not_pile_into_two_spheres() {
        let sim = run(&FeatureFrame::default(), Look { particles: 1.5, ..Look::default() }, 240);
        let kernels = &sim.kernels;
        assert!(kernels.len() >= 24, "{}", kernels.len());
        let mut worst = 0_usize;
        for kernel in kernels {
            let near = kernels
                .iter()
                .filter(|other| kernel.position.sub(other.position).length() < 0.14)
                .count();
            worst = worst.max(near);
        }
        assert!(worst * 3 <= kernels.len(), "worst pile {worst} of {}", kernels.len());
        let core = kernels[0].radius;
        let proud = kernels
            .iter()
            .skip(1)
            .filter(|kernel| kernel.position.sub(kernels[0].position).length() > core * 0.75)
            .count();
        assert!(proud >= 8, "proud {proud} core {core}");
    }

    #[test]
    fn a_raised_budget_keeps_the_new_limb_smaller_than_the_core() {
        let look = Look { particles: 6.0 / 24.0, ..Look::default() };
        let mut sim = run(&bass(), look, 90);
        let before = sim.kernels.len();
        let raised = Look { particles: 7.0 / 24.0, ..Look::default() };
        sim.step(&bass(), raised, 1.0 / 60.0);
        assert_eq!(sim.kernels.len(), before + 1);
        let born = sim.kernels[before].radius;
        assert!(born < 0.06, "{born}");
        for _ in 0..120 {
            sim.step(&bass(), raised, 1.0 / 60.0);
        }
        let core = sim.kernels[0].radius;
        let limb = &sim.kernels[before];
        assert!(limb.radius < core * 0.8, "limb {} core {core}", limb.radius);
        let dist = limb.position.sub(sim.kernels[0].position).length();
        assert!(dist > core * 0.45, "dist {dist} core {core}");
    }

    #[test]
    fn lowering_the_budget_shrinks_a_limb_before_it_drops() {
        let full = Look { particles: 8.0 / 24.0, ..Look::default() };
        let mut sim = run(&FeatureFrame::default(), full, 100);
        assert_eq!(sim.kernels.len(), 8);
        let smaller = Look { particles: 4.0 / 24.0, ..Look::default() };
        for _ in 0..6 {
            sim.step(&FeatureFrame::default(), smaller, 1.0 / 60.0);
        }
        assert!(sim.kernels.len() > 4, "still resorbing {}", sim.kernels.len());
        for _ in 0..90 {
            sim.step(&FeatureFrame::default(), smaller, 1.0 / 60.0);
        }
        assert_eq!(sim.kernels.len(), 4);
    }

    #[test]
    fn motion_zero_drops_extra_limbs_without_moving_the_rest() {
        let mut sim = run(&FeatureFrame::default(), Look::default(), 5);
        let kept = sim.kernels[0].position;
        let frozen = Look { motion: 0.0, particles: 1.0 / 24.0, ..Look::default() };
        sim.step(&FeatureFrame::default(), frozen, 1.0 / 60.0);
        assert_eq!(sim.kernels.len(), 1);
        assert!(kept.sub(sim.kernels[0].position).length() < 1.0e-5);
    }
}
