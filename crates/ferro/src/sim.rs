// SPDX-License-Identifier: GPL-2.0-or-later

//! Steps the ferrofluid: cohesion, the armed magnet, and the polarity flip.
//!
//! Droplet count follows the Particles slider. `0` clears the fluid. Color is
//! the highlight hue. Motion scales the pull. `0` leaves every droplet where
//! it is and does not flip the magnet.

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
/// Depth of the edge wetting. Inside this band the edge still tugs.
const EDGE_BAND: f32 = 0.14;
/// Share of the fluid that flips the armed magnet.
const FLIP_AT: f32 = 0.95;
/// Neighbors inside this distance share a glob.
const LINK: f32 = 0.055;
/// Neighbors inside this distance push apart.
const REPEL: f32 = 0.02;
const ASPECT_DEFAULT: f32 = 16.0 / 9.0;

/// Picture knobs for the ferrofluid. Glow, mirror, and seed are not its concern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// How much fluid. `0` clears it. `1` is the nominal count. `2` doubles it.
    pub particles: f32,
    /// Highlight hue in turns. `0` is a cool silver.
    pub color: f32,
    /// Scales the magnetic pull. `0` freezes the fluid.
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
    /// Metaball radius in the same units.
    pub radius: f32,
}

/// Everything the renderer needs for one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The fluid. Empty when the Particles slider is `0`.
    pub beads: Vec<Bead>,
    /// Specular color.
    pub highlight: [f32; 3],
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
    time: f32,
    color: f32,
    radius: f32,
}

#[derive(Debug, Clone, Copy)]
struct Mote {
    position: Vec2,
    velocity: Vec2,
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
            time: 0.0,
            color: 0.0,
            radius: 0.046,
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
        let low = low_energy(frame);
        self.radius = (0.044 + low * 0.01).clamp(0.04, 0.06);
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
        Snapshot {
            beads: self.motes.iter().map(|mote| Bead { position: mote.position, radius }).collect(),
            highlight: highlight(self.color),
            aspect: self.aspect,
            pole: self.pole,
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
    if !(1.0e-4..LINK).contains(&dist) {
        return (Vec2::default(), Vec2::default());
    }
    let dir = delta.scale(1.0 / dist);
    let field = field_dir(left, pole, aspect);
    let align = dir.dot(field).abs();
    let magnitude =
        if dist < REPEL { -6.5 * (1.0 - 0.7 * align) } else { 2.4 * (0.15 + 0.85 * align) };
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
        if gap < EDGE_BAND {
            let wet = 1.0 - gap / EDGE_BAND;
            let hold = nearest_edge(position, aspect).sub(position).normalize_or_zero();
            accel = accel.add(hold.scale(wet * 0.38));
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

fn contain(position: Vec2, aspect: f32) -> Vec2 {
    Vec2::new(position.x.clamp(-aspect, aspect), position.y.clamp(-1.0, 1.0))
}

fn mote_on_edge(index: usize, count: usize, aspect: f32) -> Mote {
    let clumps = 12.0;
    let slot = (f32_usize(index) * clumps / f32_usize(count.max(1))).floor();
    let center = (slot + 0.5) / clumps;
    let jitter = (unit_from(u32_from(index), 1) - 0.5) * 0.018;
    let point = edge_point(center + jitter, aspect);
    let inward = point.scale(-1.0).normalize_or_zero();
    let inset = 0.02 + unit_from(u32_from(index), 2) * 0.035;
    Mote { position: point.add(inward.scale(inset)), velocity: Vec2::default() }
}

fn edge_point(t: f32, aspect: f32) -> Vec2 {
    let width = aspect * 2.0;
    let height = 2.0;
    let span = 2.0 * (width + height);
    let mut along = t.rem_euclid(1.0) * span;
    if along < width {
        return Vec2::new(-aspect + along, -1.0);
    }
    along -= width;
    if along < height {
        return Vec2::new(aspect, -1.0 + along);
    }
    along -= height;
    if along < width {
        return Vec2::new(aspect - along, 1.0);
    }
    along -= width;
    Vec2::new(-aspect, 1.0 - along)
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

fn highlight(turn: f32) -> [f32; 3] {
    if turn < 1.0e-4 {
        return [0.82, 0.88, 0.95];
    }
    hsv(turn, 0.45, 1.0)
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

    #[test]
    fn the_fluid_starts_on_the_edges_with_the_center_armed() {
        let sim = FerroSim::new();
        assert_eq!(sim.pole, Pole::Center);
        assert!(sim.edge_fraction() > 0.95, "{}", sim.edge_fraction());
        assert!(sim.center_fraction() < 0.05, "{}", sim.center_fraction());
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
        for _ in 0..30 {
            sim.step(&bass(), Look { motion: 0.0, ..look }, 1.0 / 60.0, sim.aspect);
        }
        for (before, mote) in held.iter().zip(&sim.motes) {
            let delta = (before.x - mote.position.x).abs() + (before.y - mote.position.y).abs();
            assert!(delta < 1.0e-5, "{delta}");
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
    fn a_full_center_hands_the_fluid_to_the_edges() {
        let mut sim = FerroSim::new();
        sim.motes = (0..40)
            .map(|index| Mote {
                position: Vec2::new(super::f32_usize(index) * 0.002, 0.0),
                velocity: Vec2::default(),
            })
            .collect();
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
                Mote { position: Vec2::new(x, -1.0), velocity: Vec2::default() }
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
        assert!(sim.motes.iter().all(|mote| edge_ok(mote, sim.aspect)));
    }

    fn edge_ok(mote: &Mote, aspect: f32) -> bool {
        super::edge_distance(mote.position, aspect) <= EDGE_REACH
    }
}
