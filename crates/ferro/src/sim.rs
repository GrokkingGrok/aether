// SPDX-License-Identifier: GPL-2.0-or-later

//! Steps the ferrofluid: cohesion, the armed magnet, and the polarity flip.
//!
//! Droplet count follows the Particles slider. `0` clears the fluid. Color
//! turns the palette. Each glob keeps its own hue, touching globs mix, and a
//! wave sweeps the palette and then lets new colors return. Motion scales the
//! pull. `0` leaves every droplet and its color where they are, and does not
//! flip the magnet.
//!
//! Sideways neighbors repel, so a glob cannot travel as one stiff arc. Neighbors
//! lined up with the pull attract, which stretches a string between the edge
//! film and the droplets that have lifted off it.

use aether_analysis::FeatureFrame;

use crate::vec2::Vec2;

/// Droplets at the nominal slider position.
const BASE_DROPS: f32 = 480.0;
/// Hard cap. The mesh is sized for this many droplets.
const MAX_DROPS: usize = 1024;
/// How close to the center a droplet counts as gathered there.
const CENTER_REACH: f32 = 0.62;
/// How close to an edge a droplet counts as gathered there.
const EDGE_REACH: f32 = 0.16;
/// Depth of the edge film. Inside this band the wall can outpull a quiet magnet.
const WALL: f32 = 0.08;
/// Share of the fluid that flips the armed magnet.
const FLIP_AT: f32 = 0.95;
/// Radial neighbors inside this distance form a string.
const STRING_REACH: f32 = 0.16;
/// Preferred spacing along a string.
const CHAIN_REST: f32 = 0.032;
/// Sideways neighbors inside this distance are pushed apart.
const SIDE_REACH: f32 = 0.04;
/// Touching droplets blend their hues inside this distance.
const COMBINE: f32 = 0.055;
const ASPECT_DEFAULT: f32 = 16.0 / 9.0;

/// Picture knobs for the ferrofluid. Glow, mirror, and seed are not its concern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// How much fluid. `0` clears it. `1` is the nominal count. `2` doubles it.
    pub particles: f32,
    /// Palette turn in hue turns. `0` leaves each glob's own color.
    pub color: f32,
    /// Scales the magnetic pull. `0` freezes the fluid and its colors.
    pub motion: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self { particles: 1.0, color: 0.0, motion: 1.0 }
    }
}

/// Which magnet is gathering the fluid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pole {
    /// The hidden magnet at the center is pulling.
    Center,
    /// The four edges are pulling.
    Edges,
}

/// One droplet the renderer turns into part of the surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bead {
    /// Position in screen units. Y edges are ±1. X edges are ±aspect.
    pub position: Vec2,
    /// Metaball radius across the string. The mesh stretches it along `axis`.
    pub radius: f32,
    /// Surface color for this droplet.
    pub color: [f32; 3],
    /// Unit direction of the pull. The droplet is drawn long on this axis.
    pub axis: Vec2,
}

/// Everything the renderer needs for one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The fluid. Empty when the Particles slider is `0`.
    pub beads: Vec<Bead>,
    /// Width of the frame in the same units as the Y edges (±1).
    pub aspect: f32,
    /// The magnet that is armed this frame.
    pub pole: Pole,
}

/// The running ferrofluid.
#[derive(Debug, Clone)]
pub struct FerroSim {
    motes: Vec<Mote>,
    pole: Pole,
    aspect: f32,
    pull: f32,
    surge: f32,
    wash: f32,
    time: f32,
    color: f32,
    radius: f32,
}

#[derive(Debug, Clone, Copy)]
struct Mote {
    position: Vec2,
    velocity: Vec2,
    hue: f32,
}

impl Default for FerroSim {
    fn default() -> Self {
        Self::new()
    }
}

impl FerroSim {
    /// Fluid beaded along the edges, with the center magnet armed.
    #[must_use]
    pub fn new() -> Self {
        let count = drop_count(1.0);
        Self {
            motes: (0..count).map(|index| mote_on_edge(index, count, ASPECT_DEFAULT)).collect(),
            pole: Pole::Center,
            aspect: ASPECT_DEFAULT,
            pull: 0.42,
            surge: 0.0,
            wash: 0.0,
            time: 0.0,
            color: 0.0,
            radius: 0.028,
        }
    }

    /// Returns the fluid to the edges and arms the center magnet.
    ///
    /// Selecting the effect calls this so the gather starts from the frame.
    pub fn restart(&mut self, aspect: f32) {
        let aspect = safe_aspect(aspect);
        let count = self.motes.len();
        self.aspect = aspect;
        self.pole = Pole::Center;
        self.pull = 0.42;
        self.surge = 0.0;
        self.wash = 0.0;
        self.motes = (0..count).map(|index| mote_on_edge(index, count.max(1), aspect)).collect();
    }

    /// Advances the fluid by `dt` seconds. `dt` is capped by the caller.
    pub fn step(&mut self, frame: &FeatureFrame, look: Look, dt: f32, aspect: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let aspect = safe_aspect(aspect);
        self.aspect = aspect;
        self.color = if look.color.is_finite() { look.color.clamp(0.0, 1.0) } else { 0.0 };
        self.time += dt;
        self.resize(drop_count(look.particles), aspect);
        let motion = positive(look.motion);
        if motion < 1.0e-6 || self.motes.is_empty() {
            return;
        }
        self.follow_pull(frame, dt);
        self.paint(frame, dt);
        let low = low_energy(frame);
        self.radius = (0.027 + low * 0.008).clamp(0.024, 0.036);
        let accel = self.accelerations(frame, motion);
        for (mote, accel) in self.motes.iter_mut().zip(accel) {
            mote.velocity = mote.velocity.add(accel.scale(dt));
            mote.velocity = mote.velocity.scale((-dt / 0.28).exp());
            mote.position = contain(mote.position.add(mote.velocity.scale(dt)), aspect);
        }
        self.consider_pole();
    }

    /// The current picture.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let radius = self.radius;
        let time = self.time;
        let wash = self.wash;
        let turn = self.color;
        let pole = self.pole;
        let aspect = self.aspect;
        Snapshot {
            beads: self
                .motes
                .iter()
                .map(|mote| {
                    let axis = pull_axis(mote.position, pole, aspect);
                    Bead {
                        position: mote.position,
                        radius,
                        color: hsv(shown_hue(mote, time, wash, turn), 0.82, 1.0),
                        axis,
                    }
                })
                .collect(),
            aspect,
            pole,
        }
    }

    fn resize(&mut self, count: usize, aspect: f32) {
        if self.motes.len() == count {
            return;
        }
        if count < self.motes.len() {
            self.motes.truncate(count);
            return;
        }
        let have = self.motes.len();
        for index in have..count {
            self.motes.push(self.spawn(index, aspect));
        }
    }

    fn spawn(&self, index: usize, aspect: f32) -> Mote {
        match self.pole {
            Pole::Edges => mote_on_edge(index, (index + 1).max(8), aspect),
            Pole::Center => {
                let angle = unit_from(u32_from(index), 3) * std::f32::consts::TAU;
                let reach = 0.08 + unit_from(u32_from(index), 4) * 0.12;
                Mote {
                    position: Vec2::new(angle.cos() * reach, angle.sin() * reach),
                    velocity: Vec2::default(),
                    hue: unit_from(u32_from(index), 9),
                }
            }
        }
    }

    fn follow_pull(&mut self, frame: &FeatureFrame, dt: f32) {
        let onset = onset_sum(frame);
        self.surge = (self.surge * (-dt / 0.4).exp()).max(onset * 0.85);
        let target = (drive(frame) + self.surge).clamp(0.42, 2.6);
        self.pull += (target - self.pull) * (1.0 - (-dt / 0.45).exp());
    }

    fn paint(&mut self, frame: &FeatureFrame, dt: f32) {
        let touching = diffuse_hues(&mut self.motes, dt);
        let onset = onset_sum(frame);
        let target = (onset * 1.2 + quiet_wave(self.time) * 0.85).clamp(0.0, 1.0);
        self.wash += (target - self.wash) * (1.0 - (-dt / 0.55).exp());
        if self.wash > 0.45 {
            return;
        }
        // Joined globs keep the mixed color. Free ones ease toward a new hue.
        let lively = high_energy(frame) + onset;
        let rate = (dt * (1.8 + lively) * (1.0 - self.wash)).min(0.06);
        let slot = wave_slot(self.time);
        for (mote, joined) in self.motes.iter_mut().zip(touching) {
            if joined {
                continue;
            }
            let fresh = unit_from(cell_id(mote.position), slot);
            mote.hue = mix_hue(mote.hue, fresh, rate);
        }
    }

    fn accelerations(&self, frame: &FeatureFrame, motion: f32) -> Vec<Vec2> {
        let count = self.motes.len();
        let mut accel = vec![Vec2::default(); count];
        for left in 0..count {
            for right in (left + 1)..count {
                let (on_left, on_right) = pair_force(
                    self.motes[left].position,
                    self.motes[right].position,
                    self.pole,
                    self.aspect,
                );
                accel[left] = accel[left].add(on_left);
                accel[right] = accel[right].add(on_right);
            }
        }
        let high = high_energy(frame);
        for (index, mote) in self.motes.iter().enumerate() {
            accel[index] = accel[index].add(field_force(
                mote.position,
                index,
                self.pole,
                self.aspect,
                self.pull * motion,
                high * motion,
                self.time,
            ));
        }
        accel
    }

    fn consider_pole(&mut self) {
        if self.motes.is_empty() {
            return;
        }
        match self.pole {
            Pole::Center if self.center_fraction() >= FLIP_AT => self.pole = Pole::Edges,
            Pole::Edges if self.edge_fraction() >= FLIP_AT => self.pole = Pole::Center,
            Pole::Center | Pole::Edges => {}
        }
    }

    fn center_fraction(&self) -> f32 {
        let gathered =
            self.motes.iter().filter(|mote| mote.position.length() <= CENTER_REACH).count();
        share(gathered, self.motes.len())
    }

    fn edge_fraction(&self) -> f32 {
        let aspect = self.aspect;
        let gathered = self
            .motes
            .iter()
            .filter(|mote| edge_distance(mote.position, aspect) <= EDGE_REACH)
            .count();
        share(gathered, self.motes.len())
    }
}

fn pair_force(left: Vec2, right: Vec2, pole: Pole, aspect: f32) -> (Vec2, Vec2) {
    let delta = right.sub(left);
    let dist = delta.length();
    if !(1.0e-4..STRING_REACH).contains(&dist) {
        return (Vec2::default(), Vec2::default());
    }
    let dir = delta.scale(1.0 / dist);
    let field = field_dir(left.add(right).scale(0.5), pole, aspect);
    let align = dir.dot(field).abs();
    let mut magnitude = 0.0;
    if align > 0.72 {
        magnitude += 8.0 * (dist - CHAIN_REST) / STRING_REACH;
    }
    if align < 0.55 && dist < SIDE_REACH {
        magnitude -= 5.0 * (1.0 - dist / SIDE_REACH);
    }
    if dist < CHAIN_REST {
        magnitude -= 4.0 * (CHAIN_REST - dist) / CHAIN_REST;
    }
    let force = dir.scale(magnitude);
    (force, force.scale(-1.0))
}

fn field_force(
    position: Vec2,
    index: usize,
    pole: Pole,
    aspect: f32,
    pull: f32,
    high: f32,
    time: f32,
) -> Vec2 {
    let toward = field_dir(position, pole, aspect);
    let mut accel = toward.scale(1.25 * pull);
    if pole == Pole::Center {
        let gap = edge_distance(position, aspect);
        if gap < WALL {
            let wet = 1.0 - gap / WALL;
            let hold = nearest_edge(position, aspect).sub(position).normalize_or_zero();
            accel = accel.add(hold.scale(wet * wet * 0.9));
            // The long edges shed toward the corners, so the middle of the top and
            // bottom does not collect the whole film.
            let edge = edge_index(position, aspect);
            if edge == 0 || edge == 2 {
                let away = if position.x >= 0.0 { 1.0 } else { -1.0 };
                accel = accel.add(Vec2::new(away * wet * 0.45, 0.0));
            }
        }
    }
    let shiver = (time * (1.4 + high * 2.2) + f32_usize(index) * 0.73).sin();
    accel.add(toward.perp().scale(shiver * high * 0.22))
}

fn field_dir(position: Vec2, pole: Pole, aspect: f32) -> Vec2 {
    match pole {
        Pole::Center => position.scale(-1.0).normalize_or_zero(),
        Pole::Edges => nearest_edge(position, aspect).sub(position).normalize_or_zero(),
    }
}

fn pull_axis(position: Vec2, pole: Pole, aspect: f32) -> Vec2 {
    let axis = field_dir(position, pole, aspect);
    if axis.length() > 1.0e-4 { axis } else { Vec2::new(0.0, 1.0) }
}

fn nearest_edge(position: Vec2, aspect: f32) -> Vec2 {
    let left = position.x + aspect;
    let right = aspect - position.x;
    let bottom = position.y + 1.0;
    let top = 1.0 - position.y;
    let y = position.y.clamp(-1.0, 1.0);
    let x = position.x.clamp(-aspect, aspect);
    if left <= right && left <= bottom && left <= top {
        Vec2::new(-aspect, y)
    } else if right <= bottom && right <= top {
        Vec2::new(aspect, y)
    } else if bottom <= top {
        Vec2::new(x, -1.0)
    } else {
        Vec2::new(x, 1.0)
    }
}

fn edge_distance(position: Vec2, aspect: f32) -> f32 {
    let dx = aspect - position.x.abs();
    let dy = 1.0 - position.y.abs();
    dx.min(dy).max(0.0)
}

/// `0` bottom, `1` right, `2` top, `3` left. Same order as [`edge_quota`].
fn edge_index(position: Vec2, aspect: f32) -> usize {
    let left = position.x + aspect;
    let right = aspect - position.x;
    let bottom = position.y + 1.0;
    let top = 1.0 - position.y;
    if left <= right && left <= bottom && left <= top {
        3
    } else if right <= bottom && right <= top {
        1
    } else if bottom <= top {
        0
    } else {
        2
    }
}

#[cfg(test)]
fn near_corner(position: Vec2, aspect: f32) -> bool {
    let dx = aspect - position.x.abs();
    let dy = 1.0 - position.y.abs();
    dx < 0.38 && dy < 0.38
}

#[cfg(test)]
fn long_edge_middle(position: Vec2, aspect: f32) -> bool {
    let edge = edge_index(position, aspect);
    (edge == 0 || edge == 2) && position.x.abs() < aspect * 0.28
}

fn contain(position: Vec2, aspect: f32) -> Vec2 {
    Vec2::new(position.x.clamp(-aspect, aspect), position.y.clamp(-1.0, 1.0))
}

fn mote_on_edge(index: usize, count: usize, aspect: f32) -> Mote {
    let quota = edge_quota(count.max(1));
    let mut cursor = index;
    let mut edge = 0;
    while edge < 3 && cursor >= quota[edge] {
        cursor -= quota[edge];
        edge += 1;
    }
    let span = quota[edge].max(1);
    let u = (f32_usize(cursor) + 0.5) / f32_usize(span);
    let shaped = bias_toward_ends(u);
    let jitter = (unit_from(u32_from(index), 1) - 0.5) * 0.025;
    let along = (shaped + jitter).clamp(0.015, 0.985);
    let point = point_on_side(edge, along, aspect);
    let inward = point.scale(-1.0).normalize_or_zero();
    let inset = 0.012 + unit_from(u32_from(index), 2) * 0.06;
    Mote {
        position: point.add(inward.scale(inset)),
        velocity: Vec2::default(),
        hue: glob_hue(edge, along),
    }
}

/// Bottom and top take a smaller share than their length. The short sides and
/// the corners keep enough fluid to read on a wide frame.
fn edge_quota(count: usize) -> [usize; 4] {
    let long = count * 28 / 100;
    let rest = count - long * 2;
    let right = rest / 2;
    [long, right, long, rest - right]
}

fn bias_toward_ends(unit: f32) -> f32 {
    let x = (unit - 0.5) * 2.0;
    let curved = x.signum() * x.abs().powf(0.5);
    (curved + 1.0) * 0.5
}

fn point_on_side(edge: usize, along: f32, aspect: f32) -> Vec2 {
    let x = -aspect + along * aspect * 2.0;
    let y = -1.0 + along * 2.0;
    match edge {
        0 => Vec2::new(x, -1.0),
        1 => Vec2::new(aspect, y),
        2 => Vec2::new(x, 1.0),
        _ => Vec2::new(-aspect, y),
    }
}

fn glob_hue(edge: usize, along: f32) -> f32 {
    let slot = (along * 6.0).floor();
    (f32_usize(edge) * 0.27 + slot * 0.17).rem_euclid(1.0)
}

fn drive(frame: &FeatureFrame) -> f32 {
    let low = low_energy(frame);
    0.42 + low * 0.8 + positive(frame.loudness) * 2.2
}

fn low_energy(frame: &FeatureFrame) -> f32 {
    positive(frame.bands.bass)
        + positive(frame.bands.sub) * 0.55
        + positive(frame.bands.low_mid) * 0.3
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

/// A few seconds of sweep, then a longer quiet stretch, even when the room is silent.
fn quiet_wave(time: f32) -> f32 {
    let cycle = (time * 0.07).rem_euclid(1.0);
    if cycle < 0.2 { (cycle / 0.2 * std::f32::consts::PI).sin() } else { 0.0 }
}

fn shown_hue(mote: &Mote, time: f32, wash: f32, turn: f32) -> f32 {
    let phase = mote.position.x * 0.55 + mote.position.y * 0.35;
    let travel = time * (0.35 + wash * 0.5);
    let band = ((phase - travel) * 2.2).sin().max(0.0);
    let sweep = (0.62 + time * 0.02 + phase * 0.08).rem_euclid(1.0);
    let mixed = mix_hue(mote.hue, sweep, (wash * band).min(1.0));
    (mixed + turn).rem_euclid(1.0)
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

/// Mixes hues of touching droplets and reports which droplets are in a glob.
fn diffuse_hues(motes: &mut [Mote], dt: f32) -> Vec<bool> {
    let count = motes.len();
    let mut hues: Vec<f32> = motes.iter().map(|mote| mote.hue).collect();
    let mut touching = vec![false; count];
    for left in 0..count {
        for right in (left + 1)..count {
            let dist = motes[left].position.sub(motes[right].position).length();
            if dist >= COMBINE {
                continue;
            }
            touching[left] = true;
            touching[right] = true;
            let t = ((1.0 - dist / COMBINE) * dt * 7.0).min(0.4);
            let blended = mix_hue(hues[left], hues[right], 0.5);
            hues[left] = mix_hue(hues[left], blended, t);
            hues[right] = mix_hue(hues[right], blended, t);
        }
    }
    for (mote, hue) in motes.iter_mut().zip(hues) {
        mote.hue = hue;
    }
    touching
}

fn hsv(hue: f32, sat: f32, value: f32) -> [f32; 3] {
    let sector = hue.rem_euclid(1.0) * 6.0;
    let whole = sector.floor();
    let frac = sector - whole;
    let down = value * (1.0 - sat);
    let fade = value * (1.0 - sat * frac);
    let rise = value * (1.0 - sat * (1.0 - frac));
    if whole < 1.0 {
        [value, rise, down]
    } else if whole < 2.0 {
        [fade, value, down]
    } else if whole < 3.0 {
        [down, value, rise]
    } else if whole < 4.0 {
        [down, fade, value]
    } else if whole < 5.0 {
        [rise, down, value]
    } else {
        [value, down, fade]
    }
}

fn drop_count(particles: f32) -> usize {
    let scaled = if particles.is_finite() { particles.clamp(0.0, 2.0) } else { 0.0 };
    let rounded = (scaled * BASE_DROPS).round().clamp(0.0, f32_usize(MAX_DROPS));
    if rounded < 0.5 { 0 } else { usize_from_f32(rounded) }
}

fn share(gathered: usize, total: usize) -> f32 {
    if total == 0 { 0.0 } else { f32_usize(gathered) / f32_usize(total) }
}

fn safe_aspect(aspect: f32) -> f32 {
    if aspect.is_finite() && aspect > 0.2 { aspect } else { ASPECT_DEFAULT }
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
fn unit_from(bits: u32, lane: u32) -> f32 {
    let mut mixed = bits.wrapping_mul(0x9E37_79B1) ^ lane.wrapping_mul(0x85EB_CA6B);
    mixed ^= mixed >> 16;
    mixed = mixed.wrapping_mul(0x7FEB_352D);
    mixed ^= mixed >> 15;
    (mixed >> 8) as f32 / 16_777_216.0
}

#[allow(clippy::cast_possible_truncation)]
fn floor_i32(value: f32) -> i32 {
    value.floor() as i32
}

#[allow(clippy::cast_sign_loss)]
fn cell_id(position: Vec2) -> u32 {
    let x = floor_i32(position.x * 3.5);
    let y = floor_i32(position.y * 3.5);
    (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn wave_slot(time: f32) -> u32 {
    if time <= 0.0 { 0 } else { (time * 0.12) as u32 }
}

#[cfg(test)]
mod tests {
    use super::{CENTER_REACH, EDGE_REACH, FerroSim, Look, Mote, Pole};
    use crate::vec2::Vec2;
    use aether_analysis::{Bands, FeatureFrame};

    fn bass() -> FeatureFrame {
        FeatureFrame {
            bands: Bands { bass: 1.0, sub: 0.7, ..Bands::default() },
            loudness: 0.3,
            ..FeatureFrame::default()
        }
    }

    fn mean_radius(sim: &FerroSim) -> f32 {
        let count = sim.motes.len();
        assert!(count > 0);
        sim.motes.iter().map(|mote| mote.position.length()).sum::<f32>() / super::f32_usize(count)
    }

    fn run(frame: &FeatureFrame, look: Look, steps: usize) -> FerroSim {
        let mut sim = FerroSim::new();
        sim.resize(super::drop_count(look.particles), sim.aspect);
        for _ in 0..steps {
            sim.step(frame, look, 1.0 / 60.0, sim.aspect);
        }
        sim
    }

    fn placed(x: f32, y: f32, hue: f32) -> Mote {
        Mote { position: Vec2::new(x, y), velocity: Vec2::default(), hue }
    }

    fn nearest_edge_share(sim: &FerroSim, edge: usize) -> f32 {
        let aspect = sim.aspect;
        let count = sim
            .motes
            .iter()
            .filter(|mote| super::edge_index(mote.position, aspect) == edge)
            .count();
        super::share(count, sim.motes.len())
    }

    #[test]
    fn the_fluid_starts_on_the_edges_with_the_center_armed() {
        let sim = FerroSim::new();
        assert_eq!(sim.pole, Pole::Center);
        assert!(sim.edge_fraction() > 0.95, "{}", sim.edge_fraction());
        assert!(sim.center_fraction() < 0.05, "{}", sim.center_fraction());
    }

    #[test]
    fn corners_and_side_edges_start_with_real_shares() {
        let sim = FerroSim::new();
        let aspect = sim.aspect;
        assert!(nearest_edge_share(&sim, 1) > 0.16, "right {}", nearest_edge_share(&sim, 1));
        assert!(nearest_edge_share(&sim, 3) > 0.16, "left {}", nearest_edge_share(&sim, 3));
        let corners =
            sim.motes.iter().filter(|mote| super::near_corner(mote.position, aspect)).count();
        let middle =
            sim.motes.iter().filter(|mote| super::long_edge_middle(mote.position, aspect)).count();
        assert!(corners * 4 > sim.motes.len(), "corners {corners}");
        assert!(middle < corners, "middle {middle} corners {corners}");
    }

    #[test]
    fn globs_start_on_different_hues() {
        let sim = FerroSim::new();
        let mut bins = [0_u32; 8];
        for mote in &sim.motes {
            let bin = usize_bin(mote.hue);
            bins[bin] += 1;
        }
        let used = bins.iter().filter(|count| **count > 0).count();
        assert!(used >= 6, "{bins:?}");
    }

    #[test]
    fn a_zero_particle_slider_clears_the_fluid() {
        let shot = run(&bass(), Look { particles: 0.0, ..Look::default() }, 5);
        assert!(shot.snapshot().beads.is_empty());
    }

    #[test]
    fn motion_zero_holds_every_droplet() {
        let look = Look { particles: 0.1, ..Look::default() };
        let mut sim = FerroSim::new();
        sim.step(&bass(), look, 1.0 / 60.0, sim.aspect);
        let held: Vec<Vec2> = sim.motes.iter().map(|mote| mote.position).collect();
        let hues: Vec<f32> = sim.motes.iter().map(|mote| mote.hue).collect();
        for _ in 0..30 {
            sim.step(&bass(), Look { motion: 0.0, ..look }, 1.0 / 60.0, sim.aspect);
        }
        for (before, mote) in held.iter().zip(&sim.motes) {
            let delta = (before.x - mote.position.x).abs() + (before.y - mote.position.y).abs();
            assert!(delta < 1.0e-5, "{delta}");
        }
        for (before, mote) in hues.iter().zip(&sim.motes) {
            assert!((before - mote.hue).abs() < 1.0e-5, "{}", mote.hue);
        }
    }

    #[test]
    fn a_louder_low_end_pulls_inward_faster() {
        let look = Look { particles: 0.1, ..Look::default() };
        let quiet = FeatureFrame {
            bands: Bands { bass: 0.05, ..Bands::default() },
            loudness: 0.01,
            ..FeatureFrame::default()
        };
        let soft = mean_radius(&run(&quiet, look, 150));
        let hard = mean_radius(&run(&bass(), look, 150));
        assert!(hard < soft - 0.02, "hard {hard} soft {soft}");
    }

    #[test]
    fn silence_still_moves_and_a_small_sound_moves_more() {
        let look = Look { particles: 0.1, ..Look::default() };
        let still = mean_radius(&run(&FeatureFrame::default(), look, 180));
        let start = mean_radius(&FerroSim::new());
        assert!(still < start - 0.01, "still {still} start {start}");
        let tiny = FeatureFrame {
            bands: Bands { bass: 0.15, ..Bands::default() },
            ..FeatureFrame::default()
        };
        let nudged = mean_radius(&run(&tiny, look, 180));
        assert!(nudged < still, "nudged {nudged} still {still}");
    }

    #[test]
    fn a_radial_pair_stays_tied_while_a_side_pair_splits() {
        let mut sim = FerroSim::new();
        sim.motes = vec![
            placed(0.0, 0.97, 0.1),
            placed(0.018, 0.97, 0.15),
            placed(1.1, 0.97, 0.4),
            placed(1.1, 0.91, 0.45),
        ];
        let look = Look { particles: 4.0 / 480.0, ..Look::default() };
        let side_before = (sim.motes[0].position.x - sim.motes[1].position.x).abs();
        for _ in 0..40 {
            sim.step(&FeatureFrame::default(), look, 1.0 / 60.0, sim.aspect);
        }
        let side_after = (sim.motes[0].position.x - sim.motes[1].position.x).abs();
        let radial_after = (sim.motes[2].position.y - sim.motes[3].position.y).abs();
        assert!(side_after > side_before + 0.015, "side {side_before} -> {side_after}");
        assert!(radial_after < 0.12, "radial {radial_after}");
    }

    #[test]
    fn lifted_droplets_line_up_with_the_pull() {
        let look = Look { particles: 0.15, ..Look::default() };
        let frame = FeatureFrame {
            bands: Bands { bass: 0.35, ..Bands::default() },
            loudness: 0.08,
            ..FeatureFrame::default()
        };
        let sim = run(&frame, look, 140);
        let mut radial = 0;
        let mut sideways = 0;
        for (index, mote) in sim.motes.iter().enumerate() {
            let gap = super::edge_distance(mote.position, sim.aspect);
            if gap < 0.1 || mote.position.length() < 0.35 {
                continue;
            }
            let field = super::field_dir(mote.position, sim.pole, sim.aspect);
            let mut best = 1.0_f32;
            let mut align = 0.0_f32;
            for (other_index, other) in sim.motes.iter().enumerate() {
                if other_index == index {
                    continue;
                }
                let delta = other.position.sub(mote.position);
                let dist = delta.length();
                if dist < best && dist > 1.0e-4 {
                    best = dist;
                    align = delta.normalize_or_zero().dot(field).abs();
                }
            }
            if best > 0.18 {
                continue;
            }
            if align > 0.65 {
                radial += 1;
            } else {
                sideways += 1;
            }
        }
        assert!(radial > sideways, "radial {radial} sideways {sideways}");
    }

    #[test]
    fn yellow_and_blue_make_green() {
        let hue = super::mix_hue(1.0 / 6.0, 2.0 / 3.0, 0.5);
        let rgb = super::hsv(hue, 0.85, 1.0);
        assert!(rgb[1] > rgb[0] + 0.25, "{rgb:?} hue {hue}");
        assert!(rgb[1] > rgb[2], "{rgb:?}");
    }

    #[test]
    fn overlapping_yellow_and_blue_globs_mix() {
        let mut sim = FerroSim::new();
        sim.motes = vec![placed(0.3, 0.25, 1.0 / 6.0), placed(0.3, 0.26, 2.0 / 3.0)];
        let look = Look { particles: 2.0 / 480.0, ..Look::default() };
        for _ in 0..50 {
            sim.step(&FeatureFrame::default(), look, 1.0 / 60.0, sim.aspect);
        }
        let rgb = super::hsv(sim.motes[0].hue, 0.85, 1.0);
        assert!(rgb[1] > rgb[0] + 0.15, "{rgb:?} hue {}", sim.motes[0].hue);
        assert!((sim.motes[0].hue - sim.motes[1].hue).abs() < 0.08);
    }

    #[test]
    fn a_wave_shifts_color_and_then_recedes() {
        let look = Look { particles: 8.0 / 480.0, ..Look::default() };
        let mut sim = FerroSim::new();
        sim.resize(8, sim.aspect);
        let home = sim.snapshot().beads[0].color;
        let hit = FeatureFrame {
            onset: Bands { bass: 0.9, mid: 0.7, ..Bands::default() },
            ..FeatureFrame::default()
        };
        let mut shifted = 0.0_f32;
        for _ in 0..90 {
            sim.step(&hit, look, 1.0 / 60.0, sim.aspect);
            let color = sim.snapshot().beads[0].color;
            let delta = (color[0] - home[0]).abs()
                + (color[1] - home[1]).abs()
                + (color[2] - home[2]).abs();
            shifted = shifted.max(delta);
        }
        assert!(sim.wash > 0.45, "wash {}", sim.wash);
        assert!(shifted > 0.15, "shift {shifted}");
        for _ in 0..220 {
            sim.step(&FeatureFrame::default(), look, 1.0 / 60.0, sim.aspect);
        }
        assert!(sim.wash < 0.35, "wash {}", sim.wash);
        // The onset gathered these into one glob, so the mix is one color.
        // Freed droplets, held apart, take on new colors of their own.
        let look = Look { particles: 5.0 / 480.0, ..Look::default() };
        sim.motes = vec![
            placed(-1.4, -0.75, 0.2),
            placed(1.4, -0.75, 0.2),
            placed(-1.4, 0.75, 0.2),
            placed(1.4, 0.75, 0.2),
            placed(0.0, 0.0, 0.2),
        ];
        for _ in 0..120 {
            sim.step(&FeatureFrame::default(), look, 1.0 / 60.0, sim.aspect);
        }
        assert!(sim.wash < 0.45, "late wash {}", sim.wash);
        let mut bins = [0_u32; 8];
        for mote in &sim.motes {
            bins[usize_bin(mote.hue)] += 1;
        }
        assert!(bins.iter().filter(|count| **count > 0).count() >= 2, "{bins:?}");
    }

    #[test]
    fn a_full_center_hands_the_fluid_to_the_edges() {
        let mut sim = FerroSim::new();
        sim.motes =
            (0..40).map(|index| placed(super::f32_usize(index) * 0.002, 0.0, 0.2)).collect();
        assert!(sim.center_fraction() >= super::FLIP_AT);
        sim.step(&bass(), Look::default(), 1.0 / 60.0, sim.aspect);
        assert_eq!(sim.pole, Pole::Edges);
    }

    #[test]
    fn full_edges_hand_the_fluid_to_the_center() {
        let mut sim = FerroSim::new();
        sim.pole = Pole::Edges;
        let aspect = sim.aspect;
        sim.motes = (0..40)
            .map(|index| {
                let x = -aspect + super::f32_usize(index) * (aspect * 2.0 / 40.0);
                placed(x, -1.0, 0.4)
            })
            .collect();
        assert!(sim.edge_fraction() >= super::FLIP_AT, "{}", sim.edge_fraction());
        assert!(sim.motes.iter().all(|mote| mote.position.length() > CENTER_REACH));
        sim.step(&bass(), Look::default(), 1.0 / 60.0, aspect);
        assert_eq!(sim.pole, Pole::Center);
    }

    #[test]
    fn restart_puts_the_fluid_back_on_the_edges() {
        let mut sim = run(&bass(), Look { particles: 0.1, ..Look::default() }, 90);
        sim.restart(sim.aspect);
        assert_eq!(sim.pole, Pole::Center);
        assert!(sim.edge_fraction() > 0.95, "{}", sim.edge_fraction());
        assert!(
            sim.motes
                .iter()
                .all(|mote| { super::edge_distance(mote.position, sim.aspect) <= EDGE_REACH })
        );
    }

    fn usize_bin(hue: f32) -> usize {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let bin = (hue.rem_euclid(1.0) * 8.0).floor() as usize;
        bin.min(7)
    }
}
