// SPDX-License-Identifier: GPL-2.0-or-later

//! Kernels of a colony, moved by a curl field and by the sound.
//!
//! Bass and sub raise new globs and pull the unsuccessful ones back in.
//! Each pulse gives only some of them the energy to break away. A glob that
//! gets free is a body of its own and can grow smaller globs. Bodies merge
//! when they overlap and can separate again. Mids turn the way globs hang.
//! Highs set how far they may travel. The Size slider is the average main
//! body, and loudness times the pace of the onsets moves it between 10% and
//! 75% of the screen height. Smaller globs are blisters on a parent. Their
//! radius and how far they stand off the skin follow the music, so the
//! surface boils, and a new glob still starts on that skin. Touching limbs
//! mix hue. The Color slider drifts hue, and `0` holds each limb's own color.

use aether_analysis::{FeatureFrame, NOMINAL_LOUDNESS};

use crate::vec3::Vec3;

/// How far a kernel center plus its radius may sit from the origin.
///
/// The camera sits outside this, so the body stays an object in the frame.
pub const MAX_EXTENT: f32 = 2.0;

/// Rest distance of the eye from the origin.
const CAMERA_DISTANCE: f32 = 3.6;

/// Vertical field of view, in radians. Matches the march camera.
const FOV_Y: f32 = 50.0 * std::f32::consts::PI / 180.0;

/// Smallest main body, as a fraction of the screen height.
const MIN_SCREEN: f32 = 0.10;

/// Largest main body, as a fraction of the screen height.
const MAX_SCREEN: f32 = 0.75;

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
/// `particles` is the limb limit. Bass and sub fill it. `0` clears the body.
/// A lower limit resorbs the extra limbs while motion is running, and drops
/// them at once when motion is `0`. `color` is hue drift, and `0` holds each
/// limb's color. `motion` scales the flow, the boil, and the camera. `0`
/// freezes positions, radii, births, hues, the boil, and the body size.
/// `size` is the average main body. `high` opens how far globs may travel.
/// `symmetry` folds the surface in the march. `seed` changes the resting
/// arrangement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Limb limit. `1` is 24 kernels, capped at 48. `0` clears the body.
    /// Bass and sub decide how much of the limit is alive.
    pub particles: f32,
    /// Hue drift in turns per second at full travel. `0` holds each hue.
    pub color: f32,
    /// Flow and camera speed. `0` freezes the body.
    pub motion: f32,
    /// Average main-body size. `0` is 10% of the screen height, `1` is the
    /// middle, and `2` is 75%. Loudness times pace moves the body around it.
    pub size: f32,
    /// High-emphasis weight, `0..=2`. It opens how far globs travel, and
    /// treble adds more. `0` keeps them against the body.
    pub high: f32,
    /// Folds the surface across x in the march.
    pub symmetry: bool,
    /// Curl permutation. Changing it does not move the kernels by itself.
    pub seed: u32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            particles: 1.0,
            color: 0.0,
            motion: 1.0,
            size: 1.0,
            high: 1.0,
            symmetry: false,
            seed: 1,
        }
    }
}

/// What one frame of the march needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// Kernels, in order. Empty when the budget is zero.
    pub limbs: Vec<Limb>,
    /// Eye position. The lens looks at the origin.
    pub eye: Vec3,
    /// Smooth-union fillet. Bodies that overlap melt across it.
    pub merge: f32,
    /// Whether the march folds x.
    pub symmetry: bool,
    /// Camera phase. Motion `0` stops this advancing.
    pub turn: f32,
    /// World radius of the main body. Crease shading scales with it.
    pub body: f32,
}

#[derive(Debug, Clone, Copy)]
struct Kernel {
    id: u32,
    /// Parent id. Equal to `id` when this kernel is a body of its own.
    parent: u32,
    position: Vec3,
    velocity: Vec3,
    radius: f32,
    hue: f32,
    /// Stable share of a pulse. High values break away more easily.
    vigor: f32,
    age: f32,
    /// Boil phase, in radians. Children swell and settle on this clock.
    phase: f32,
    /// False while this kernel is being resorbed.
    keep: bool,
}

/// The body.
#[derive(Debug, Clone)]
pub struct AccreteSim {
    kernels: Vec<Kernel>,
    /// Slider cap. The music fills up to this many kernels.
    budget: usize,
    next_id: u32,
    /// Accumulated mid-driven twist. Motion `0` leaves it where it is.
    hang: f32,
    /// Advances when a new bass or sub onset arrives, so each pulse picks again.
    pulse: u32,
    time: f32,
    turn: f32,
    surge: f32,
    merge: f32,
    color: f32,
    seed: u32,
    symmetry: bool,
    /// Eased world radius of a main body.
    girth: f32,
    /// Smoothed onset energy. This is the pace in the size product.
    pace: f32,
    /// Size slider, `0..=2`.
    size: f32,
    /// High-emphasis weight, `0..=2`.
    high: f32,
}

impl Default for AccreteSim {
    fn default() -> Self {
        Self::new()
    }
}

impl AccreteSim {
    /// One main body at the silence size.
    ///
    /// Bass and sub raise more globs up to the particle limit.
    #[must_use]
    pub fn new() -> Self {
        let mut sim = Self {
            kernels: Vec::new(),
            budget: limb_count(1.0),
            next_id: 0,
            hang: 0.0,
            pulse: 1,
            time: 0.0,
            turn: 0.0,
            surge: 0.0,
            merge: 0.03,
            color: 0.0,
            seed: 1,
            symmetry: false,
            girth: silence_girth(),
            pace: 0.0,
            size: 1.0,
            high: 1.0,
        };
        sim.sprout_root();
        sim
    }

    /// Advances the colony by `dt` seconds.
    pub fn step(&mut self, frame: &FeatureFrame, look: Look, dt: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.color = if look.color.is_finite() { look.color.clamp(0.0, 1.0) } else { 0.0 };
        self.seed = look.seed;
        self.symmetry = look.symmetry;
        self.size = if look.size.is_finite() { look.size.clamp(0.0, 2.0) } else { 1.0 };
        self.high = if look.high.is_finite() { look.high.clamp(0.0, 2.0) } else { 1.0 };
        let motion = positive(look.motion);
        self.time += dt;
        self.turn += dt * motion;
        let count = limb_count(look.particles);
        if count == 0 {
            self.kernels.clear();
            self.budget = 0;
            return;
        }
        let previous = self.budget;
        if motion < 1.0e-6 {
            if count < self.kernels.len() {
                self.kernels.truncate(count);
            } else if count > previous {
                while self.kernels.len() < count {
                    self.sprout_child();
                }
            }
            self.budget = count;
            return;
        }
        self.budget = count;
        if count > previous {
            while self.kernels.len() < count {
                self.sprout_child();
            }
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
                    color: hsv(kernel.hue, 0.94, 1.0),
                })
                .collect(),
            eye: camera_eye(turn),
            merge,
            symmetry,
            turn,
            body: self.girth,
        }
    }

    fn mint(&mut self) -> u32 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }

    fn sprout_root(&mut self) {
        let id = self.mint();
        let seed = self.seed;
        let vigor = vigor_of(id, seed);
        let dir = hang_dir(id, seed, self.hang, id);
        let radius = root_radius(vigor, self.girth);
        let home = resting_home(seed, self.girth);
        self.kernels.push(Kernel {
            id,
            parent: id,
            position: contain(home.add(dir.scale(self.girth * (0.02 + vigor * 0.03))), radius),
            velocity: Vec3::default(),
            radius,
            hue: initial_hue(usize_from_u32(id)),
            vigor,
            age: 0.5,
            phase: boil_phase(id, seed),
            keep: true,
        });
    }

    fn sprout_child(&mut self) {
        let id = self.mint();
        let seed = self.seed;
        let vigor = vigor_of(id, seed);
        let host = self.host_index(id);
        let (parent, position) = if let Some(index) = host {
            let host = &self.kernels[index];
            let dir = hang_dir(id, seed, self.hang, host.id);
            let radius = (host.radius * 0.05).max(0.008);
            let position = contain(host.position.add(dir.scale(host.radius * 0.55)), radius);
            (host.id, position)
        } else {
            let dir = hang_dir(id, seed, self.hang, id);
            let radius = root_radius(vigor, self.girth);
            let home = resting_home(seed, self.girth);
            (id, contain(home.add(dir.scale(self.girth * 0.04)), radius))
        };
        let radius = if parent == id {
            root_radius(vigor, self.girth)
        } else {
            self.kernels
                .iter()
                .find(|kernel| kernel.id == parent)
                .map_or(0.02, |kernel| (kernel.radius * 0.05).max(0.008))
        };
        self.kernels.push(Kernel {
            id,
            parent,
            position,
            velocity: Vec3::default(),
            radius,
            hue: initial_hue(usize_from_u32(id)),
            vigor,
            age: 0.0,
            phase: boil_phase(id, seed),
            keep: true,
        });
    }

    fn host_index(&self, id: u32) -> Option<usize> {
        let mut hosts = Vec::new();
        for (index, kernel) in self.kernels.iter().enumerate() {
            if kernel.keep && kernel.parent == kernel.id && kernel.radius > 0.08 {
                hosts.push(index);
            }
        }
        if hosts.is_empty() {
            return None;
        }
        Some(hosts[usize_from_u32(id) % hosts.len()])
    }

    fn integrate(&mut self, frame: &FeatureFrame, motion: f32, dt: f32) {
        let bass = positive(frame.bands.bass);
        let sub = positive(frame.bands.sub);
        let hit = positive(frame.onset.bass) + positive(frame.onset.sub) * 0.9;
        if hit > 0.015 && hit > self.surge * 0.8 {
            self.pulse = self.pulse.wrapping_add(1);
        }
        self.surge = (self.surge * (-dt / 0.42).exp()).max(hit);
        let mid = positive(frame.bands.mid);
        self.hang += dt * motion * mid * 1.45;
        self.breathe(frame, dt);
        let reach = reach_of(frame, self.high);
        let wanted = colony(frame, self.surge, self.budget);
        self.birth(wanted, bass + sub + self.surge);
        mark(&mut self.kernels, wanted);
        self.advance(frame, motion, dt, reach);
        self.kinship(reach);
        self.kernels.retain(|kernel| kernel.keep || kernel.radius > 0.02);
        reparent(&mut self.kernels);
    }

    fn breathe(&mut self, frame: &FeatureFrame, dt: f32) {
        let flux = onset_pace(frame);
        let follow = 1.0 - (-dt / 0.45).exp();
        self.pace += (flux - self.pace) * follow;
        let drive = music_drive(frame.loudness, self.pace);
        let goal = world_radius(screen_fraction(self.size, drive));
        let ease = 1.0 - (-dt / 0.28).exp();
        self.girth += (goal - self.girth) * ease;
        self.merge = (self.girth * 0.028).clamp(0.01, 0.04);
    }

    fn birth(&mut self, wanted: usize, drive: f32) {
        let hunger = wanted.saturating_sub(self.kernels.len());
        if hunger == 0 {
            return;
        }
        let pace = (1 + usize_from_f32(drive * 5.0)).min(hunger).min(6);
        for _ in 0..pace {
            self.sprout_child();
        }
    }

    fn advance(&mut self, frame: &FeatureFrame, motion: f32, dt: f32, reach: f32) {
        let bass = positive(frame.bands.bass);
        let sub = positive(frame.bands.sub);
        let swell = bass * 0.7 + sub * 0.55 + self.surge * 0.35;
        let amp = boil_amp(swell);
        let speed = (0.45 + swell * 0.35 + amp * 0.5) * motion;
        let permutation = self.seed;
        let aim = Aim {
            home: resting_home(permutation, self.girth),
            hang: self.hang,
            permutation,
            reach,
            surge: self.surge,
            motion,
            body: self.girth,
            boil: amp,
        };
        let pulse = self.pulse;
        let drift = dt * self.color * (0.12 + positive(frame.centroid) * 0.2);
        let hosts = hosts_of(&self.kernels);
        let pushes = repel(&self.kernels, reach);
        for (index, kernel) in self.kernels.iter_mut().enumerate() {
            let parent = host_of(&hosts, kernel.parent);
            let share = pulse_share(kernel.id, permutation, pulse);
            let child = kernel.parent != kernel.id;
            if child {
                let rate = motion * (1.6 + amp * 5.5 + reach * 2.2) * (0.55 + kernel.vigor * 0.9);
                kernel.phase = (kernel.phase + dt * rate).rem_euclid(std::f32::consts::TAU);
            }
            let goal = radius_goal(kernel, parent.radius, swell, aim.body);
            let next = eased_radius(kernel.radius, goal, dt, kernel.age, parent.radius, child);
            let floor = if kernel.keep { 0.01 } else { 0.008 };
            kernel.radius = next.clamp(floor, world_radius(MAX_SCREEN));
            kernel.age += dt;
            let flow_scale = if kernel.parent == kernel.id { 0.55 } else { 0.22 };
            let mut velocity = kernel.velocity.scale((-dt / 0.45).exp());
            let accel = flow(kernel.position, permutation, reach)
                .scale(speed * flow_scale)
                .add(steer(kernel, parent, aim, share));
            let push = pushes.get(index).copied().unwrap_or_default();
            velocity = velocity.add(accel.add(push).scale(dt));
            kernel.velocity = velocity;
            kernel.position = contain(kernel.position.add(velocity.scale(dt)), kernel.radius);
            if drift > 0.0 && kernel.keep {
                kernel.hue = (kernel.hue + drift).rem_euclid(1.0);
            }
        }
    }

    fn kinship(&mut self, reach: f32) {
        let hosts = hosts_of(&self.kernels);
        let seed = self.seed;
        let pulse = self.pulse;
        for kernel in &mut self.kernels {
            if !kernel.keep || kernel.parent == kernel.id || kernel.age < 0.22 {
                continue;
            }
            let Some(parent) = hosts.iter().find(|host| host.id == kernel.parent) else {
                continue;
            };
            let dist = kernel.position.sub(parent.position).length();
            let share = pulse_share(kernel.id, seed, pulse);
            let escape = parent.radius * (1.15 + reach * 0.8) + kernel.radius;
            let eager = share > 0.62 || kernel.vigor > 0.72;
            if dist > escape && eager {
                kernel.parent = kernel.id;
            }
        }
        let count = self.kernels.len();
        for left in 0..count {
            if self.kernels[left].parent != self.kernels[left].id || !self.kernels[left].keep {
                continue;
            }
            if self.kernels[left].age < 0.35 {
                continue;
            }
            for right in (left + 1)..count {
                if self.kernels[right].parent != self.kernels[right].id || !self.kernels[right].keep
                {
                    continue;
                }
                if self.kernels[right].age < 0.35 {
                    continue;
                }
                let dist = self.kernels[left].position.sub(self.kernels[right].position).length();
                let span = (self.kernels[left].radius + self.kernels[right].radius) * 0.68;
                if dist >= span {
                    continue;
                }
                let left_id = self.kernels[left].id;
                let right_id = self.kernels[right].id;
                if self.kernels[left].radius >= self.kernels[right].radius {
                    self.kernels[right].parent = left_id;
                } else {
                    self.kernels[left].parent = right_id;
                }
                break;
            }
        }
    }
}

/// A parent snapshot taken before the kernels move.
#[derive(Clone, Copy)]
struct Host {
    id: u32,
    position: Vec3,
    radius: f32,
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

/// Values shared by every kernel for one step.
#[derive(Clone, Copy)]
struct Aim {
    home: Vec3,
    hang: f32,
    permutation: u32,
    reach: f32,
    surge: f32,
    motion: f32,
    /// World radius the main bodies are easing toward.
    body: f32,
    /// How hard the surface is boiling, from `0` to `1`.
    boil: f32,
}

fn steer(kernel: &Kernel, parent: Host, aim: Aim, share: f32) -> Vec3 {
    if kernel.parent == kernel.id {
        let dir = hang_dir(kernel.id, aim.permutation, aim.hang * 0.4, kernel.id);
        let spread = aim.body * (0.05 + aim.reach * 0.28);
        let pulse_out = aim.surge * share * share * aim.body * 0.45;
        let rest = aim.home.add(dir.scale(spread + pulse_out));
        let mut accel = rest.sub(kernel.position).scale(1.6);
        if !kernel.keep {
            accel = accel.add(aim.home.sub(kernel.position).scale(1.8));
        }
        let kick = aim.surge * share * share * aim.motion * aim.body * 0.8;
        return accel.add(dir.scale(kick));
    }
    let preferred = hang_dir(kernel.id, aim.permutation, aim.hang, parent.id);
    let opening = emerge(kernel.age);
    let wave = boil_wave(kernel.phase);
    let lift = parent.radius * (0.02 + wave * (0.08 + aim.reach * 0.42) * (0.35 + 0.65 * aim.boil));
    let shell = parent.radius * 0.9 + kernel.radius * 0.5 + lift;
    let buried = parent.radius * 0.5;
    let pulse_out = aim.surge * share * share * opening * aim.body * 0.55;
    let dist = buried + (shell - buried) * opening + pulse_out;
    let dir = rotate_y(preferred, kernel.phase * (0.12 + aim.reach * 0.08));
    let target = parent.position.add(dir.scale(dist));
    let mut accel = target.sub(kernel.position).scale(8.0);
    if !kernel.keep {
        accel = accel.add(parent.position.sub(kernel.position).scale(3.2));
    }
    let kick = aim.surge * share * share * aim.motion * opening * opening * aim.body * 3.2;
    accel.add(dir.scale(kick))
}

fn repel(kernels: &[Kernel], reach: f32) -> Vec<Vec3> {
    let mut pushes = vec![Vec3::default(); kernels.len()];
    for left in 0..kernels.len() {
        for right in (left + 1)..kernels.len() {
            let a = &kernels[left];
            let b = &kernels[right];
            let delta = a.position.sub(b.position);
            let dist = delta.length();
            if dist < 1.0e-4 {
                continue;
            }
            let both_roots = a.parent == a.id && b.parent == b.id;
            let siblings = a.parent == b.parent && a.parent != a.id;
            let limit = if both_roots {
                let merge = (a.radius + b.radius) * 0.72;
                if dist < merge {
                    continue;
                }
                (a.radius + b.radius) * (0.92 + reach * 0.7)
            } else if siblings {
                (a.radius + b.radius) * 0.8
            } else {
                continue;
            };
            if dist >= limit {
                continue;
            }
            let slack = ((a.radius + b.radius) * 0.4).max(0.02);
            let push = delta.scale(((limit - dist).min(slack)) / dist * 3.2);
            pushes[left] = pushes[left].add(push);
            pushes[right] = pushes[right].sub(push);
        }
    }
    let mut cap = 0.5_f32;
    for kernel in kernels {
        cap = cap.max(kernel.radius * 4.0);
    }
    for push in &mut pushes {
        let length = push.length();
        if length > cap {
            *push = push.scale(cap / length);
        }
    }
    pushes
}

fn hosts_of(kernels: &[Kernel]) -> Vec<Host> {
    kernels
        .iter()
        .map(|kernel| Host { id: kernel.id, position: kernel.position, radius: kernel.radius })
        .collect()
}

fn host_of(hosts: &[Host], id: u32) -> Host {
    hosts.iter().find(|host| host.id == id).copied().unwrap_or(Host {
        id,
        position: Vec3::default(),
        radius: 0.12,
    })
}

fn reparent(kernels: &mut [Kernel]) {
    for index in 0..kernels.len() {
        let parent = kernels[index].parent;
        let id = kernels[index].id;
        if parent == id {
            continue;
        }
        let alive = kernels.iter().any(|kernel| kernel.id == parent);
        if !alive {
            kernels[index].parent = id;
        }
    }
}

fn mark(kernels: &mut [Kernel], wanted: usize) {
    let mut order: Vec<usize> = (0..kernels.len()).collect();
    order.sort_by(|&left, &right| rank(&kernels[right]).total_cmp(&rank(&kernels[left])));
    for (place, index) in order.into_iter().enumerate() {
        kernels[index].keep = place < wanted;
    }
}

fn rank(kernel: &Kernel) -> f32 {
    let root = if kernel.parent == kernel.id { 4.0 } else { 0.0 };
    root + kernel.radius * 5.0 + kernel.vigor * 0.4 + kernel.age * 0.08
}

fn colony(frame: &FeatureFrame, surge: f32, budget: usize) -> usize {
    if budget == 0 {
        return 0;
    }
    if budget == 1 {
        return 1;
    }
    let pulse = positive(frame.bands.bass) + positive(frame.bands.sub) * 0.9;
    let hit = positive(frame.onset.bass) + positive(frame.onset.sub) * 0.9;
    let energy = pulse * 0.65 + hit * 1.1 + positive(surge) * 0.5;
    let fill = (energy / (energy + 0.85)).clamp(0.0, 1.0);
    // Two stay when the slider allows it. The rest of the ceiling fills with the low end.
    let room = f32_usize(budget.saturating_sub(2));
    let alive = 2.0 + (room * (0.04 + 0.96 * fill)).round();
    usize_from_f32(alive).min(budget)
}

fn root_radius(vigor: f32, body: f32) -> f32 {
    let span = world_radius(MIN_SCREEN);
    let limit = world_radius(MAX_SCREEN);
    (body * (0.9 + vigor * 0.1)).clamp(span, limit)
}

fn radius_goal(kernel: &Kernel, parent_radius: f32, swell: f32, body: f32) -> f32 {
    if !kernel.keep {
        return 0.008;
    }
    if kernel.parent == kernel.id {
        let breath = 1.0 + swell.clamp(0.0, 1.4) * 0.04;
        return root_radius(kernel.vigor, body * breath);
    }
    let wave = boil_wave(kernel.phase);
    let amp = boil_amp(swell);
    let portion = 0.09 + wave * (0.07 + 0.18 * amp);
    (parent_radius * portion).clamp((parent_radius * 0.04).max(0.006), parent_radius * 0.32)
}

/// Tracks `goal`. A young child stays under a rising cap so it leaves the skin
/// instead of appearing whole. After that, a child follows the boil.
fn eased_radius(
    current: f32,
    goal: f32,
    dt: f32,
    age: f32,
    parent_radius: f32,
    child: bool,
) -> f32 {
    let tau = if goal < current {
        0.22
    } else if child && age < BLISTER_SECS {
        0.45
    } else if child {
        0.07
    } else {
        0.22
    };
    let ease = 1.0 - (-dt / tau).exp();
    let mut next = current + (goal - current) * ease;
    if child && age < BLISTER_SECS && next > current {
        let cap = parent_radius * (0.04 + emerge(age) * 0.16);
        next = next.min(cap.max(current));
    }
    next
}

/// How long a new child takes to reach the skin.
const BLISTER_SECS: f32 = 0.28;

fn emerge(age: f32) -> f32 {
    let t = (age / BLISTER_SECS).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn boil_amp(swell: f32) -> f32 {
    let swell = positive(swell);
    swell / (swell + 0.9)
}

fn boil_wave(phase: f32) -> f32 {
    0.5 + 0.5 * phase.sin()
}

fn boil_phase(id: u32, seed: u32) -> f32 {
    unit_from(id, seed) * std::f32::consts::TAU
}

/// How far globs may travel. The slider opens a leash on its own, and treble
/// adds more without pinning the body at the edge of the view.
fn reach_of(frame: &FeatureFrame, high: f32) -> f32 {
    let weight = if high.is_finite() { high.clamp(0.0, 2.0) } else { 1.0 };
    let from_music = 1.6 * (1.0 - (-high_energy(frame) * 1.8).exp());
    weight * 0.85 + from_music * (0.35 + 0.65 * weight)
}

fn screen_fraction(size: f32, drive: f32) -> f32 {
    let size = if size.is_finite() { size.clamp(0.0, 2.0) } else { 1.0 };
    let center = MIN_SCREEN + (MAX_SCREEN - MIN_SCREEN) * (size * 0.5);
    let shifted = center + (drive.clamp(0.0, 1.0) - 0.2) * 0.34;
    shifted.clamp(MIN_SCREEN, MAX_SCREEN)
}

fn world_radius(fraction: f32) -> f32 {
    CAMERA_DISTANCE * (fraction * FOV_Y * 0.5).tan()
}

fn silence_girth() -> f32 {
    world_radius(screen_fraction(1.0, 0.0))
}

fn music_drive(loudness: f32, pace: f32) -> f32 {
    let volume = positive(loudness) / (positive(loudness) + NOMINAL_LOUDNESS);
    let speed = positive(pace) / (positive(pace) + 0.35);
    (volume * speed).clamp(0.0, 1.0)
}

fn onset_pace(frame: &FeatureFrame) -> f32 {
    let onset = &frame.onset;
    positive(onset.sub)
        + positive(onset.bass)
        + positive(onset.low_mid)
        + positive(onset.mid)
        + positive(onset.high_mid)
        + positive(onset.air)
}

fn resting_home(seed: u32, body: f32) -> Vec3 {
    home_point(seed).scale((body / 0.55).clamp(0.4, 1.5))
}

fn vigor_of(id: u32, seed: u32) -> f32 {
    0.12 + unit_from(id, seed.wrapping_add(23)) * 0.88
}

fn pulse_share(id: u32, seed: u32, pulse: u32) -> f32 {
    0.22 + 0.78 * unit_from(id, seed.wrapping_add(pulse.wrapping_mul(17)))
}

fn hang_dir(id: u32, seed: u32, hang: f32, salt: u32) -> Vec3 {
    let twist = hang * (0.55 + unit_from(salt, seed.wrapping_add(5)) * 0.9);
    rotate_y(direction(usize_from_u32(id), seed), twist)
}

fn rotate_y(vector: Vec3, angle: f32) -> Vec3 {
    let (sin, cos) = angle.sin_cos();
    Vec3::new(vector.x * cos + vector.z * sin, vector.y, -vector.x * sin + vector.z * cos)
}

/// Where the body prefers to sit. The seed moves this point. It does not teleport the kernels.
fn home_point(seed: u32) -> Vec3 {
    let angle = f32_u32(seed % 64) * 0.2;
    Vec3::new(angle.cos() * 0.22, 0.0, angle.sin() * 0.22)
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

fn contain(position: Vec3, radius: f32) -> Vec3 {
    let limit = (MAX_EXTENT - radius).max(0.02);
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

fn high_energy(frame: &FeatureFrame) -> f32 {
    positive(frame.bands.air) + positive(frame.bands.high_mid) * 0.45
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

#[allow(clippy::cast_possible_truncation)]
fn usize_from_u32(value: u32) -> usize {
    value as usize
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

    fn placed(id: u32, parent: u32, position: Vec3, radius: f32, hue: f32) -> super::Kernel {
        super::Kernel {
            id,
            parent,
            position,
            velocity: Vec3::default(),
            radius,
            hue,
            vigor: 0.5,
            age: 1.0,
            phase: 0.0,
            keep: true,
        }
    }

    #[test]
    fn overlapping_limbs_mix_yellow_and_blue() {
        let mut sim = AccreteSim::new();
        sim.kernels = vec![
            placed(1, 1, Vec3::new(0.1, 0.0, 0.0), 0.2, 1.0 / 6.0),
            placed(2, 2, Vec3::new(0.1, 0.02, 0.0), 0.2, 2.0 / 3.0),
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

    fn roots(sim: &AccreteSim) -> usize {
        sim.kernels.iter().filter(|kernel| kernel.parent == kernel.id).count()
    }

    #[test]
    fn bass_fills_the_colony_and_silence_sucks_it_back() {
        let loud = run(&bass(), Look::default(), 120);
        assert!(loud.kernels.len() >= 8, "{}", loud.kernels.len());
        let mut sim = loud;
        for _ in 0..180 {
            sim.step(&FeatureFrame::default(), Look::default(), 1.0 / 60.0);
        }
        assert!(sim.kernels.len() <= 4, "still crowded {}", sim.kernels.len());
        assert!(sim.kernels.len() >= 2, "cleared {}", sim.kernels.len());
    }

    #[test]
    fn a_bass_pulse_moves_some_limbs_farther_than_others() {
        let look = Look::default();
        let steady = FeatureFrame {
            bands: Bands { bass: 0.55, sub: 0.35, ..Bands::default() },
            loudness: 0.08,
            ..FeatureFrame::default()
        };
        let mut sim = run(&bass(), look, 80);
        for _ in 0..30 {
            sim.step(&steady, look, 1.0 / 60.0);
        }
        let before: Vec<(u32, Vec3)> =
            sim.kernels.iter().map(|kernel| (kernel.id, kernel.position)).collect();
        let hit = FeatureFrame {
            bands: steady.bands,
            onset: Bands { bass: 0.9, sub: 0.45, ..Bands::default() },
            loudness: steady.loudness,
            ..FeatureFrame::default()
        };
        sim.step(&hit, look, 1.0 / 60.0);
        for _ in 0..28 {
            sim.step(&steady, look, 1.0 / 60.0);
        }
        let mut travels = Vec::new();
        for (id, start) in &before {
            if let Some(kernel) = sim.kernels.iter().find(|kernel| kernel.id == *id) {
                travels.push(start.sub(kernel.position).length());
            }
        }
        assert!(travels.len() >= 2, "{}", travels.len());
        let mut most = 0.0_f32;
        let mut least = f32::MAX;
        for travel in &travels {
            most = most.max(*travel);
            least = least.min(*travel);
        }
        assert!(most > least + 0.02, "most {most} least {least}");
    }

    #[test]
    fn mids_reorient_the_cluster() {
        let bass_only = bass();
        let with_mids = FeatureFrame { bands: Bands { mid: 1.0, ..bass_only.bands }, ..bass_only };
        let still = run(&bass_only, Look::default(), 70);
        let turned = run(&with_mids, Look::default(), 70);
        let moved = travel(
            &still.kernels.iter().map(|kernel| kernel.position).collect::<Vec<_>>(),
            &turned,
        );
        assert!(moved > 0.04, "moved {moved}");
        let mut sim = run(&bass_only, Look::default(), 20);
        let before = sim.kernels[0].position;
        sim.step(&with_mids, Look::default(), 1.0 / 60.0);
        assert!(before.sub(sim.kernels[0].position).length() < 0.05);
    }

    #[test]
    fn highs_let_limbs_travel_farther() {
        let near = run(&bass(), Look::default(), 100);
        let far =
            FeatureFrame { bands: Bands { air: 1.1, high_mid: 0.8, ..bass().bands }, ..bass() };
        let wide = run(&far, Look::default(), 100);
        assert!(
            spread(&wide) > spread(&near) + 0.05,
            "wide {} near {}",
            spread(&wide),
            spread(&near)
        );
    }

    fn spread(sim: &AccreteSim) -> f32 {
        let mut sum = Vec3::default();
        for kernel in &sim.kernels {
            sum = sum.add(kernel.position);
        }
        let count = super::f32_usize(sim.kernels.len()).max(1.0);
        let center = sum.scale(1.0 / count);
        let mut span = 0.0_f32;
        for kernel in &sim.kernels {
            span += kernel.position.sub(center).length();
        }
        span / count
    }

    #[test]
    fn a_glob_can_break_free_and_bodies_can_merge() {
        let mut sim = AccreteSim::new();
        sim.budget = 4;
        sim.kernels = vec![
            placed(1, 1, Vec3::new(0.0, 0.0, 0.0), 0.2, 0.1),
            placed(2, 1, Vec3::new(0.9, 0.0, 0.0), 0.08, 0.4),
        ];
        sim.kernels[1].vigor = 1.0;
        let look = Look { particles: 4.0 / 24.0, ..Look::default() };
        sim.step(&FeatureFrame::default(), look, 1.0 / 60.0);
        let freed = sim.kernels.iter().any(|kernel| kernel.id == 2 && kernel.parent == kernel.id);
        assert!(freed);
        let mut joined = AccreteSim::new();
        joined.budget = 2;
        joined.kernels = vec![
            placed(1, 1, Vec3::new(0.0, 0.0, 0.0), 0.22, 0.1),
            placed(2, 2, Vec3::new(0.05, 0.0, 0.0), 0.16, 0.5),
        ];
        joined.step(&FeatureFrame::default(), Look { particles: 2.0 / 24.0, ..look }, 1.0 / 60.0);
        assert_eq!(roots(&joined), 1, "roots {}", roots(&joined));
    }

    #[test]
    fn lowering_the_budget_shrinks_a_limb_before_it_drops() {
        let full = Look { particles: 10.0 / 24.0, ..Look::default() };
        let mut sim = run(&bass(), full, 100);
        assert!(sim.kernels.len() >= 6, "{}", sim.kernels.len());
        let smaller = Look { particles: 4.0 / 24.0, ..Look::default() };
        let before = sim.kernels.len();
        for _ in 0..6 {
            sim.step(&bass(), smaller, 1.0 / 60.0);
        }
        assert!(sim.kernels.len() >= 4, "dropped too fast {}", sim.kernels.len());
        assert!(sim.kernels.len() <= before, "grew while shrinking");
        for _ in 0..120 {
            sim.step(&bass(), smaller, 1.0 / 60.0);
        }
        assert!(sim.kernels.len() <= 4, "still over {}", sim.kernels.len());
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

    fn max_root(sim: &AccreteSim) -> f32 {
        let mut span = 0.0_f32;
        for kernel in &sim.kernels {
            if kernel.parent == kernel.id {
                span = span.max(kernel.radius);
            }
        }
        span
    }

    fn child_portion(sim: &AccreteSim) -> f32 {
        let mut portion = 0.0_f32;
        let mut count = 0.0_f32;
        for kernel in &sim.kernels {
            if kernel.parent == kernel.id {
                continue;
            }
            let mut parent_radius = 0.0_f32;
            for host in &sim.kernels {
                if host.id == kernel.parent {
                    parent_radius = host.radius;
                }
            }
            if parent_radius > 1.0e-3 {
                portion += kernel.radius / parent_radius;
                count += 1.0;
            }
        }
        if count == 0.0 { 0.0 } else { portion / count }
    }

    #[test]
    fn size_slider_scales_the_body_and_the_children() {
        let low = run(&FeatureFrame::default(), Look { size: 0.0, ..Look::default() }, 200);
        let high = run(&FeatureFrame::default(), Look { size: 2.0, ..Look::default() }, 200);
        let low_root = max_root(&low);
        let high_root = max_root(&high);
        assert!(high_root > low_root * 3.0, "high {high_root} low {low_root}");
        assert!(low_root <= super::world_radius(0.10) * 1.08, "{low_root}");
        assert!(high_root <= super::world_radius(0.75) + 1.0e-3, "{high_root}");
        let low_portion = child_portion(&low);
        let high_portion = child_portion(&high);
        assert!(low_portion > 0.08 && low_portion < 0.7, "{low_portion}");
        assert!(high_portion > 0.08 && high_portion < 0.7, "{high_portion}");
        assert!((low_portion - high_portion).abs() < 0.15, "{low_portion} {high_portion}");
    }

    #[test]
    fn loud_and_fast_grows_more_than_either_alone() {
        let look = Look::default();
        let loud = FeatureFrame {
            bands: Bands { bass: 0.4, sub: 0.2, ..Bands::default() },
            loudness: 0.22,
            ..FeatureFrame::default()
        };
        let fast = FeatureFrame {
            onset: Bands { bass: 0.8, mid: 0.6, air: 0.4, ..Bands::default() },
            loudness: 0.003,
            ..FeatureFrame::default()
        };
        let both = FeatureFrame {
            bands: loud.bands,
            onset: fast.onset,
            loudness: loud.loudness,
            ..FeatureFrame::default()
        };
        let loud_root = max_root(&run(&loud, look, 160));
        let fast_root = max_root(&run(&fast, look, 160));
        let both_root = max_root(&run(&both, look, 160));
        assert!(both_root > loud_root + 0.04, "both {both_root} loud {loud_root}");
        assert!(both_root > fast_root + 0.04, "both {both_root} fast {fast_root}");
        assert!(both_root <= super::world_radius(0.75) + 1.0e-3, "{both_root}");
    }

    #[test]
    fn a_new_glob_grows_out_of_the_surface() {
        let look = Look::default();
        let mut sim = run(&FeatureFrame::default(), look, 40);
        let before = sim.kernels.len();
        for _ in 0..6 {
            sim.step(&bass(), look, 1.0 / 60.0);
        }
        assert!(sim.kernels.len() > before, "{}", sim.kernels.len());
        let parent_radius = max_root(&sim);
        let mut saw_young = false;
        for kernel in &sim.kernels {
            if kernel.age >= 0.12 || kernel.parent == kernel.id {
                continue;
            }
            saw_young = true;
            assert!(
                kernel.radius < parent_radius * 0.14,
                "popped {} parent {parent_radius}",
                kernel.radius
            );
            let mut parent_at = Vec3::default();
            for host in &sim.kernels {
                if host.id == kernel.parent {
                    parent_at = host.position;
                }
            }
            let dist = kernel.position.sub(parent_at).length();
            assert!(dist < parent_radius * 1.15, "flew {dist} parent {parent_radius}");
        }
        assert!(saw_young);
        for _ in 0..90 {
            sim.step(&bass(), look, 1.0 / 60.0);
        }
        let parent_radius = max_root(&sim);
        let mut matured = false;
        for kernel in &sim.kernels {
            if kernel.parent != kernel.id
                && kernel.age > 1.0
                && kernel.radius > parent_radius * 0.12
            {
                matured = true;
            }
        }
        assert!(matured, "children never grew");
    }
}
