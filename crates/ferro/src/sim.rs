// SPDX-License-Identifier: GPL-2.0-or-later

//! Drops of ferrofluid held together by cohesion and moved by an imaginary
//! field.
//!
//! Every drop is a sphere the renderer melts into its neighbors. Drops that
//! touch are one glob. Cohesion pulls nearby drops to a rest spacing and lets
//! go past a reach, so a glob that is pulled hard enough necks and tears.
//!
//! The field has a core at the middle and three poles that orbit it. The core
//! pulls harder as the music gets louder. The poles are fed by the low, mid,
//! and high bands and stretch the glob toward themselves. Mids also swirl the
//! fluid around the core. An accented low-end hit reverses the core for a
//! moment and throws the glob apart into several pieces, and each piece gets
//! its own shift of hue. The pieces bounce off the walls of the view and off
//! each other when they meet fast, then the core draws them back and they
//! join. Joined drops blend their hues over a couple of seconds.

use aether_analysis::{FeatureFrame, NOMINAL_LOUDNESS};

use crate::color::{lab_from_hue, mean_hue, mix_hue};
use crate::vec3::Vec3;

/// Drops the renderer has room for.
pub const MAX_DROPS: usize = 56;

/// Rest distance of the eye from the origin.
pub const CAMERA_DISTANCE: f32 = 4.6;

/// Drops at the nominal Particles setting.
const BASE_DROPS: f32 = 28.0;
/// Drop radius at the nominal Size setting.
const DROP_RADIUS: f32 = 0.36;
/// Rest spacing, as a share of the two radii.
const REST: f32 = 0.6;
/// Cohesion lets go past this share of the two radii.
const REACH: f32 = 1.45;
/// Drops closer than this share of the two radii are one glob.
const LINK: f32 = 1.12;
/// Pressure inside the rest spacing.
const STIFF: f32 = 46.0;
/// Peak cohesion between the rest spacing and the reach.
const COHESION: f32 = 7.5;
/// Velocity sharing between neighbors.
const VISCOSITY: f32 = 1.6;
/// Velocity lost per second to the medium.
const DRAG: f32 = 0.7;
/// Spring of the core magnet at nominal loudness.
const CORE: f32 = 1.9;
/// Pull of one pole at a band energy of `1`.
const POLE: f32 = 3.4;
/// Tangential pull of the mids around the core.
const SWIRL: f32 = 1.5;
/// How hard a beat pushes a glob outward from its center.
const THROB: f32 = 4.0;
/// Launch speed of a full-strength tear.
const BURST_SPEED: f32 = 2.7;
/// Smallest onset that can tear the glob.
const BURST_FLOOR: f32 = 0.16;
/// Seconds before the glob can tear again.
const BURST_REST: f32 = 0.45;
/// Two globs that meet faster than this bounce instead of joining.
const BOUNCE_SPEED: f32 = 1.1;
/// Share of the closing speed a bounce keeps.
const RESTITUTION: f32 = 0.55;
/// Seconds for joined drops to share their hue.
const MIX_SECS: f32 = 2.2;
/// Longest integration step, in seconds.
const SUBSTEP: f32 = 1.0 / 120.0;
/// Half the visible height at the origin, in world units.
const VIEW_HALF: f32 = 2.14;

/// Picture knobs for the ferrofluid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// How much fluid. `1` is 28 drops, `2` is 56. `0` clears it.
    pub particles: f32,
    /// Hue drift in turns per second at full travel. `0` keeps each glob's
    /// hue, and only joins and tears change it.
    pub color: f32,
    /// Speed of the whole fluid. `0` freezes the drops and their colors.
    pub motion: f32,
    /// Drop size, `0..=2`. `1` is nominal.
    pub size: f32,
    /// Changes how the glob tears.
    pub seed: u32,
}

impl Default for Look {
    fn default() -> Self {
        Self { particles: 1.0, color: 0.0, motion: 1.0, size: 1.0, seed: 1 }
    }
}

/// One drop the renderer melts into the surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drop {
    /// Center of the sphere.
    pub position: Vec3,
    /// Radius of the sphere.
    pub radius: f32,
    /// `OKLab` color before the relief tint.
    pub color: [f32; 3],
    /// Center of mass of the glob this drop belongs to.
    pub center: Vec3,
    /// Equivalent radius of that glob. The relief tint is measured in it.
    pub reach: f32,
}

/// One pole of the imaginary field.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pole {
    /// Where the pole sits.
    pub position: Vec3,
    /// How hard it pulls, after easing. `0` is off.
    pub strength: f32,
}

/// The spikes the field raises on the surface.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Spikes {
    /// Spike height as a share of the glob's reach.
    pub height: f32,
    /// Spikes per radian on a glob of nominal size.
    pub density: f32,
    /// Fast tremor of the spike tips, from the highs.
    pub shimmer: f32,
    /// Slow turn of the spike lattice, in radians.
    pub phase: f32,
}

/// Everything the renderer needs for one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The fluid. Empty when the Particles slider is `0`.
    pub drops: Vec<Drop>,
    /// The three orbiting poles: low, mid, and high bands.
    pub poles: [Pole; 3],
    /// The spike field.
    pub spikes: Spikes,
    /// Eye position. The lens looks at the origin.
    pub eye: Vec3,
    /// Smooth-union width. Drops closer than this melt together.
    pub blend: f32,
    /// Hue turn per unit of relief, in radians.
    pub spread: f32,
    /// Unit direction of the field. Globs stretch and spikes stand along it.
    pub axis: Vec3,
    /// How far the field draws each glob out along `axis`. `0` leaves it
    /// round, `1` makes it twice as long and keeps its volume.
    pub stretch: f32,
    /// Glow of the spike tips, from the highs and the beat.
    pub sparkle: f32,
    /// Seconds of fluid time. Motion `0` stops it.
    pub time: f32,
}

#[derive(Debug, Clone, Copy)]
struct Mote {
    position: Vec3,
    velocity: Vec3,
    /// Radius at the nominal Size setting.
    base: f32,
    hue: f32,
    /// Eases from `0` to `1` when a drop appears and back when it leaves.
    presence: f32,
    /// Index into the glob list from the last labeling.
    glob: usize,
    /// Which piece of the last tear this drop flew with.
    piece: usize,
}

#[derive(Debug, Clone, Copy, Default)]
struct Glob {
    center: Vec3,
    reach: f32,
    members: usize,
}

/// Music envelopes the field reads.
#[derive(Debug, Clone, Copy, Default)]
struct Ear {
    loud: f32,
    low: f32,
    mid: f32,
    high: f32,
    centroid: f32,
    /// Decaying peak of the low-end onsets.
    surge: f32,
    /// Running average of the low-end onsets. A tear needs to stand out from it.
    habit: f32,
}

/// The running ferrofluid.
#[derive(Debug, Clone)]
pub struct FerroSim {
    motes: Vec<Mote>,
    globs: Vec<Glob>,
    ear: Ear,
    spikes: Spikes,
    poles: [Pole; 3],
    axis: Vec3,
    stretch: f32,
    aspect: f32,
    scale: f32,
    time: f32,
    orbit: f32,
    /// `1` right after a tear, while the core pushes instead of pulls.
    reversal: f32,
    /// `1` right after a tear, while pieces of it barely hold each other.
    loosen: f32,
    cooldown: f32,
    tears: u32,
    color: f32,
    seed: u32,
}

impl Default for FerroSim {
    fn default() -> Self {
        Self::new()
    }
}

impl FerroSim {
    /// One calm glob at the center.
    #[must_use]
    pub fn new() -> Self {
        let mut sim = Self {
            motes: Vec::new(),
            globs: Vec::new(),
            ear: Ear::default(),
            spikes: Spikes { height: 0.06, density: 16.0, shimmer: 0.0, phase: 0.0 },
            poles: [Pole::default(); 3],
            axis: Vec3::new(1.0, 0.0, 0.0),
            stretch: 0.0,
            aspect: 16.0 / 9.0,
            scale: 1.0,
            time: 0.0,
            orbit: 0.0,
            reversal: 0.0,
            loosen: 0.0,
            cooldown: 0.0,
            tears: 0,
            color: 0.0,
            seed: 1,
        };
        sim.restart();
        sim
    }

    /// Gathers the fluid back into one calm glob.
    ///
    /// Selecting the effect calls this so it starts whole.
    pub fn restart(&mut self) {
        let count = if self.motes.is_empty() { drop_count(1.0) } else { self.motes.len() };
        let palette = unit_from(self.seed, 11);
        self.motes = (0..count).map(|index| packed(index, count, self.scale, palette)).collect();
        self.ear = Ear::default();
        self.reversal = 0.0;
        self.loosen = 0.0;
        self.cooldown = BURST_REST;
        self.label();
    }

    /// Advances the fluid by `dt` seconds. `aspect` is width over height.
    pub fn step(&mut self, frame: &FeatureFrame, look: Look, dt: f32, aspect: f32) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        self.aspect = if aspect.is_finite() { aspect.clamp(0.25, 8.0) } else { 16.0 / 9.0 };
        self.color = if look.color.is_finite() { look.color.clamp(0.0, 1.0) } else { 0.0 };
        self.seed = look.seed;
        let count = drop_count(look.particles);
        if count == 0 {
            self.motes.clear();
            self.globs.clear();
            return;
        }
        let fluid = dt * positive(look.motion).min(4.0);
        let size = size_scale(look.size);
        if fluid < 1.0e-6 {
            self.refit_now(count, size);
            self.label();
            return;
        }
        self.scale += (size - self.scale) * ease(fluid, 0.4);
        self.refit(count, fluid);
        self.time += fluid;
        self.listen(frame, fluid);
        self.aim_poles(fluid);
        let substeps = substeps(fluid);
        let step = fluid / f32_usize(substeps);
        for _ in 0..substeps {
            self.integrate(step);
        }
        self.label();
        self.paint(fluid);
    }

    /// The current picture.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let drops = self
            .motes
            .iter()
            .map(|mote| {
                let glob = self.globs.get(mote.glob).copied().unwrap_or_default();
                Drop {
                    position: mote.position,
                    radius: self.radius_of(mote),
                    color: lab_from_hue(mote.hue),
                    center: glob.center,
                    reach: glob.reach.max(self.radius_of(mote)),
                }
            })
            .collect();
        let loud = self.ear.loud;
        Snapshot {
            drops,
            poles: self.poles,
            spikes: self.spikes,
            eye: camera_eye(self.time),
            blend: DROP_RADIUS * self.scale * 0.8,
            spread: 1.9 + loud * 1.3,
            axis: self.axis,
            stretch: self.stretch,
            sparkle: (self.ear.high * 0.6 + self.ear.surge * 0.5).min(1.6),
            time: self.time,
        }
    }

    fn radius_of(&self, mote: &Mote) -> f32 {
        let swell = 1.0 + self.ear.surge.min(1.5) * 0.05 + self.ear.low.min(1.5) * 0.04;
        mote.base * self.scale * mote.presence * swell
    }

    /// Adds and removes drops at once. Used while motion is `0`.
    fn refit_now(&mut self, count: usize, size: f32) {
        self.scale = size;
        self.motes.truncate(count);
        while self.motes.len() < count {
            let mote = self.spawn();
            self.motes.push(Mote { presence: 1.0, ..mote });
        }
    }

    /// New drops grow inside the largest glob. Extra drops shrink, then leave.
    fn refit(&mut self, count: usize, dt: f32) {
        while self.motes.len() < count {
            let mote = self.spawn();
            self.motes.push(mote);
        }
        let grow = ease(dt, 0.35);
        for (index, mote) in self.motes.iter_mut().enumerate() {
            let goal = if index < count { 1.0 } else { 0.0 };
            mote.presence += (goal - mote.presence) * grow;
        }
        let mut index = self.motes.len();
        while index > count {
            index -= 1;
            if self.motes[index].presence < 0.05 {
                self.motes.remove(index);
            }
        }
    }

    fn spawn(&self) -> Mote {
        let index = self.motes.len();
        let salt = u32_from(index).wrapping_add(self.tears.wrapping_mul(131));
        let host = self
            .globs
            .iter()
            .enumerate()
            .max_by_key(|(_, glob)| glob.members)
            .map(|(slot, glob)| (slot, *glob));
        let (glob, center, reach) =
            host.map_or((0, Vec3::default(), 0.3), |(slot, glob)| (slot, glob.center, glob.reach));
        let hue = self
            .motes
            .iter()
            .find(|mote| mote.glob == glob)
            .map_or_else(|| unit_from(self.seed, 11), |mote| mote.hue);
        Mote {
            position: center.add(sphere_point(salt, self.seed).scale(reach * 0.4)),
            velocity: Vec3::default(),
            base: drop_base(index),
            hue,
            presence: 0.0,
            glob,
            piece: 0,
        }
    }

    fn listen(&mut self, frame: &FeatureFrame, dt: f32) {
        let bands = &frame.bands;
        let volume = positive(frame.loudness);
        let loud = volume / (volume + NOMINAL_LOUDNESS);
        let low = positive(bands.sub) * 0.8 + positive(bands.bass) + positive(bands.low_mid) * 0.3;
        let mid = positive(bands.low_mid) * 0.4 + positive(bands.mid);
        let high = positive(bands.high_mid) * 0.6 + positive(bands.air);
        let ear = &mut self.ear;
        ear.loud += (loud - ear.loud) * ease(dt, if loud > ear.loud { 0.08 } else { 0.6 });
        ear.low += (low - ear.low) * ease(dt, 0.06);
        ear.mid += (mid - ear.mid) * ease(dt, 0.2);
        ear.high += (high - ear.high) * ease(dt, 0.05);
        ear.centroid += (positive(frame.centroid) - ear.centroid) * ease(dt, 1.0);
        let onset = &frame.onset;
        let hit = positive(onset.sub) * 0.9 + positive(onset.bass) + positive(onset.low_mid) * 0.35;
        ear.surge = (ear.surge * (-dt / 0.3).exp()).max(hit);
        ear.habit += (hit - ear.habit) * ease(dt, 2.5);
        let bar = (ear.habit * 2.4).max(BURST_FLOOR);
        self.cooldown -= dt;
        self.reversal *= (-dt / 0.22).exp();
        self.loosen *= (-dt / 0.3).exp();
        if hit > bar && self.cooldown <= 0.0 {
            self.tear((hit / bar).min(3.0));
            self.cooldown = BURST_REST;
        }
        let ear = self.ear;
        let height = (0.07 + ear.loud * 0.28 + ear.low.min(1.5) * 0.12 + ear.surge.min(1.5) * 0.14)
            .clamp(0.0, 0.55);
        let rise = if height > self.spikes.height { 0.05 } else { 0.35 };
        self.spikes.height += (height - self.spikes.height) * ease(dt, rise);
        let density = 15.0 + ear.centroid * 6.0 + ear.high.min(1.5) * 3.0;
        self.spikes.density += (density - self.spikes.density) * ease(dt, 1.2);
        self.spikes.shimmer = ear.high.min(1.5);
        self.spikes.phase += dt * (0.12 + ear.mid.min(1.5) * 0.5);
    }

    fn aim_poles(&mut self, dt: f32) {
        let ear = self.ear;
        self.orbit += dt * (0.18 + ear.mid.min(1.5) * 0.55);
        let span = (VIEW_HALF * self.aspect * 0.55).clamp(0.9, 2.2);
        let strengths = [ear.low, ear.mid, ear.high];
        for (index, pole) in self.poles.iter_mut().enumerate() {
            let offset = f32_usize(index) * std::f32::consts::TAU / 3.0;
            let angle = self.orbit + offset;
            let rise = (self.orbit * 0.7 + offset * 1.3).sin() * 0.7;
            pole.position = Vec3::new(angle.cos() * span, rise, angle.sin() * 0.9);
            let goal = strengths[index].min(2.0);
            pole.strength += (goal - pole.strength) * ease(dt, 0.12);
        }
        let turn = self.orbit * 0.45;
        self.axis = Vec3::new(turn.cos(), 0.35 + turn.sin() * 0.55, (turn * 0.7).sin() * 0.3)
            .normalize_or_zero();
        let goal = (0.05 + ear.loud * 0.2 + ear.low.min(1.5) * 0.12 + ear.surge.min(1.5) * 0.35)
            .min(0.8)
            * (1.0 - self.reversal);
        let rise = if goal > self.stretch { 0.08 } else { 0.5 };
        self.stretch += (goal - self.stretch) * ease(dt, rise);
    }

    /// Reverses the core for a moment and throws the large globs apart.
    fn tear(&mut self, strength: f32) {
        self.tears = self.tears.wrapping_add(1);
        let salt = self.seed.wrapping_mul(7919).wrapping_add(self.tears.wrapping_mul(104_729));
        let pieces = usize_from_f32((2.0 + strength * 2.2).round()).clamp(2, 7);
        let directions: Vec<Vec3> = (0..pieces)
            .map(|piece| {
                let point = sphere_point(u32_from(piece), salt);
                Vec3::new(point.x, point.y * 0.75, point.z * 0.8).normalize_or_zero()
            })
            .collect();
        let shifts: Vec<f32> = (0..pieces)
            .map(|piece| (unit_from(u32_from(piece), salt ^ 0x5bd1) - 0.5) * 0.55)
            .collect();
        let launch = BURST_SPEED * strength.powf(0.6).min(2.2);
        let hue_kick = strength.min(1.5) / 1.5;
        let globs = self.globs.clone();
        for (index, mote) in self.motes.iter_mut().enumerate() {
            let glob = globs.get(mote.glob).copied().unwrap_or_default();
            let jitter = sphere_point(u32_from(index), salt ^ 0x2f).scale(0.35);
            let outward = mote.position.sub(glob.center).normalize_or_zero().add(jitter);
            if glob.members < 3 {
                mote.velocity = mote.velocity.add(outward.normalize_or_zero().scale(launch * 0.5));
                mote.piece = 0;
                continue;
            }
            let piece = nearest(&directions, outward);
            let pace = 0.75 + 0.5 * unit_from(u32_from(piece), salt ^ 0x77);
            let throw = directions[piece].scale(launch * pace).add(outward.scale(launch * 0.25));
            mote.velocity = mote.velocity.add(throw);
            mote.hue = (mote.hue + shifts[piece] * hue_kick).rem_euclid(1.0);
            mote.piece = piece + 1;
        }
        self.reversal = strength.min(1.0);
        self.loosen = (0.4 + strength * 0.3).min(1.0);
    }

    fn integrate(&mut self, dt: f32) {
        let count = self.motes.len();
        let mut accel = vec![Vec3::default(); count];
        let mut kicks = vec![Vec3::default(); count];
        let radii: Vec<f32> = self.motes.iter().map(|mote| self.radius_of(mote)).collect();
        for left in 0..count {
            for right in (left + 1)..count {
                let a = &self.motes[left];
                let b = &self.motes[right];
                let delta = b.position.sub(a.position);
                let dist = delta.length();
                let span = radii[left] + radii[right];
                let reach = span * REACH;
                if dist >= reach || dist < 1.0e-5 || span < 1.0e-4 {
                    continue;
                }
                let dir = delta.scale(1.0 / dist);
                let hold = if a.piece == b.piece { 1.0 } else { 1.0 - self.loosen * 0.95 };
                let force = pair_force(dist, span, hold);
                let closing = b.velocity.sub(a.velocity);
                let share = closing.scale(VISCOSITY * hold * (1.0 - dist / reach));
                accel[left] = accel[left].add(dir.scale(force)).add(share);
                accel[right] = accel[right].sub(dir.scale(force)).sub(share);
                let approach = closing.dot(dir);
                if a.glob != b.glob && dist < span * 0.95 && approach < -BOUNCE_SPEED {
                    let impulse = dir.scale(-approach * (1.0 + RESTITUTION) * 0.5);
                    kicks[left] = kicks[left].sub(impulse);
                    kicks[right] = kicks[right].add(impulse);
                }
            }
        }
        let field = self.field_strength();
        let globs = self.globs.clone();
        let wall = self.wall();
        let damp = (-DRAG * dt).exp();
        for (index, mote) in self.motes.iter_mut().enumerate() {
            let glob = globs.get(mote.glob).copied().unwrap_or_default();
            let pull = field_accel(mote.position, glob, &self.poles, field);
            let velocity = mote.velocity.add(kicks[index]).add(accel[index].add(pull).scale(dt));
            mote.velocity = velocity.scale(damp);
            mote.position = mote.position.add(mote.velocity.scale(dt));
            bounce(mote, radii[index], wall);
        }
    }

    fn field_strength(&self) -> Field {
        let ear = self.ear;
        Field {
            core: CORE * (0.55 + ear.loud * 0.9) * (1.0 - 2.4 * self.reversal),
            swirl: SWIRL * ear.mid.min(1.6),
            throb: THROB * ear.surge.min(1.5) * (1.0 - self.reversal),
        }
    }

    fn wall(&self) -> Vec3 {
        let wide = (VIEW_HALF * self.aspect - 0.55).clamp(1.0, 3.3);
        Vec3::new(wide, VIEW_HALF - 0.5, 1.25)
    }

    /// Groups touching drops into globs and finds each glob's center of mass.
    fn label(&mut self) {
        let count = self.motes.len();
        let mut roots: Vec<usize> = (0..count).collect();
        for left in 0..count {
            for right in (left + 1)..count {
                let span = self.radius_of(&self.motes[left]) + self.radius_of(&self.motes[right]);
                let dist = self.motes[left].position.sub(self.motes[right].position).length();
                if dist < span * LINK {
                    join(&mut roots, left, right);
                }
            }
        }
        let mut slots = vec![usize::MAX; count];
        let mut sums: Vec<(Vec3, f32, usize)> = Vec::new();
        for index in 0..count {
            let root = find(&mut roots, index);
            if slots[root] == usize::MAX {
                slots[root] = sums.len();
                sums.push((Vec3::default(), 0.0, 0));
            }
            let slot = slots[root];
            let radius = self.radius_of(&self.motes[index]);
            let volume = radius * radius * radius;
            let sum = &mut sums[slot];
            sum.0 = sum.0.add(self.motes[index].position.scale(volume));
            sum.1 += volume;
            sum.2 += 1;
            self.motes[index].glob = slot;
        }
        self.globs = sums
            .into_iter()
            .map(|(weighted, volume, members)| Glob {
                center: if volume > 0.0 { weighted.scale(1.0 / volume) } else { weighted },
                reach: volume.cbrt() * 1.05,
                members,
            })
            .collect();
    }

    /// Joined drops share a hue. The Color slider drifts every hue.
    fn paint(&mut self, dt: f32) {
        let mut samples: Vec<Vec<(f32, f32)>> = vec![Vec::new(); self.globs.len()];
        for mote in &self.motes {
            if let Some(list) = samples.get_mut(mote.glob) {
                let volume = mote.base * mote.base * mote.base * mote.presence;
                list.push((mote.hue, volume));
            }
        }
        let means: Vec<Option<f32>> = samples.iter().map(|list| mean_hue(list)).collect();
        let blend = ease(dt, MIX_SECS);
        let drift = dt * self.color * (0.04 + self.ear.centroid * 0.12);
        for mote in &mut self.motes {
            if let Some(Some(mean)) = means.get(mote.glob) {
                mote.hue = mix_hue(mote.hue, *mean, blend);
            }
            mote.hue = (mote.hue + drift).rem_euclid(1.0);
        }
    }
}

#[derive(Clone, Copy)]
struct Field {
    core: f32,
    swirl: f32,
    throb: f32,
}

/// Pressure inside the rest spacing, cohesion out to the reach, then nothing.
/// Positive pulls the pair together. `hold` scales the cohesion only.
fn pair_force(dist: f32, span: f32, hold: f32) -> f32 {
    let rest = span * REST;
    if dist < rest {
        return -STIFF * (rest - dist) / span;
    }
    let reach = span * REACH;
    let x = ((dist - rest) / (reach - rest)).clamp(0.0, 1.0);
    COHESION * hold * x * (1.0 - x) * (1.0 - x) * 6.75
}

fn field_accel(position: Vec3, glob: Glob, poles: &[Pole; 3], field: Field) -> Vec3 {
    let mut accel = position.scale(-field.core);
    let around = Vec3::new(0.0, 1.0, 0.0).cross(position);
    accel = accel.add(around.scale(field.swirl));
    for pole in poles {
        let delta = pole.position.sub(position);
        let dist = delta.length();
        let falloff = 1.0 / (1.0 + dist * dist * 1.5);
        accel = accel.add(delta.normalize_or_zero().scale(POLE * pole.strength * falloff));
    }
    let outward = position.sub(glob.center);
    let reach = glob.reach.max(0.05);
    accel.add(outward.normalize_or_zero().scale(field.throb * (outward.length() / reach).min(1.5)))
}

/// Keeps a drop inside the ellipsoid `wall` and bounces it off the inside.
fn bounce(mote: &mut Mote, radius: f32, wall: Vec3) {
    let axes = Vec3::new(
        (wall.x - radius).max(0.2),
        (wall.y - radius).max(0.2),
        (wall.z - radius).max(0.2),
    );
    let p = mote.position;
    let scaled = Vec3::new(p.x / axes.x, p.y / axes.y, p.z / axes.z);
    let reach = scaled.length();
    if reach <= 1.0 {
        return;
    }
    mote.position = p.scale(1.0 / reach);
    let normal =
        Vec3::new(p.x / (axes.x * axes.x), p.y / (axes.y * axes.y), p.z / (axes.z * axes.z))
            .normalize_or_zero();
    let outward = mote.velocity.dot(normal);
    if outward > 0.0 {
        mote.velocity = mote.velocity.sub(normal.scale(outward * 1.7));
    }
}

/// Eye position for a slow sway in front of the fluid.
///
/// `time` is fluid time, so a frozen fluid keeps the same eye.
#[must_use]
pub fn camera_eye(time: f32) -> Vec3 {
    let yaw = (time * 0.045).sin() * 0.38;
    let elevation = 0.16 + (time * 0.031).sin() * 0.06;
    let horizontal = CAMERA_DISTANCE * elevation.cos();
    Vec3::new(yaw.sin() * horizontal, CAMERA_DISTANCE * elevation.sin(), yaw.cos() * horizontal)
}

/// A drop of a ball packed at the center.
fn packed(index: usize, count: usize, scale: f32, palette: f32) -> Mote {
    let base = drop_base(index);
    let ball = DROP_RADIUS * scale * f32_usize(count).cbrt() * 0.62;
    let depth = ((f32_usize(index) + 0.5) / f32_usize(count.max(1))).cbrt();
    let dir = fibonacci(index, count);
    Mote {
        position: dir.scale(ball * depth),
        velocity: Vec3::default(),
        base,
        hue: (palette + dir.x * 0.08 + dir.y * 0.05).rem_euclid(1.0),
        presence: 1.0,
        glob: 0,
        piece: 0,
    }
}

fn drop_base(index: usize) -> f32 {
    DROP_RADIUS * (0.78 + 0.44 * unit_from(u32_from(index), 29))
}

fn fibonacci(index: usize, count: usize) -> Vec3 {
    let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
    let n = f32_usize(count.max(1));
    let i = f32_usize(index);
    let y = 1.0 - 2.0 * (i + 0.5) / n;
    let ring = (1.0 - y * y).max(0.0).sqrt();
    let angle = golden * i;
    Vec3::new(angle.cos() * ring, y, angle.sin() * ring)
}

fn sphere_point(bits: u32, salt: u32) -> Vec3 {
    let along = unit_from(bits, salt) * std::f32::consts::TAU;
    let height = unit_from(bits, salt.wrapping_add(3)) * 2.0 - 1.0;
    let ring = (1.0 - height * height).max(0.0).sqrt();
    Vec3::new(along.cos() * ring, height, along.sin() * ring)
}

fn nearest(directions: &[Vec3], toward: Vec3) -> usize {
    let mut best = 0;
    let mut score = f32::MIN;
    for (index, dir) in directions.iter().enumerate() {
        let here = dir.dot(toward);
        if here > score {
            score = here;
            best = index;
        }
    }
    best
}

fn find(roots: &mut [usize], index: usize) -> usize {
    let mut root = index;
    while roots[root] != root {
        root = roots[root];
    }
    let mut walk = index;
    while roots[walk] != root {
        let next = roots[walk];
        roots[walk] = root;
        walk = next;
    }
    root
}

fn join(roots: &mut [usize], left: usize, right: usize) {
    let a = find(roots, left);
    let b = find(roots, right);
    if a != b {
        roots[a.max(b)] = a.min(b);
    }
}

fn substeps(dt: f32) -> usize {
    usize_from_f32((dt / SUBSTEP).ceil()).clamp(1, 12)
}

fn ease(dt: f32, tau: f32) -> f32 {
    1.0 - (-dt / tau.max(1.0e-4)).exp()
}

fn size_scale(size: f32) -> f32 {
    let size = if size.is_finite() { size.clamp(0.0, 2.0) } else { 1.0 };
    0.55 + 0.45 * size
}

fn drop_count(particles: f32) -> usize {
    let scaled = if particles.is_finite() { particles.clamp(0.0, 2.0) } else { 0.0 };
    let rounded = (scaled * BASE_DROPS).round();
    if rounded < 0.5 { 0 } else { usize_from_f32(rounded).min(MAX_DROPS) }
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
    use super::{FerroSim, Look, Vec3};
    use aether_analysis::{Bands, FeatureFrame};

    const DT: f32 = 1.0 / 60.0;
    const ASPECT: f32 = 16.0 / 9.0;

    fn quiet() -> FeatureFrame {
        FeatureFrame::default()
    }

    fn steady() -> FeatureFrame {
        FeatureFrame {
            bands: Bands { sub: 0.4, bass: 0.6, low_mid: 0.3, mid: 0.4, high_mid: 0.2, air: 0.1 },
            loudness: 0.03,
            centroid: 0.3,
            ..FeatureFrame::default()
        }
    }

    fn hit() -> FeatureFrame {
        FeatureFrame { onset: Bands { sub: 0.8, bass: 1.0, ..Bands::default() }, ..steady() }
    }

    fn run(sim: &mut FerroSim, frame: &FeatureFrame, look: Look, steps: usize) {
        for _ in 0..steps {
            sim.step(frame, look, DT, ASPECT);
        }
    }

    fn big_globs(sim: &FerroSim) -> usize {
        sim.globs.iter().filter(|glob| glob.members >= 2).count()
    }

    #[test]
    fn it_starts_as_one_glob() {
        let mut sim = FerroSim::new();
        run(&mut sim, &quiet(), Look::default(), 60);
        assert_eq!(sim.globs.len(), 1, "{}", sim.globs.len());
        assert_eq!(sim.snapshot().drops.len(), 28);
    }

    #[test]
    fn an_accented_hit_tears_the_glob_and_silence_rejoins_it() {
        let mut sim = FerroSim::new();
        let look = Look::default();
        run(&mut sim, &steady(), look, 120);
        sim.step(&hit(), look, DT, ASPECT);
        run(&mut sim, &steady(), look, 30);
        assert!(big_globs(&sim) >= 2, "pieces {}", sim.globs.len());
        run(&mut sim, &quiet(), look, 60 * 12);
        assert!(sim.globs.len() <= 2, "still apart {}", sim.globs.len());
    }

    #[test]
    fn pieces_take_different_hues_and_mix_when_they_join() {
        let mut sim = FerroSim::new();
        let look = Look::default();
        run(&mut sim, &quiet(), look, 200);
        let before = spread(&sim);
        sim.step(&hit(), look, DT, ASPECT);
        run(&mut sim, &quiet(), look, 20);
        let torn = spread(&sim);
        assert!(torn > before + 0.05, "torn {torn} before {before}");
        run(&mut sim, &quiet(), look, 60 * 14);
        let joined = spread(&sim);
        assert!(joined < torn * 0.5, "joined {joined} torn {torn}");
    }

    fn spread(sim: &FerroSim) -> f32 {
        let first = sim.motes[0].hue;
        sim.motes
            .iter()
            .map(|mote| {
                let delta = (mote.hue - first).abs().rem_euclid(1.0);
                delta.min(1.0 - delta)
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_soft_beat_only_wobbles() {
        let mut sim = FerroSim::new();
        let look = Look::default();
        let tick = FeatureFrame { onset: Bands { bass: 0.05, ..Bands::default() }, ..steady() };
        for _ in 0..240 {
            sim.step(&tick, look, DT, ASPECT);
        }
        assert_eq!(big_globs(&sim), 1, "globs {}", sim.globs.len());
    }

    #[test]
    fn motion_zero_freezes_the_fluid_and_its_colors() {
        let mut sim = FerroSim::new();
        run(&mut sim, &steady(), Look::default(), 30);
        let before: Vec<(Vec3, f32)> =
            sim.motes.iter().map(|mote| (mote.position, mote.hue)).collect();
        let frozen = Look { motion: 0.0, color: 1.0, ..Look::default() };
        run(&mut sim, &hit(), frozen, 30);
        for ((position, hue), mote) in before.iter().zip(&sim.motes) {
            assert!(position.sub(mote.position).length() < 1.0e-6);
            assert!((hue - mote.hue).abs() < 1.0e-6);
        }
    }

    #[test]
    fn particles_set_the_amount_of_fluid() {
        let mut sim = FerroSim::new();
        run(&mut sim, &quiet(), Look { particles: 0.0, ..Look::default() }, 2);
        assert!(sim.snapshot().drops.is_empty());
        run(&mut sim, &quiet(), Look { particles: 2.0, ..Look::default() }, 120);
        assert_eq!(sim.snapshot().drops.len(), super::MAX_DROPS);
        run(&mut sim, &quiet(), Look { particles: 0.5, ..Look::default() }, 120);
        assert_eq!(sim.snapshot().drops.len(), 14);
    }

    #[test]
    fn the_fluid_stays_in_view() {
        let mut sim = FerroSim::new();
        let look = Look::default();
        for step in 0..900 {
            let frame = if step % 40 == 0 { hit() } else { steady() };
            sim.step(&frame, look, DT, ASPECT);
            let wall = sim.wall();
            for mote in &sim.motes {
                let p = mote.position;
                let e = (p.x / wall.x).powi(2) + (p.y / wall.y).powi(2) + (p.z / wall.z).powi(2);
                assert!(e <= 1.0 + 1.0e-3, "escaped {p:?}");
                assert!(mote.velocity.length().is_finite());
            }
        }
    }

    #[test]
    fn louder_music_raises_taller_spikes() {
        let mut calm = FerroSim::new();
        let mut loud = FerroSim::new();
        let look = Look::default();
        run(&mut calm, &quiet(), look, 90);
        let blast = FeatureFrame { loudness: 0.12, ..steady() };
        run(&mut loud, &blast, look, 90);
        let low = calm.snapshot().spikes.height;
        let high = loud.snapshot().spikes.height;
        assert!(high > low + 0.1, "loud {high} calm {low}");
    }

    #[test]
    fn a_glob_center_is_its_center_of_mass() {
        let mut sim = FerroSim::new();
        run(&mut sim, &quiet(), Look::default(), 30);
        let shot = sim.snapshot();
        let mut sum = Vec3::default();
        let mut volume = 0.0;
        for drop in &shot.drops {
            let v = drop.radius.powi(3);
            sum = sum.add(drop.position.scale(v));
            volume += v;
        }
        let center = sum.scale(1.0 / volume);
        assert!(center.sub(shot.drops[0].center).length() < 1.0e-3);
        assert!(shot.drops.iter().all(|drop| (drop.reach - shot.drops[0].reach).abs() < 1.0e-5));
    }

    #[test]
    fn size_scales_the_drops() {
        let mut small = FerroSim::new();
        let mut large = FerroSim::new();
        run(&mut small, &quiet(), Look { size: 0.0, ..Look::default() }, 200);
        run(&mut large, &quiet(), Look { size: 2.0, ..Look::default() }, 200);
        let a = small.snapshot().drops[0].radius;
        let b = large.snapshot().drops[0].radius;
        assert!(b > a * 2.0, "large {b} small {a}");
    }
}
