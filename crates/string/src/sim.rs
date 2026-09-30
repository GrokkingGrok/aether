// SPDX-License-Identifier: GPL-2.0-or-later

//! Steps the filament: break, bridges, shockwaves, pulse, and particles.

use aether_analysis::FeatureFrame;

use crate::bridges::{Bridge, bridges};
use crate::color::strand_color;
use crate::pose::{Sample, camera_eye, separate_lips, shape};
use crate::vec3::{Vec3, floor_index, len_f32, positive};

const GAP_GAIN: f32 = 0.35;
const GAP_RELEASE: f32 = 0.45;
const SPARK_RATE: f32 = 48.0;
const EMBER_RATE: f32 = 12.0;
const SPARK_CAP: usize = 480;
const EMBER_CAP: usize = 160;
const SPARK_LIFE: f32 = 0.35;
const EMBER_LIFE: f32 = 1.6;
const ONSET_FLOOR: f32 = 1.0e-4;
const LOW_SPEED: f32 = 0.8;
const HIGH_SPEED: f32 = 2.2;
const LOW_WIDTH: f32 = 0.06;
const HIGH_WIDTH: f32 = 0.02;

/// Picture knobs that scale the simulation. Glow is a renderer concern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Multiplier on spark and ember emission, and on their speed. `1` is nominal.
    pub particles: f32,
    /// Hue offset in turns. `0` leaves the centroid gradient alone.
    pub color: f32,
    /// Scales the idle drift of the pose, the break site, and the camera. `0` holds still.
    pub motion: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self { particles: 1.0, color: 0.0, motion: 1.0 }
    }
}

/// One shockwave ring in the plane of the string.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wave {
    /// Distance from the origin.
    pub radius: f32,
    /// Current brightness. It follows the onset that spawned the ring.
    pub brightness: f32,
    /// Half-width of the ring. High-frequency rings are tighter.
    pub width: f32,
    /// `true` for a high-frequency ripple, `false` for a low-frequency shockwave.
    pub high: bool,
    /// How fast the radius grows.
    pub speed: f32,
}

/// One spark or ember.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    /// World position.
    pub position: Vec3,
    /// Remaining life, `1` when it is born and `0` when it vanishes.
    pub life: f32,
    /// `true` for a fine air spark, `false` for a heavier bass ember.
    pub spark: bool,
}

/// Everything the renderer needs to draw one frame of the string.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// Filament samples, including the open break.
    pub samples: Vec<Sample>,
    /// How far the break is open. It closes on its own release.
    pub gap: f32,
    /// Where the break sits along the loop, in `0..1`.
    pub break_at: f32,
    /// Strand color after the centroid gradient and the hue offset.
    pub color: [f32; 3],
    /// Position of the traveling pulse along the loop, in `0..1`.
    pub pulse_at: f32,
    /// Strength of the pulse. It follows the mid onset.
    pub pulse: f32,
    /// Temporary links between non-adjacent samples.
    pub bridges: Vec<Bridge>,
    /// Shockwaves and high-frequency ripples.
    pub waves: Vec<Wave>,
    /// Sparks and embers.
    pub particles: Vec<Particle>,
    /// Camera eye for this frame.
    pub eye: Vec3,
}

/// The running string.
#[derive(Debug, Clone)]
pub struct StringSim {
    time: f32,
    gap: f32,
    break_at: f32,
    pulse_u: f32,
    pulse_amp: f32,
    waves: Vec<WaveState>,
    grains: Vec<Grain>,
    spark_acc: f32,
    ember_acc: f32,
    rng: Rng,
    last_frame: FeatureFrame,
    last_look: Look,
}

impl Default for StringSim {
    fn default() -> Self {
        Self::new()
    }
}

impl StringSim {
    /// A still loop at the origin, with no break and no particles.
    #[must_use]
    pub fn new() -> Self {
        Self {
            time: 0.0,
            gap: 0.0,
            break_at: 0.0,
            pulse_u: 0.0,
            pulse_amp: 0.0,
            waves: Vec::new(),
            grains: Vec::new(),
            spark_acc: 0.0,
            ember_acc: 0.0,
            rng: Rng::new(),
            last_frame: FeatureFrame::default(),
            last_look: Look::default(),
        }
    }

    /// Advances the simulation by `dt` seconds.
    ///
    /// A non-finite or negative `dt` is treated as zero. Band values move the
    /// picture in proportion. There is no beat gate: a small onset opens a
    /// small break and a loud one opens a wide one.
    pub fn step(&mut self, frame: &FeatureFrame, look: Look, dt: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.time += dt;
        self.last_frame = *frame;
        self.last_look = look;
        self.drift_break(look.motion, dt);
        self.open_gap(frame, dt);
        self.advance_pulse(frame, dt);
        self.advance_waves(dt);
        self.spawn_waves(frame);
        let formed = shape(self.time, look.motion, frame);
        self.emit(&formed, frame, look, dt);
        self.advance_grains(dt);
    }

    /// The current picture.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let formed = shape(self.time, self.last_look.motion, &self.last_frame);
        let samples = separate_lips(&formed, self.break_at, self.gap);
        let points: Vec<Vec3> = samples.iter().map(|sample| sample.position).collect();
        Snapshot {
            samples,
            gap: self.gap,
            break_at: self.break_at,
            color: strand_color(self.last_frame.centroid, self.last_look.color),
            pulse_at: self.pulse_u,
            pulse: self.pulse_amp,
            bridges: bridges(&points, positive(self.last_frame.bands.mid)),
            waves: self.waves.iter().map(WaveState::view).collect(),
            particles: self.grains.iter().map(Grain::view).collect(),
            eye: camera_eye(self.time, self.last_look.motion),
        }
    }

    fn drift_break(&mut self, motion: f32, dt: f32) {
        self.break_at = (self.break_at + dt * motion.max(0.0) * 0.02).rem_euclid(1.0);
    }

    fn open_gap(&mut self, frame: &FeatureFrame, dt: f32) {
        let drive = positive(frame.onset.bass)
            + positive(frame.onset.sub) * 0.55
            + positive(frame.onset.low_mid) * 0.4;
        let opened = self.gap.max(drive * GAP_GAIN);
        self.gap = opened * (-dt / GAP_RELEASE).exp();
    }

    fn advance_pulse(&mut self, frame: &FeatureFrame, dt: f32) {
        let decayed = self.pulse_amp * (-dt / 0.4).exp();
        self.pulse_amp = decayed.max(positive(frame.onset.mid) * 1.1);
        self.pulse_u = (self.pulse_u + dt * 0.65).rem_euclid(1.0);
    }

    fn advance_waves(&mut self, dt: f32) {
        for wave in &mut self.waves {
            wave.radius += wave.speed * dt;
            wave.age += dt;
            let life = if wave.high { 0.35 } else { 1.1 };
            wave.brightness *= (-dt / life).exp();
        }
        self.waves.retain(|wave| wave.brightness > 0.02 && wave.radius < 3.0);
    }

    fn spawn_waves(&mut self, frame: &FeatureFrame) {
        let low = positive(frame.onset.sub) * 0.5
            + positive(frame.onset.bass)
            + positive(frame.onset.low_mid) * 0.55;
        let high = positive(frame.onset.high_mid) + positive(frame.onset.air);
        self.consider_wave(low, false);
        self.consider_wave(high, true);
    }

    fn consider_wave(&mut self, energy: f32, high: bool) {
        if energy <= ONSET_FLOOR {
            return;
        }
        if let Some(existing) =
            self.waves.iter_mut().find(|wave| wave.high == high && wave.age < 0.05)
        {
            existing.brightness = existing.brightness.max(energy);
            return;
        }
        if self.waves.len() >= 12 {
            return;
        }
        let (speed, width) = if high { (HIGH_SPEED, HIGH_WIDTH) } else { (LOW_SPEED, LOW_WIDTH) };
        self.waves.push(WaveState {
            radius: 0.04,
            brightness: energy,
            width,
            high,
            speed,
            age: 0.0,
        });
    }

    fn emit(&mut self, samples: &[Sample], frame: &FeatureFrame, look: Look, dt: f32) {
        if samples.is_empty() {
            return;
        }
        let emit = Emit {
            air: positive(frame.bands.air),
            high_mid: positive(frame.bands.high_mid),
            bass: positive(frame.bands.bass),
            particles: positive(look.particles),
        };
        self.spark_acc = (self.spark_acc
            + emit.air * (1.0 + 0.35 * emit.high_mid) * SPARK_RATE * emit.particles * dt)
            .min(8.0);
        self.ember_acc = (self.ember_acc + emit.bass * EMBER_RATE * emit.particles * dt).min(8.0);
        self.spawn_sparks(samples, emit);
        self.spawn_embers(samples, emit);
    }

    fn spawn_sparks(&mut self, samples: &[Sample], emit: Emit) {
        while self.spark_acc >= 1.0 && self.count_sparks() < SPARK_CAP {
            self.spark_acc -= 1.0;
            let sample = pick_sample(&mut self.rng, samples);
            let wander =
                Vec3::new(self.rng.signed(), self.rng.signed(), self.rng.signed()).scale(0.35);
            let direction =
                sample.binormal.scale(0.65).add(sample.normal).add(wander).normalize_or_zero();
            let speed = (0.9 + self.rng.unit() * 1.6)
                * (0.35 + emit.air + 0.35 * emit.high_mid)
                * emit.particles;
            self.grains.push(Grain::new(sample.position, direction.scale(speed), SPARK_LIFE, true));
        }
    }

    fn spawn_embers(&mut self, samples: &[Sample], emit: Emit) {
        while self.ember_acc >= 1.0 && self.count_embers() < EMBER_CAP {
            self.ember_acc -= 1.0;
            let sample = pick_sample(&mut self.rng, samples);
            let wander = Vec3::new(self.rng.signed() * 0.15, 0.0, self.rng.signed() * 0.15);
            let direction = Vec3::new(0.0, 1.0, 0.0)
                .add(sample.normal.scale(0.25))
                .add(wander)
                .normalize_or_zero();
            let speed = (0.18 + self.rng.unit() * 0.22) * (0.35 + emit.bass) * emit.particles;
            self.grains.push(Grain::new(
                sample.position,
                direction.scale(speed),
                EMBER_LIFE,
                false,
            ));
        }
    }

    fn count_sparks(&self) -> usize {
        self.grains.iter().filter(|grain| grain.spark).count()
    }

    fn count_embers(&self) -> usize {
        self.grains.iter().filter(|grain| !grain.spark).count()
    }

    fn advance_grains(&mut self, dt: f32) {
        self.grains.retain_mut(|grain| {
            grain.position = grain.position.add(grain.velocity.scale(dt));
            grain.life -= dt;
            grain.life > 0.0
        });
    }
}

#[derive(Clone, Copy)]
struct Emit {
    air: f32,
    high_mid: f32,
    bass: f32,
    particles: f32,
}

#[derive(Debug, Clone, Copy)]
struct WaveState {
    radius: f32,
    brightness: f32,
    width: f32,
    high: bool,
    speed: f32,
    age: f32,
}

impl WaveState {
    fn view(&self) -> Wave {
        Wave {
            radius: self.radius,
            brightness: self.brightness,
            width: self.width,
            high: self.high,
            speed: self.speed,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Grain {
    position: Vec3,
    velocity: Vec3,
    life: f32,
    span: f32,
    spark: bool,
}

impl Grain {
    fn new(position: Vec3, velocity: Vec3, span: f32, spark: bool) -> Self {
        Self { position, velocity, life: span, span, spark }
    }

    fn view(&self) -> Particle {
        let life = if self.span > 1.0e-4 { (self.life / self.span).clamp(0.0, 1.0) } else { 0.0 };
        Particle { position: self.position, life, spark: self.spark }
    }
}

#[derive(Debug, Clone, Copy)]
struct Rng(u32);

impl Rng {
    fn new() -> Self {
        Self(0xA3C5_9F17)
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

fn pick_sample(rng: &mut Rng, samples: &[Sample]) -> Sample {
    let index = floor_index(rng.unit() * len_f32(samples.len()));
    samples[index.min(samples.len().saturating_sub(1))]
}

#[cfg(test)]
mod tests {
    use super::{Look, StringSim};
    use aether_analysis::FeatureFrame;

    fn alive(frame: &FeatureFrame, look: Look) -> (usize, usize) {
        let mut sim = StringSim::new();
        for _ in 0..60 {
            sim.step(frame, look, 1.0 / 60.0);
        }
        let snapshot = sim.snapshot();
        let sparks = snapshot.particles.iter().filter(|particle| particle.spark).count();
        let embers = snapshot.particles.iter().filter(|particle| !particle.spark).count();
        (sparks, embers)
    }

    #[test]
    fn a_larger_bass_onset_opens_a_wider_break_that_closes() {
        let mut small = StringSim::new();
        let mut large = StringSim::new();
        let mut quiet_hit = FeatureFrame::default();
        quiet_hit.onset.bass = 0.2;
        let mut hard_hit = FeatureFrame::default();
        hard_hit.onset.bass = 1.0;
        let dt = 1.0 / 60.0;
        small.step(&quiet_hit, Look::default(), dt);
        large.step(&hard_hit, Look::default(), dt);
        let small_gap = small.snapshot().gap;
        let opened = large.snapshot().gap;
        assert!(opened > small_gap, "opened {opened} small {small_gap}");
        for _ in 0..180 {
            large.step(&FeatureFrame::default(), Look::default(), dt);
        }
        let closed = large.snapshot().gap;
        assert!(closed < opened * 0.5, "opened {opened} closed {closed}");
    }

    #[test]
    fn sparks_track_air_and_embers_track_bass() {
        let mut air = FeatureFrame::default();
        air.bands.air = 1.0;
        let mut bass = FeatureFrame::default();
        bass.bands.bass = 1.0;
        let (air_sparks, air_embers) = alive(&air, Look::default());
        let (bass_sparks, bass_embers) = alive(&bass, Look::default());
        assert!(air_sparks > 0, "{air_sparks}");
        assert_eq!(air_embers, 0);
        assert_eq!(bass_sparks, 0);
        assert!(bass_embers > 0, "{bass_embers}");

        air.bands.air = 0.25;
        bass.bands.bass = 0.25;
        let (fewer_sparks, _) = alive(&air, Look::default());
        let (_, fewer_embers) = alive(&bass, Look::default());
        assert!(air_sparks > fewer_sparks, "{air_sparks} vs {fewer_sparks}");
        assert!(bass_embers > fewer_embers, "{bass_embers} vs {fewer_embers}");
    }

    #[test]
    fn a_zero_particle_slider_emits_nothing() {
        let mut loud = FeatureFrame::default();
        loud.bands.air = 1.0;
        loud.bands.bass = 1.0;
        loud.bands.high_mid = 1.0;
        let look = Look { particles: 0.0, ..Look::default() };
        let (sparks, embers) = alive(&loud, look);
        assert_eq!(sparks, 0);
        assert_eq!(embers, 0);
    }
}
