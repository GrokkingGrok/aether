// SPDX-License-Identifier: GPL-2.0-or-later

//! Centroid gradient and hue turns.
//!
//! [`gas_color`] paints a centroid, then rotates it by `hue` turns. The nebula
//! passes a hue it has been drifting. The quantum string passes its Color
//! slider as a fixed offset. This crate does not know which caller it is.

use crate::vec3::{Vec3, positive};

const AMBER: Vec3 = Vec3::new(1.0, 0.42, 0.08);
const VIOLET: Vec3 = Vec3::new(0.48, 0.22, 0.95);
const CYAN: Vec3 = Vec3::new(0.72, 0.96, 1.0);

/// Gas and core color for a spectral centroid and a hue turn.
///
/// Centroid `0` is amber, `0.5` is violet, and `1` is white-cyan. `hue` is a
/// turn around gray: `0` leaves the gradient alone and `1` is a full rotation.
/// Both inputs are clamped. Values outside `0..=1` wrap only through the clamp,
/// so callers that accumulate a drift should wrap first.
#[must_use]
pub fn gas_color(centroid: f32, hue: f32) -> [f32; 3] {
    let turned = gradient(centroid.clamp(0.0, 1.0))
        .rotate_around(Vec3::new(1.0, 1.0, 1.0), hue.clamp(0.0, 1.0) * std::f32::consts::TAU);
    [turned.x, turned.y, turned.z]
}

/// Turns per second of continuous hue drift.
///
/// `color` is the Color slider, `0..=1`. Zero holds still. `pace` is recent
/// onset energy; a busier stretch drifts faster. The result is never negative.
#[must_use]
pub fn hue_drift(color: f32, pace: f32) -> f32 {
    let color = finite_unit(color);
    color * (0.05 + positive(pace) * 0.35)
}

/// Random hue kick, in turns, for one analysis frame.
///
/// `spin` is a signed unit amount, typically the simulation's random value in
/// `-1..=1`. A major (low) onset of a given size moves the hue further than a
/// minor (higher) onset of that size. `color` at `0` yields `0`.
#[must_use]
pub fn hue_kick(major: f32, minor: f32, color: f32, spin: f32) -> f32 {
    let color = finite_unit(color);
    let spin = if spin.is_finite() { spin.clamp(-1.0, 1.0) } else { 0.0 };
    spin * color * (positive(major) * 0.15 + positive(minor) * 0.06)
}

/// How far across the body the hue may spread, in turns.
///
/// Zero when the Color slider is zero. Recent beat energy opens the spread.
#[must_use]
pub fn hue_spread(color: f32, beat: f32) -> f32 {
    finite_unit(color) * (0.02 + positive(beat) * 0.14)
}

fn finite_unit(value: f32) -> f32 {
    if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 }
}

fn gradient(centroid: f32) -> Vec3 {
    if centroid < 0.5 {
        lerp(AMBER, VIOLET, centroid * 2.0)
    } else {
        lerp(VIOLET, CYAN, (centroid - 0.5) * 2.0)
    }
}

fn lerp(from: Vec3, to: Vec3, t: f32) -> Vec3 {
    from.scale(1.0 - t).add(to.scale(t))
}

#[cfg(test)]
mod tests {
    use super::{gas_color, hue_drift, hue_kick, hue_spread};

    #[test]
    fn centroid_runs_from_amber_through_violet_to_cyan() {
        let amber = gas_color(0.0, 0.0);
        let violet = gas_color(0.5, 0.0);
        let cyan = gas_color(1.0, 0.0);
        assert!(amber[0] > amber[2], "amber is warmer than it is blue: {amber:?}");
        assert!(violet[2] > violet[0], "violet carries more blue than red: {violet:?}");
        assert!(cyan[1] > cyan[0] || cyan[2] > cyan[0], "the bright end leaves amber: {cyan:?}");
    }

    #[test]
    fn a_half_turn_moves_the_hue() {
        let plain = gas_color(0.0, 0.0);
        let turned = gas_color(0.0, 0.5);
        let moved = (0..3).any(|channel| (plain[channel] - turned[channel]).abs() > 0.05);
        assert!(moved, "plain {plain:?} turned {turned:?}");
    }

    #[test]
    fn a_zero_color_slider_does_not_drift_or_kick() {
        assert!(hue_drift(0.0, 4.0) < 1.0e-6);
        assert!(hue_kick(2.0, 2.0, 0.0, 1.0).abs() < 1.0e-6);
        assert!(hue_spread(0.0, 3.0) < 1.0e-6);
    }

    #[test]
    fn a_major_onset_kicks_harder_than_a_minor_one() {
        let major = hue_kick(1.0, 0.0, 1.0, 0.8).abs();
        let minor = hue_kick(0.0, 1.0, 1.0, 0.8).abs();
        assert!(major > minor, "major {major} minor {minor}");
        assert!(hue_drift(1.0, 1.0) > hue_drift(0.4, 1.0));
        assert!(hue_drift(1.0, 1.0) > hue_drift(1.0, 0.0));
    }
}
