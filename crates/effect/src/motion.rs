// SPDX-License-Identifier: GPL-2.0-or-later

//! Smooth motion: springs, endless phases, and drift that never repeats.
//!
//! Music should change how fast things move, not where they are. These types
//! turn drives into motion that stays continuous however jumpy the sound is.

/// A damped spring toward a moving target.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Spring {
    /// Current value.
    pub value: f32,
    /// Current velocity per second.
    pub velocity: f32,
}

impl Spring {
    /// A spring resting at `value`.
    #[must_use]
    pub const fn at(value: f32) -> Self {
        Self { value, velocity: 0.0 }
    }

    /// Moves toward `target`. `hz` is how quickly it gets there and `damping`
    /// is 1 for no overshoot, lower for a bounce.
    pub fn step(&mut self, target: f32, hz: f32, damping: f32, dt: f32) -> f32 {
        let omega = std::f32::consts::TAU * hz.max(0.0);
        let steps = substeps(dt, omega);
        let h = dt / steps_f32(steps);
        for _ in 0..steps {
            let accel =
                omega * omega * (target - self.value) - 2.0 * damping * omega * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
        self.value
    }

    /// Adds an instant kick to the velocity.
    pub fn kick(&mut self, impulse: f32) {
        self.velocity += impulse;
    }
}

/// Smooth noise from -1 to 1 that never repeats.
///
/// Three sines at rates whose ratios are irrational, so the sum never lines
/// back up, each phase-shifted by `seed`.
#[must_use]
pub fn drift(t: f32, seed: f32) -> f32 {
    let a = (t * 1.0 + seed * 12.989_8).sin();
    let b = (t * std::f32::consts::SQRT_2 + seed * 78.233).sin();
    let c = (t * std::f32::consts::GOLDEN_RATIO * 0.73 + seed * 37.719).sin();
    (a * 0.5 + b * 0.3 + c * 0.2).clamp(-1.0, 1.0)
}

/// Integration steps so a stiff spring stays stable at low frame rates.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn substeps(dt: f32, omega: f32) -> u32 {
    ((dt * omega / 0.25).ceil().max(1.0) as u32).min(64)
}

/// Step counts are at most 64.
#[allow(clippy::cast_precision_loss)]
const fn steps_f32(steps: u32) -> f32 {
    steps as f32
}

#[cfg(test)]
mod tests {
    use super::{Spring, drift};

    #[test]
    fn a_critically_damped_spring_arrives_without_overshoot() {
        let mut spring = Spring::at(0.0);
        let mut most = 0.0_f32;
        for _ in 0..240 {
            most = most.max(spring.step(1.0, 2.0, 1.0, 1.0 / 60.0));
        }
        assert!((spring.value - 1.0).abs() < 1e-3);
        assert!(most <= 1.001);
    }

    #[test]
    fn a_long_frame_stays_stable() {
        let mut spring = Spring::at(0.0);
        spring.step(1.0, 20.0, 0.7, 0.25);
        assert!(spring.value.is_finite() && spring.value.abs() < 3.0);
    }

    #[test]
    fn drift_stays_in_range() {
        for step in 0..10_000_u16 {
            let value = drift(f32::from(step) * 0.37, 0.5);
            assert!((-1.0..=1.0).contains(&value));
        }
    }
}
