// SPDX-License-Identifier: GPL-2.0-or-later

//! Centroid color, plus the Color control's hue offset.

use crate::vec3::Vec3;

const AMBER: Vec3 = Vec3::new(1.0, 0.42, 0.08);
const VIOLET: Vec3 = Vec3::new(0.48, 0.22, 0.95);
const CYAN: Vec3 = Vec3::new(0.72, 0.96, 1.0);

/// Strand color for a spectral centroid and a hue offset.
///
/// Centroid `0` is amber, `0.5` is violet, and `1` is white-cyan. `hue` is a
/// turn around gray: `0` leaves the gradient alone and `1` is a full rotation.
/// Both inputs are clamped.
#[must_use]
pub fn strand_color(centroid: f32, hue: f32) -> [f32; 3] {
    let turned = gradient(centroid.clamp(0.0, 1.0))
        .rotate_around(Vec3::new(1.0, 1.0, 1.0), hue.clamp(0.0, 1.0) * std::f32::consts::TAU);
    [turned.x, turned.y, turned.z]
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
    use super::strand_color;

    #[test]
    fn centroid_runs_from_amber_through_violet_to_cyan() {
        let amber = strand_color(0.0, 0.0);
        let violet = strand_color(0.5, 0.0);
        let cyan = strand_color(1.0, 0.0);
        assert!(amber[0] > amber[2], "amber is warmer than it is blue: {amber:?}");
        assert!(violet[2] > violet[0], "violet carries more blue than red: {violet:?}");
        assert!(cyan[1] > cyan[0] || cyan[2] > cyan[0], "the bright end leaves amber: {cyan:?}");
    }

    #[test]
    fn a_half_turn_moves_the_hue() {
        let plain = strand_color(0.0, 0.0);
        let turned = strand_color(0.0, 0.5);
        let moved = (0..3).any(|channel| (plain[channel] - turned[channel]).abs() > 0.05);
        assert!(moved, "plain {plain:?} turned {turned:?}");
    }
}
