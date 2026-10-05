// SPDX-License-Identifier: GPL-2.0-or-later

//! Glob hues and the `OKLab` color the renderer blends across the surface.
//!
//! Hues are `OKLCh` hue angles in turns. Blending hues instead of RGB keeps a
//! join saturated: two colors meet partway around the wheel and never fade
//! to gray.

/// Lightness of every drop before the relief tint.
const LIGHTNESS: f32 = 0.74;
/// Chroma of every drop before the relief tint.
const CHROMA: f32 = 0.2;
/// `OKLCh` hue of green. Exact opposites meet here.
const GREEN: f32 = 0.39;

/// `OKLab` for a drop of `hue`, in turns.
#[must_use]
pub fn lab_from_hue(hue: f32) -> [f32; 3] {
    let angle = hue.rem_euclid(1.0) * std::f32::consts::TAU;
    [LIGHTNESS, CHROMA * angle.cos(), CHROMA * angle.sin()]
}

/// Moves `from` toward `to` by `t` along the shorter arc.
///
/// Exact opposites travel through green, so yellow and blue meet as green
/// instead of picking a side at random.
#[must_use]
pub fn mix_hue(from: f32, to: f32, t: f32) -> f32 {
    (from + signed_delta(from, to) * t.clamp(0.0, 1.0)).rem_euclid(1.0)
}

/// Weighted mean of `(hue, weight)` pairs, measured from the heaviest hue.
///
/// Returns `None` when there is nothing to average.
#[must_use]
pub fn mean_hue(samples: &[(f32, f32)]) -> Option<f32> {
    let anchor = samples.iter().copied().max_by(|left, right| left.1.total_cmp(&right.1))?.0;
    let mut offset = 0.0;
    let mut total = 0.0;
    for &(hue, weight) in samples {
        offset += signed_delta(anchor, hue) * weight;
        total += weight;
    }
    if total <= 0.0 {
        return Some(anchor);
    }
    Some((anchor + offset / total).rem_euclid(1.0))
}

fn signed_delta(from: f32, to: f32) -> f32 {
    let mut delta = (to - from).rem_euclid(1.0);
    if delta > 0.5 {
        delta -= 1.0;
    }
    if (delta.abs() - 0.5).abs() < 1.0e-3 {
        let forward = circular_distance((from + 0.25).rem_euclid(1.0), GREEN);
        let back = circular_distance((from - 0.25).rem_euclid(1.0), GREEN);
        delta = if forward <= back { 0.5 } else { -0.5 };
    }
    delta
}

fn circular_distance(from: f32, to: f32) -> f32 {
    let delta = (from - to).abs().rem_euclid(1.0);
    delta.min(1.0 - delta)
}

#[cfg(test)]
mod tests {
    use super::{GREEN, circular_distance, lab_from_hue, mean_hue, mix_hue};

    #[test]
    fn opposites_meet_at_green() {
        let from = GREEN - 0.25;
        let mixed = mix_hue(from, from + 0.5, 0.5);
        assert!(circular_distance(mixed, GREEN) < 1.0e-3, "{mixed}");
        let mean = mean_hue(&[(from, 1.0), (from + 0.5, 1.0)]).unwrap_or(0.0);
        assert!(circular_distance(mean, GREEN) < 1.0e-3, "{mean}");
    }

    #[test]
    fn the_mean_takes_the_short_way_round() {
        let mean = mean_hue(&[(0.95, 1.0), (0.05, 1.0)]).unwrap_or(0.5);
        assert!(circular_distance(mean, 0.0) < 1.0e-4, "{mean}");
        let heavy = mean_hue(&[(0.1, 3.0), (0.2, 1.0)]).unwrap_or(0.0);
        assert!((heavy - 0.125).abs() < 1.0e-4, "{heavy}");
    }

    #[test]
    fn every_hue_has_the_same_chroma() {
        for step in 0..12 {
            let lab = lab_from_hue(f32::from(u8::try_from(step).unwrap_or(0)) / 12.0);
            let chroma = lab[1].hypot(lab[2]);
            assert!((chroma - 0.2).abs() < 1.0e-4, "{chroma}");
        }
    }
}
