// SPDX-License-Identifier: GPL-2.0-or-later

//! Steps the smoke: hue, pour, burst, gas, and onset ejections.
//!
//! Color `0` follows the centroid and ignores beat kicks. Higher values speed
//! the drift and enlarge the kicks. The pour eases toward the low end and the
//! drift directions wander from the seed so the pose does not loop. A new seed
//! resets directions, warp frequencies, and the random stream. It leaves the
//! current size and burst alone.

use aether_analysis::{Bands, FeatureFrame};

use crate::color::{gas_color, hue_drift, hue_kick, hue_spread};
use crate::field::{
    arm_target, body_scale, camera_eye, core_light, evaporation, folds, major_onset, minor_onset,
};
use crate::pose;
use crate::vec3::{Vec3, positive};

const MOTE_RATE: f32 = 28.0;
const GAS_RATE: f32 = 72.0;
const EJECT_PER_ONSET: f32 = 12.0;
/// One puff is 6 vertices and the mesh holds 4096. These caps stay under that.
const GAS_CAP: usize = 480;
const EJECT_CAP: usize = 200;
const ACC_LIMIT: f32 = 28.0;
const GAS_LIFE: f32 = 1.15;
const EJECT_LIFE: f32 = 0.55;
const BURST_RELEASE: f32 = 0.25;
const ARM_RELEASE: f32 = 0.45;
const PACE_RELEASE: f32 = 0.4;
const BEAT_RELEASE: f32 = 0.4;
const DEFAULT_SEED: u32 = 1;

/// Picture knobs that scale the nebula. Glow is a renderer concern.
///
/// The string has its own look. `symmetry` and `seed` are not part of that one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Maximum emission rate. The music sets the rate up to this cap. `0` emits nothing.
    pub particles: f32,
    /// How fast the hue drifts and how hard beats kick it. `0` holds the centroid color.
    pub color: f32,
    /// Scales the drift of the smoke and the camera. `0` holds the pose still.
    pub motion: f32,
    /// Bilateral fold of the volume. The string ignores this.
    pub symmetry: bool,
    /// Starting seed for drift directions, warp frequencies, and color kicks.
    pub seed: u32,
}

impl Default for Look {
    fn default() -> Self {
        Self { particles: 1.0, color: 0.0, motion: 1.0, symmetry: false, seed: DEFAULT_SEED }
    }
}

/// Numbers the raymarch reads for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    /// Body scale before the pour stretches the smoke.
    pub scale: f32,
    /// How far the smoke currently pours, in world units.
    pub arm_len: f32,
    /// Unit directions the smoke drifts along.
    pub limbs: [Vec3; 3],
    /// Per-limb warp multipliers from the seed.
    pub freq: [f32; 3],
    /// Radian offset of the fold. Motion `0` stops it advancing.
    pub phase: f32,
    /// `1` folds the volume across x. `0` leaves it asymmetric.
    pub symmetry: f32,
    /// How much of the surface is being stripped.
    pub evaporation: f32,
    /// Gyroid fold frequency. Mids move this.
    pub folds: f32,
    /// `0` is a pure tone and `1` is flat noise.
    pub flatness: f32,
    /// Core brightness from bass, before the burst.
    pub core: f32,
    /// Onset light. It releases on its own.
    pub burst: f32,
    /// Stereo width, used as a shear in the warp.
    pub width: f32,
    /// Gas and core color after the centroid gradient and the running hue.
    pub color: [f32; 3],
    /// Spatial hue spread in turns. Zero when the Color slider is zero.
    pub hue_spread: f32,
    /// Drift multiplier. The shader freezes the warp when this is `0`.
    pub motion: f32,
    /// Seconds since the simulation started. This advances even when `motion` is `0`.
    pub time: f32,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            scale: 0.55,
            arm_len: 0.28,
            limbs: [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)],
            freq: [0.85, 0.55, 0.91],
            phase: 0.0,
            symmetry: 0.0,
            evaporation: 0.0,
            folds: 1.0,
            flatness: 0.0,
            core: 0.0,
            burst: 0.0,
            width: 0.0,
            color: [1.0, 0.42, 0.08],
            hue_spread: 0.0,
            motion: 1.0,
            time: 0.0,
        }
    }
}

/// One puff of gas or one ejected spark.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Puff {
    /// World position.
    pub position: Vec3,
    /// Remaining life, `1` when it is born and `0` when it vanishes.
    pub life: f32,
    /// `true` for evaporating gas, `false` for an onset ejection.
    pub gas: bool,
    /// Billboard radius.
    pub size: f32,
}

/// Everything the renderer needs to draw one frame of the nebula.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The volumetric body.
    pub shape: Shape,
    /// Gas and ejections. Gas hangs for the release; ejections are short.
    pub puffs: Vec<Puff>,
    /// Camera eye for this frame.
    pub eye: Vec3,
}

/// The running nebula.
#[derive(Debug, Clone)]
pub struct NebulaSim {
    time: f32,
    burst: f32,
    arm_len: f32,
    phase: f32,
    hue: f32,
    pace: f32,
    beat: f32,
    seed: u32,
    seeded: bool,
    limbs: [Vec3; 3],
    drift: [Vec3; 3],
    freq: [f32; 3],
    grains: Vec<Grain>,
    gas_acc: f32,
    eject_acc: f32,
    last_onset: Bands,
    rng: Rng,
    last_frame: FeatureFrame,
    last_look: Look,
}

impl Default for NebulaSim {
    fn default() -> Self {
        Self::new()
    }
}

impl NebulaSim {
    /// A small still body, seeded, with no gas and no burst.
    #[must_use]
    pub fn new() -> Self {
        let mut sim = Self {
            time: 0.0,
            burst: 0.0,
            arm_len: 0.28,
            phase: 0.0,
            hue: 0.0,
            pace: 0.0,
            beat: 0.0,
            seed: 0,
            seeded: false,
            limbs: [Vec3::default(); 3],
            drift: [Vec3::default(); 3],
            freq: [1.0; 3],
            grains: Vec::new(),
            gas_acc: 0.0,
            eject_acc: 0.0,
            last_onset: Bands::default(),
            rng: Rng::from_seed(pose::rng_state(DEFAULT_SEED)),
            last_frame: FeatureFrame::default(),
            last_look: Look::default(),
        };
        sim.apply_seed(DEFAULT_SEED);
        sim
    }

    /// Advances the simulation by `dt` seconds.
    ///
    /// A non-finite or negative `dt` is treated as zero. Size, folds, pour, and
    /// evaporation follow the current frame with no beat gate. An onset throws
    /// one ejection burst for that analysis frame: redrawing the same frame
    /// does not throw another. Changing [`Look::seed`] re-seeds directions and
    /// the random stream without clearing the burst or the current pour.
    pub fn step(&mut self, frame: &FeatureFrame, look: Look, dt: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.apply_seed(look.seed);
        self.time += dt;
        self.last_frame = *frame;
        self.last_look = look;
        let decayed = self.burst * (-dt / BURST_RELEASE).exp();
        self.burst = decayed.max(onset_sum(frame) * 1.2);
        self.follow_pace(frame, dt);
        self.beat *= (-dt / BEAT_RELEASE).exp();
        self.ease_arm(frame, dt);
        let fresh = frame.onset != self.last_onset;
        if fresh {
            self.on_onset(frame, look);
            self.last_onset = frame.onset;
        }
        self.drift_hue(look, dt);
        self.advance_phase(look, dt);
        self.drift_limbs(look, dt);
        self.advance_grains(music_level(frame), dt);
        self.emit(frame, look, dt, fresh);
    }

    /// The current picture.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let frame = &self.last_frame;
        let look = self.last_look;
        let shape = Shape {
            scale: body_scale(frame),
            arm_len: self.arm_len,
            limbs: self.limbs,
            freq: self.freq,
            phase: self.phase,
            symmetry: if look.symmetry { 1.0 } else { 0.0 },
            evaporation: evaporation(frame),
            folds: folds(frame),
            flatness: positive(frame.flatness).clamp(0.0, 1.0),
            core: core_light(frame),
            burst: self.burst,
            width: positive(frame.width).clamp(0.0, 1.0),
            color: gas_color(frame.centroid, self.hue),
            hue_spread: hue_spread(look.color, self.beat),
            motion: positive(look.motion),
            time: self.time,
        };
        Snapshot {
            shape,
            puffs: self.grains.iter().map(Grain::view).collect(),
            eye: camera_eye(self.time, look.motion),
        }
    }

    fn apply_seed(&mut self, seed: u32) {
        if self.seeded && self.seed == seed {
            return;
        }
        self.seed = seed;
        self.seeded = true;
        self.rng = Rng::from_seed(pose::rng_state(seed));
        let pose = pose::from_seed(seed);
        self.limbs = pose.limbs;
        self.freq = pose.freq;
        self.phase = pose.phase;
        self.drift = [Vec3::default(); 3];
    }

    fn follow_pace(&mut self, frame: &FeatureFrame, dt: f32) {
        let activity = onset_sum(frame);
        let released = self.pace * (-dt / PACE_RELEASE).exp();
        self.pace = released.max(activity);
    }

    fn ease_arm(&mut self, frame: &FeatureFrame, dt: f32) {
        let target = arm_target(frame);
        let blend = 1.0 - (-dt / ARM_RELEASE).exp();
        self.arm_len += (target - self.arm_len) * blend;
    }

    fn on_onset(&mut self, frame: &FeatureFrame, look: Look) {
        let major = major_onset(frame);
        let minor = minor_onset(frame);
        let spin = self.rng.signed();
        self.hue = wrap_unit(self.hue + hue_kick(major, minor, look.color, spin));
        let phase_spin = self.rng.signed();
        let shove = positive(look.motion) * (0.12 + major * 0.7 + minor * 0.22);
        self.phase += phase_spin * shove;
        self.beat = self.beat.max(major * 0.8 + minor * 0.35);
        if major > 1.0e-4 {
            self.redirect(major);
        }
    }

    fn redirect(&mut self, major: f32) {
        let mix = (major * 0.5).clamp(0.0, 0.8);
        for index in 0..3 {
            let amount = mix * redirect_weight(index);
            let aim = direction(&mut self.rng);
            self.limbs[index] = blend_dir(self.limbs[index], aim, amount);
            self.drift[index] = self.drift[index].scale(1.0 - amount);
        }
        self.separate_limbs();
    }

    fn drift_hue(&mut self, look: Look, dt: f32) {
        self.hue = wrap_unit(self.hue + hue_drift(look.color, self.pace) * dt);
    }

    fn advance_phase(&mut self, look: Look, dt: f32) {
        let motion = positive(look.motion);
        self.phase += dt * motion * (0.17 + self.pace * 0.65);
        self.phase = self.phase.rem_euclid(std::f32::consts::TAU);
    }

    fn drift_limbs(&mut self, look: Look, dt: f32) {
        let motion = positive(look.motion);
        if motion < 1.0e-6 {
            return;
        }
        let drive = dt * motion * (0.08 + self.pace * 0.35);
        let leak = (1.0 - dt * 0.12).clamp(0.0, 1.0);
        for index in 0..3 {
            let noise = Vec3::new(self.rng.signed(), self.rng.signed(), self.rng.signed());
            self.drift[index] = self.drift[index].scale(leak).add(noise.scale(drive));
            let next = self.limbs[index].add(self.drift[index]).normalize_or_zero();
            if next.length() > 0.0 {
                self.limbs[index] = next;
            }
        }
        self.separate_limbs();
    }

    fn separate_limbs(&mut self) {
        self.limbs[1] = push_apart(self.limbs[0], self.limbs[1]);
        self.limbs[2] = push_apart(self.limbs[0], self.limbs[2]);
        self.limbs[2] = push_apart(self.limbs[1], self.limbs[2]);
    }

    fn advance_grains(&mut self, level: f32, dt: f32) {
        let blend = 1.0 - (-dt / 0.28).exp();
        self.grains.retain_mut(|grain| {
            let target = grain.cruise * level;
            grain.speed += (target - grain.speed) * blend;
            grain.position = grain.position.add(grain.heading.scale(grain.speed * dt));
            grain.life -= dt;
            grain.life > 0.0
        });
    }

    fn emit(&mut self, frame: &FeatureFrame, look: Look, dt: f32, fresh: bool) {
        let particles = positive(look.particles);
        if particles == 0.0 {
            self.gas_acc = 0.0;
            self.eject_acc = 0.0;
            return;
        }
        let level = music_level(frame);
        let flat = positive(frame.flatness).clamp(0.0, 1.0);
        let evap = evaporation(frame);
        // `particles` is the ceiling. Silence keeps `level` at 0, so nothing is born.
        let mote = level * particles * MOTE_RATE * dt;
        let gas = level * evap * (0.25 + flat) * particles * GAS_RATE * dt;
        self.gas_acc = (self.gas_acc + mote + gas).min(ACC_LIMIT);
        if fresh {
            let eject = onset_sum(frame).min(1.5) * EJECT_PER_ONSET * particles;
            self.eject_acc = (self.eject_acc + eject).min(ACC_LIMIT);
        }
        let scale = body_scale(frame);
        self.spawn(scale, level, true);
        self.spawn(scale, level, false);
    }

    fn spawn(&mut self, scale: f32, level: f32, gas: bool) {
        let cap = if gas { GAS_CAP } else { EJECT_CAP };
        let life = if gas { GAS_LIFE } else { EJECT_LIFE };
        while self.accumulator(gas) >= 1.0 && self.count(gas) < cap {
            self.spend(gas);
            let (position, travel) = self.puff_motion(scale);
            let (cruise, size) = if gas {
                (0.16 + self.rng.unit() * 0.28, 0.09 + self.rng.unit() * 0.07)
            } else {
                (0.7 + self.rng.unit() * 0.9, 0.02 + self.rng.unit() * 0.025)
            };
            self.grains.push(Grain::new(position, travel, cruise * level, cruise, life, size, gas));
        }
    }

    fn puff_motion(&mut self, scale: f32) -> (Vec3, Vec3) {
        if self.rng.unit() < 0.72 {
            let axis = self.pick_limb();
            let along = scale * 0.3 + self.rng.unit() * self.arm_len.max(scale * 0.25);
            let side = direction(&mut self.rng).scale(scale * (0.04 + self.rng.unit() * 0.16));
            let position = axis.scale(along).add(side);
            let outward =
                axis.scale(0.7).add(side.normalize_or_zero().scale(0.3)).normalize_or_zero();
            let travel = if outward.length() > 0.0 { outward } else { axis };
            (position, travel)
        } else {
            let travel = direction(&mut self.rng);
            let radius = scale * (0.7 + self.rng.unit() * 0.5);
            (travel.scale(radius), travel)
        }
    }

    fn pick_limb(&mut self) -> Vec3 {
        let roll = self.rng.unit();
        if roll < 1.0 / 3.0 {
            self.limbs[0]
        } else if roll < 2.0 / 3.0 {
            self.limbs[1]
        } else {
            self.limbs[2]
        }
    }

    fn accumulator(&self, gas: bool) -> f32 {
        if gas { self.gas_acc } else { self.eject_acc }
    }

    fn spend(&mut self, gas: bool) {
        if gas {
            self.gas_acc -= 1.0;
        } else {
            self.eject_acc -= 1.0;
        }
    }

    fn count(&self, gas: bool) -> usize {
        self.grains.iter().filter(|grain| grain.gas == gas).count()
    }

    /// Mean current speed. Empty is zero, which is also what silence eases toward.
    #[cfg(test)]
    fn mean_speed(&self) -> f32 {
        let count = self.grains.len();
        if count == 0 {
            return 0.0;
        }
        let sum = self.grains.iter().map(|grain| grain.speed).sum::<f32>();
        sum / count_as_f32(count)
    }
}

#[cfg(test)]
#[allow(clippy::cast_precision_loss)]
fn count_as_f32(count: usize) -> f32 {
    count as f32
}

fn redirect_weight(index: usize) -> f32 {
    match index {
        0 => 1.0,
        1 => 0.7,
        _ => 0.45,
    }
}

fn blend_dir(current: Vec3, aim: Vec3, amount: f32) -> Vec3 {
    let mixed = current.scale(1.0 - amount).add(aim.scale(amount)).normalize_or_zero();
    if mixed.length() > 0.0 { mixed } else { current }
}

fn push_apart(kept: Vec3, other: Vec3) -> Vec3 {
    if kept.dot(other).abs() < 0.93 {
        return other;
    }
    let tangent = kept.cross(Vec3::new(0.2, 1.0, 0.07)).normalize_or_zero();
    let kick = if tangent.length() > 0.0 { tangent } else { Vec3::new(0.0, 0.0, 1.0) };
    let next = other.add(kick.scale(0.5)).normalize_or_zero();
    if next.length() > 0.0 { next } else { other }
}

fn wrap_unit(value: f32) -> f32 {
    if value.is_finite() { value.rem_euclid(1.0) } else { 0.0 }
}

/// How hard the music is asking for particles, from 0 at silence to 1 at the cap.
fn music_level(frame: &FeatureFrame) -> f32 {
    let bands = positive(frame.bands.sub)
        + positive(frame.bands.bass)
        + positive(frame.bands.low_mid)
        + positive(frame.bands.mid)
        + positive(frame.bands.high_mid)
        + positive(frame.bands.air);
    let energy = positive(frame.loudness) * 4.0 + bands * 0.45 + onset_sum(frame) * 0.65;
    energy.clamp(0.0, 1.0)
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

fn direction(rng: &mut Rng) -> Vec3 {
    let dir = Vec3::new(rng.signed(), rng.signed(), rng.signed()).normalize_or_zero();
    if dir.length() > 0.0 { dir } else { Vec3::new(0.0, 1.0, 0.0) }
}

#[derive(Debug, Clone, Copy)]
struct Grain {
    position: Vec3,
    /// Unit direction. Kept after speed falls to zero so a new swell can carry it.
    heading: Vec3,
    /// Current speed. Eases toward `cruise * music`.
    speed: f32,
    /// Speed at full music. The particle slider does not scale this.
    cruise: f32,
    life: f32,
    span: f32,
    size: f32,
    gas: bool,
}

impl Grain {
    fn new(
        position: Vec3,
        heading: Vec3,
        speed: f32,
        cruise: f32,
        span: f32,
        size: f32,
        gas: bool,
    ) -> Self {
        let heading = heading.normalize_or_zero();
        let heading = if heading.length() > 0.0 { heading } else { Vec3::new(0.0, 1.0, 0.0) };
        Self { position, heading, speed, cruise, life: span, span, size, gas }
    }

    fn view(&self) -> Puff {
        let life = if self.span > 1.0e-4 { (self.life / self.span).clamp(0.0, 1.0) } else { 0.0 };
        Puff { position: self.position, life, gas: self.gas, size: self.size }
    }
}

#[derive(Debug, Clone, Copy)]
struct Rng(u32);

impl Rng {
    fn from_seed(state: u32) -> Self {
        Self(if state == 0 { 0xA3C5_9F17 } else { state })
    }

    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        if self.0 == 0 {
            self.0 = 0xA3C5_9F17;
        }
        unit_from_bits(self.0)
    }

    fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

#[allow(clippy::cast_precision_loss)]
fn unit_from_bits(bits: u32) -> f32 {
    (bits >> 8) as f32 / 16_777_216.0
}

#[cfg(test)]
mod tests {
    use super::{Look, NebulaSim};
    use crate::color::gas_color;
    use aether_analysis::{Bands, FeatureFrame};

    fn highs(flatness: f32) -> FeatureFrame {
        FeatureFrame {
            bands: Bands { air: 1.0, high_mid: 1.0, ..Bands::default() },
            flatness,
            ..FeatureFrame::default()
        }
    }

    fn bass() -> FeatureFrame {
        FeatureFrame {
            bands: Bands { bass: 1.0, sub: 0.8, ..Bands::default() },
            loudness: 0.4,
            ..FeatureFrame::default()
        }
    }

    fn run(frame: &FeatureFrame, look: Look, steps: usize) -> super::Snapshot {
        let mut sim = NebulaSim::new();
        for _ in 0..steps {
            sim.step(frame, look, 1.0 / 60.0);
        }
        sim.snapshot()
    }

    fn gas_count(frame: &FeatureFrame, look: Look) -> usize {
        run(frame, look, 60).puffs.iter().filter(|puff| puff.gas).count()
    }

    fn color_distance(left: [f32; 3], right: [f32; 3]) -> f32 {
        (left[0] - right[0]).abs() + (left[1] - right[1]).abs() + (left[2] - right[2]).abs()
    }

    #[test]
    fn a_noisier_frame_births_more_gas() {
        let tonal = gas_count(&highs(0.0), Look::default());
        let noisy = gas_count(&highs(1.0), Look::default());
        let quiet = gas_count(&FeatureFrame::default(), Look::default());
        assert!(noisy > tonal, "noisy {noisy} tonal {tonal}");
        assert!(tonal > quiet, "tonal {tonal} quiet {quiet}");
    }

    #[test]
    fn a_zero_particle_slider_emits_nothing() {
        let frame = FeatureFrame {
            bands: Bands { air: 1.0, high_mid: 1.0, bass: 1.0, ..Bands::default() },
            onset: Bands { bass: 1.0, air: 1.0, ..Bands::default() },
            flatness: 1.0,
            ..FeatureFrame::default()
        };
        let look = Look { particles: 0.0, ..Look::default() };
        assert!(run(&frame, look, 60).puffs.is_empty());
    }

    #[test]
    fn an_onset_throws_several_sparks_and_does_not_stack() {
        let frame = FeatureFrame {
            onset: Bands { bass: 1.0, ..Bands::default() },
            ..FeatureFrame::default()
        };
        let look = Look { particles: 2.0, ..Look::default() };
        let mut sim = NebulaSim::new();
        sim.step(&frame, look, 1.0 / 60.0);
        let thrown = sim.snapshot().puffs.iter().filter(|puff| !puff.gas).count();
        assert!(thrown >= 8, "{thrown}");
        sim.step(&frame, look, 1.0 / 60.0);
        let held = sim.snapshot().puffs.iter().filter(|puff| !puff.gas).count();
        assert!(held <= thrown, "held {held} thrown {thrown}");
    }

    #[test]
    fn a_zero_color_slider_holds_the_centroid() {
        let frame = FeatureFrame {
            centroid: 0.2,
            onset: Bands { bass: 1.0, air: 0.5, ..Bands::default() },
            ..FeatureFrame::default()
        };
        let shot = run(&frame, Look { color: 0.0, ..Look::default() }, 120);
        let expected = gas_color(0.2, 0.0);
        let moved = color_distance(shot.shape.color, expected);
        assert!(moved < 1.0e-4, "{moved} {:?}", shot.shape.color);
    }

    #[test]
    fn a_higher_color_slider_drifts_further() {
        let frame = FeatureFrame { centroid: 0.15, ..FeatureFrame::default() };
        let base = gas_color(0.15, 0.0);
        let slow = run(&frame, Look { color: 0.2, ..Look::default() }, 120);
        let fast = run(&frame, Look { color: 1.0, ..Look::default() }, 120);
        let slow_move = color_distance(slow.shape.color, base);
        let fast_move = color_distance(fast.shape.color, base);
        assert!(fast_move > slow_move + 0.02, "fast {fast_move} slow {slow_move}");
    }

    #[test]
    fn a_major_onset_moves_the_hue_more_than_a_minor_one() {
        let look = Look { color: 1.0, ..Look::default() };
        let major = FeatureFrame {
            onset: Bands { bass: 1.0, ..Bands::default() },
            ..FeatureFrame::default()
        };
        let minor = FeatureFrame {
            onset: Bands { air: 1.0, ..Bands::default() },
            ..FeatureFrame::default()
        };
        let base = gas_color(0.0, 0.0);
        let major_move = color_distance(run(&major, look, 1).shape.color, base);
        let minor_move = color_distance(run(&minor, look, 1).shape.color, base);
        assert!(major_move > minor_move, "major {major_move} minor {minor_move}");
    }

    #[test]
    fn arms_extend_with_bass_and_recede() {
        let mut sim = NebulaSim::new();
        let look = Look::default();
        for _ in 0..30 {
            sim.step(&FeatureFrame::default(), look, 1.0 / 60.0);
        }
        let rest = sim.snapshot().shape.arm_len;
        for _ in 0..90 {
            sim.step(&bass(), look, 1.0 / 60.0);
        }
        let grown = sim.snapshot().shape.arm_len;
        assert!(grown > rest + 0.6, "grown {grown} rest {rest}");
        for _ in 0..180 {
            sim.step(&FeatureFrame::default(), look, 1.0 / 60.0);
        }
        let receded = sim.snapshot().shape.arm_len;
        assert!(receded < grown - 0.5, "receded {receded} grown {grown}");
    }

    #[test]
    fn two_seeds_take_different_shapes() {
        let look_a = Look { seed: 1, ..Look::default() };
        let look_b = Look { seed: 2, ..Look::default() };
        let first = run(&bass(), look_a, 30).shape;
        let second = run(&bass(), look_b, 30).shape;
        let freq = (0..3).map(|index| (first.freq[index] - second.freq[index]).abs()).sum::<f32>();
        assert!(freq > 0.05, "{freq}");
        let limbs = (first.limbs[0].x - second.limbs[0].x).abs()
            + (first.limbs[1].y - second.limbs[1].y).abs();
        assert!(limbs > 0.05, "{limbs}");
    }

    #[test]
    fn a_new_seed_keeps_a_grown_arm() {
        let mut sim = NebulaSim::new();
        let look = Look::default();
        for _ in 0..90 {
            sim.step(&bass(), look, 1.0 / 60.0);
        }
        let grown = sim.snapshot().shape;
        sim.step(&bass(), Look { seed: 9, ..look }, 1.0 / 60.0);
        let after = sim.snapshot().shape;
        assert!(grown.arm_len > 1.0, "{}", grown.arm_len);
        assert!(after.arm_len > grown.arm_len * 0.8, "{} vs {}", after.arm_len, grown.arm_len);
        let freq = (0..3).map(|index| (grown.freq[index] - after.freq[index]).abs()).sum::<f32>();
        assert!(freq > 0.05, "{freq}");
    }

    #[test]
    fn silence_emits_nothing_even_at_the_ceiling() {
        let look = Look { particles: 2.0, ..Look::default() };
        assert!(run(&FeatureFrame::default(), look, 90).puffs.is_empty());
    }

    #[test]
    fn a_higher_ceiling_births_more_at_the_same_music() {
        let frame = FeatureFrame { loudness: 0.08, ..FeatureFrame::default() };
        let few = gas_count(&frame, Look { particles: 0.4, ..Look::default() });
        let many = gas_count(&frame, Look { particles: 1.6, ..Look::default() });
        assert!(few > 0, "{few}");
        assert!(many > few, "many {many} few {few}");
    }

    #[test]
    fn particles_slow_when_the_music_stops() {
        let look = Look::default();
        let mut sim = NebulaSim::new();
        for _ in 0..24 {
            sim.step(&bass(), look, 1.0 / 60.0);
        }
        let moving = sim.mean_speed();
        assert!(moving > 0.05, "{moving}");
        assert!(!sim.snapshot().puffs.is_empty());
        for _ in 0..40 {
            sim.step(&FeatureFrame::default(), look, 1.0 / 60.0);
        }
        let settled = sim.mean_speed();
        assert!(!sim.snapshot().puffs.is_empty(), "grains died before they could stop");
        assert!(settled < moving * 0.15, "settled {settled} moving {moving}");
    }

    #[test]
    fn mirror_reaches_the_snapshot() {
        let mut sim = NebulaSim::new();
        let on = Look { symmetry: true, ..Look::default() };
        sim.step(&FeatureFrame::default(), on, 0.016);
        assert!((sim.snapshot().shape.symmetry - 1.0).abs() < 1.0e-5);
        sim.step(&FeatureFrame::default(), Look::default(), 0.016);
        assert!(sim.snapshot().shape.symmetry < 0.5);
    }
}
