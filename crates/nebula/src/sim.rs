// SPDX-License-Identifier: GPL-2.0-or-later

//! Steps the smoke: hue, pour, tunnel travel, drift, gas, and onset ejections.
//!
//! Color `0` follows the centroid and ignores beat kicks. Higher values speed
//! the drift and enlarge the kicks. The pour, the travel through the tunnel,
//! and the path of the mouth all ease. A beat speeds that travel. It does not
//! teleport the pose. A new seed resets directions, warp frequencies, and the
//! random stream. It leaves the current size, the place of the mouth, and the
//! burst alone.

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
const ARM_RELEASE: f32 = 1.15;
const FLOW_RELEASE: f32 = 1.15;
/// How far the mouth may glide. The vertical limit sits past the frame.
const FLOOR_X: f32 = 4.6;
const FLOOR_Y: f32 = 3.3;
const FLOOR_Z: f32 = 2.4;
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
    /// Where the mouth is. The camera keeps looking at the origin.
    pub center: Vec3,
    /// Travel drive for the tunnel scroll. Motion `0` freezes the scroll.
    pub sway: f32,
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
            center: Vec3::default(),
            sway: 0.0,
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
    /// Color for this puff. A complement eases toward the body color from birth.
    pub color: [f32; 3],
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
    scale: f32,
    evap: f32,
    fold_amount: f32,
    flat: f32,
    width: f32,
    core: f32,
    center: Vec3,
    wander_vel: Vec3,
    glide: f32,
    flow_push: f32,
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
            scale: 0.55,
            evap: 0.0,
            fold_amount: 1.0,
            flat: 0.0,
            width: 0.0,
            core: 0.0,
            center: Vec3::default(),
            wander_vel: Vec3::default(),
            glide: 0.0,
            flow_push: 0.0,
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
    /// evaporation ease toward the current frame with no beat gate. An onset
    /// throws one ejection burst for that analysis frame: redrawing the same
    /// frame does not throw another. Changing [`Look::seed`] re-seeds directions
    /// and the random stream without clearing the burst, the pour, or the place
    /// on the floor.
    pub fn step(&mut self, frame: &FeatureFrame, look: Look, dt: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.apply_seed(look.seed);
        self.time += dt;
        self.last_frame = *frame;
        self.last_look = look;
        self.ease_burst(frame, dt);
        self.follow_pace(frame, dt);
        self.beat *= (-dt / BEAT_RELEASE).exp();
        self.ease_arm(frame, dt);
        self.ease_body(frame, dt);
        self.glide = ease(self.glide, music_level(frame), dt, 0.85);
        self.glide_across(look, dt);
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
        let live = gas_color(frame.centroid, self.hue);
        let shape = Shape {
            scale: self.scale,
            arm_len: self.arm_len,
            limbs: self.limbs,
            freq: self.freq,
            phase: self.phase,
            symmetry: if look.symmetry { 1.0 } else { 0.0 },
            evaporation: self.evap,
            folds: self.fold_amount,
            flatness: self.flat,
            core: self.core,
            burst: self.burst,
            width: self.width,
            color: live,
            hue_spread: hue_spread(look.color, self.beat),
            motion: positive(look.motion),
            time: self.time,
            center: self.center,
            sway: self.glide * 0.85 + self.flow_push * 0.4,
        };
        Snapshot {
            shape,
            puffs: self.grains.iter().map(|grain| grain.view(live)).collect(),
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

    fn ease_burst(&mut self, frame: &FeatureFrame, dt: f32) {
        let target = onset_sum(frame) * 1.1;
        let tau = if target > self.burst { 0.12 } else { 0.5 };
        self.burst = ease(self.burst, target, dt, tau);
    }

    fn ease_arm(&mut self, frame: &FeatureFrame, dt: f32) {
        self.arm_len = ease(self.arm_len, arm_target(frame), dt, ARM_RELEASE);
    }

    fn ease_body(&mut self, frame: &FeatureFrame, dt: f32) {
        self.scale = ease(self.scale, body_scale(frame), dt, 0.95);
        self.evap = ease(self.evap, evaporation(frame), dt, 0.8);
        self.fold_amount = ease(self.fold_amount, folds(frame), dt, 0.85);
        self.flat = ease(self.flat, positive(frame.flatness).clamp(0.0, 1.0), dt, 0.65);
        self.width = ease(self.width, positive(frame.width).clamp(0.0, 1.0), dt, 0.7);
        self.core = ease(self.core, core_light(frame), dt, 0.4);
    }

    fn glide_across(&mut self, look: Look, dt: f32) {
        let motion = positive(look.motion);
        if motion < 1.0e-6 {
            return;
        }
        let push = self.limbs[0]
            .scale(self.glide * 0.7 * motion)
            .add(self.limbs[1].scale(self.glide * 0.35 * motion));
        self.wander_vel = lerp_vec(self.wander_vel, push, dt, 1.35);
        self.center = soften_floor(self.center.add(self.wander_vel.scale(dt)));
    }

    fn on_onset(&mut self, frame: &FeatureFrame, look: Look) {
        let major = major_onset(frame);
        let minor = minor_onset(frame);
        let spin = self.rng.signed();
        self.hue = wrap_unit(self.hue + hue_kick(major, minor, look.color, spin));
        self.beat = self.beat.max(major * 0.8 + minor * 0.35);
        let surge = positive(look.motion) * (major * 0.7 + minor * 0.25);
        self.flow_push = self.flow_push.max(surge).min(1.2);
        if major > 1.0e-4 {
            self.nudge_drift(major);
        }
    }

    fn nudge_drift(&mut self, major: f32) {
        let impulse = (major * 0.08).min(0.2);
        for slot in &mut self.drift {
            let kick = Vec3::new(self.rng.signed(), self.rng.signed(), self.rng.signed());
            *slot = slot.add(kick.scale(impulse));
        }
    }

    fn drift_hue(&mut self, look: Look, dt: f32) {
        self.hue = wrap_unit(self.hue + hue_drift(look.color, self.pace) * dt);
    }

    fn advance_phase(&mut self, look: Look, dt: f32) {
        let motion = positive(look.motion);
        self.flow_push *= (-dt / FLOW_RELEASE).exp();
        let rate = motion * (0.07 + self.pace * 0.18 + self.flow_push * 0.45);
        self.phase = (self.phase + dt * rate).rem_euclid(std::f32::consts::TAU);
    }

    fn drift_limbs(&mut self, look: Look, dt: f32) {
        let motion = positive(look.motion);
        if motion < 1.0e-6 {
            return;
        }
        let drive = dt * motion * (0.04 + self.pace * 0.1);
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
        self.spawn(level, true);
        self.spawn(level, false);
    }

    fn spawn(&mut self, level: f32, gas: bool) {
        let cap = if gas { GAS_CAP } else { EJECT_CAP };
        let life = if gas { GAS_LIFE } else { EJECT_LIFE };
        while self.accumulator(gas) >= 1.0 && self.count(gas) < cap {
            self.spend(gas);
            let (position, travel) = self.puff_motion();
            let (cruise, size) = if gas {
                (0.16 + self.rng.unit() * 0.28, 0.09 + self.rng.unit() * 0.07)
            } else {
                (0.7 + self.rng.unit() * 0.9, 0.02 + self.rng.unit() * 0.025)
            };
            let home = gas_color(self.last_frame.centroid, self.hue);
            let complement = self.rng.unit() < 0.4;
            let birth = if complement {
                let turn = wrap_unit(self.hue + 0.5 + self.rng.signed() * 0.08);
                gas_color(self.last_frame.centroid, turn)
            } else {
                home
            };
            self.grains.push(Grain::new(Born {
                position,
                heading: travel,
                speed: cruise * level,
                cruise,
                span: life,
                size,
                gas,
                complement,
                birth,
                home,
            }));
        }
    }

    fn puff_motion(&mut self) -> (Vec3, Vec3) {
        if self.rng.unit() < 0.72 {
            let axis = self.pick_limb();
            let reach = self.arm_len.min(2.2);
            let along = 0.15 + self.rng.unit() * reach * 0.5;
            let side = direction(&mut self.rng).scale(0.04 + self.rng.unit() * self.scale * 0.12);
            let position = self.center.add(axis.scale(along)).add(side);
            let outward =
                axis.scale(0.7).add(side.normalize_or_zero().scale(0.3)).normalize_or_zero();
            let travel = if outward.length() > 0.0 { outward } else { axis };
            (position, travel)
        } else {
            let travel = direction(&mut self.rng);
            let radius = 0.2 + self.rng.unit() * self.scale * 0.35;
            (self.center.add(travel.scale(radius)), travel)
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

fn ease(current: f32, target: f32, dt: f32, tau: f32) -> f32 {
    let blend = 1.0 - (-dt / tau.max(1.0e-3)).exp();
    current + (target - current) * blend
}

fn lerp_vec(current: Vec3, target: Vec3, dt: f32, tau: f32) -> Vec3 {
    let blend = 1.0 - (-dt / tau.max(1.0e-3)).exp();
    current.add(target.sub(current).scale(blend))
}

fn soften_floor(point: Vec3) -> Vec3 {
    Vec3::new(soft_axis(point.x, FLOOR_X), soft_axis(point.y, FLOOR_Y), soft_axis(point.z, FLOOR_Z))
}

fn soft_axis(value: f32, limit: f32) -> f32 {
    let excess = value.abs() - limit;
    if excess <= 0.0 {
        return value;
    }
    (limit + excess * 0.2).copysign(value)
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

/// A complement ages from `birth` toward `home`. `remain` is `1` at birth.
fn settled_color(birth: [f32; 3], home: [f32; 3], remain: f32) -> [f32; 3] {
    let age = 1.0 - remain.clamp(0.0, 1.0);
    let blend = age * age * (3.0 - 2.0 * age);
    [
        birth[0] + (home[0] - birth[0]) * blend,
        birth[1] + (home[1] - birth[1]) * blend,
        birth[2] + (home[2] - birth[2]) * blend,
    ]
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
    complement: bool,
    birth: [f32; 3],
    home: [f32; 3],
}

/// Birth parameters for one puff. Bundled so the constructor stays small.
#[derive(Clone, Copy)]
struct Born {
    position: Vec3,
    heading: Vec3,
    speed: f32,
    cruise: f32,
    span: f32,
    size: f32,
    gas: bool,
    complement: bool,
    birth: [f32; 3],
    home: [f32; 3],
}

impl Grain {
    fn new(born: Born) -> Self {
        let heading = born.heading.normalize_or_zero();
        let heading = if heading.length() > 0.0 { heading } else { Vec3::new(0.0, 1.0, 0.0) };
        Self {
            position: born.position,
            heading,
            speed: born.speed,
            cruise: born.cruise,
            life: born.span,
            span: born.span,
            size: born.size,
            gas: born.gas,
            complement: born.complement,
            birth: born.birth,
            home: born.home,
        }
    }

    fn view(&self, live: [f32; 3]) -> Puff {
        let remain = if self.span > 1.0e-4 { (self.life / self.span).clamp(0.0, 1.0) } else { 0.0 };
        let color =
            if self.complement { settled_color(self.birth, self.home, remain) } else { live };
        Puff { position: self.position, life: remain, gas: self.gas, size: self.size, color }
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
    use super::{FLOOR_X, FLOOR_Y, FLOOR_Z, Look, NebulaSim, settled_color};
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
    fn a_complement_settles_toward_the_color_it_was_born_under() {
        let birth = [0.1, 0.8, 0.9];
        let home = [1.0, 0.4, 0.1];
        let young = color_distance(settled_color(birth, home, 1.0), birth);
        let old = color_distance(settled_color(birth, home, 0.0), home);
        let mid = settled_color(birth, home, 0.5);
        assert!(young < 1.0e-5, "{young}");
        assert!(old < 1.0e-5, "{old}");
        assert!(color_distance(mid, birth) > 0.2, "{mid:?}");
        assert!(color_distance(mid, home) > 0.2, "{mid:?}");
    }

    #[test]
    fn some_particles_are_born_off_the_live_color() {
        let look = Look { particles: 2.0, ..Look::default() };
        let shot = run(&bass(), look, 40);
        let far = shot
            .puffs
            .iter()
            .map(|puff| color_distance(puff.color, shot.shape.color))
            .fold(0.0, f32::max);
        assert!(far > 0.25, "{far}");
    }

    #[test]
    fn an_onset_does_not_snap_the_pose() {
        let look = Look::default();
        let mut sim = NebulaSim::new();
        for _ in 0..10 {
            sim.step(&FeatureFrame::default(), look, 1.0 / 60.0);
        }
        let before = sim.snapshot().shape;
        let onset = FeatureFrame {
            onset: Bands { bass: 1.0, ..Bands::default() },
            ..FeatureFrame::default()
        };
        sim.step(&onset, look, 1.0 / 60.0);
        let after = sim.snapshot().shape;
        let phase = (after.phase - before.phase).abs();
        assert!(phase < 0.05, "{phase}");
        let limbs = (0..3)
            .map(|index| {
                (after.limbs[index].x - before.limbs[index].x).abs()
                    + (after.limbs[index].y - before.limbs[index].y).abs()
                    + (after.limbs[index].z - before.limbs[index].z).abs()
            })
            .sum::<f32>();
        assert!(limbs < 0.35, "{limbs}");
    }

    #[test]
    fn the_smoke_glides_off_center_and_holds_when_motion_stops() {
        let look = Look::default();
        let mut sim = NebulaSim::new();
        for _ in 0..180 {
            sim.step(&bass(), look, 1.0 / 60.0);
        }
        let held = sim.snapshot().shape.center;
        let moved = held.x.abs() + held.y.abs() + held.z.abs();
        assert!(moved > 0.2, "{held:?}");
        for _ in 0..60 {
            sim.step(&bass(), Look { motion: 0.0, ..look }, 1.0 / 60.0);
        }
        let frozen = sim.snapshot().shape.center;
        let delta =
            (frozen.x - held.x).abs() + (frozen.y - held.y).abs() + (frozen.z - held.z).abs();
        assert!(delta < 1.0e-5, "{delta}");
    }

    #[test]
    fn the_glide_stays_on_the_floor() {
        let look = Look { motion: 2.0, ..Look::default() };
        let mut sim = NebulaSim::new();
        for _ in 0..600 {
            sim.step(&bass(), look, 1.0 / 60.0);
        }
        let center = sim.snapshot().shape.center;
        assert!(center.x.abs() < FLOOR_X + 0.05, "{center:?}");
        assert!(center.y.abs() < FLOOR_Y + 0.05, "{center:?}");
        assert!(center.z.abs() < FLOOR_Z + 0.05, "{center:?}");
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
