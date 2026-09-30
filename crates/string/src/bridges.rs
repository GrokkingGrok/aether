// SPDX-License-Identifier: GPL-2.0-or-later

//! Temporary links between non-adjacent samples that pass near each other.

use crate::vec3::{Vec3, u32_from_usize};

/// Samples at least this far apart along the loop may grow a bridge.
///
/// Neighbors never connect. Eight samples is far enough that a link reads as
/// the strand reaching for itself rather than as a doubled edge.
pub const MIN_SEPARATION: usize = 8;

/// How many of the strongest links a frame keeps.
const MAX_BRIDGES: usize = 10;

/// One temporary link between two samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bridge {
    /// Index of one end.
    pub a: u32,
    /// Index of the other end. Greater than `a` in the search order.
    pub b: u32,
    /// `1` when the samples touch, fading to `0` at the reach limit.
    pub strength: f32,
}

/// Distance at which samples with this much mid energy can still connect.
///
/// Mid `0` reaches `0.12`. Mid `1` reaches `0.62`. The rest loop's nearby
/// non-adjacent samples sit between those two, so the string connects while
/// mids are active and lets go as they fall.
#[must_use]
pub fn reach_for(mid: f32) -> f32 {
    0.12 + mid.max(0.0) * 0.5
}

/// Whether two samples should grow a bridge.
///
/// `index_gap` is the closed-loop separation, the shorter way around.
/// `distance` is the straight-line gap. Adjacent samples never bridge.
#[must_use]
pub fn bridge_forms(distance: f32, index_gap: usize, mid: f32) -> bool {
    index_gap >= MIN_SEPARATION && distance.is_finite() && distance <= reach_for(mid)
}

/// The strongest bridges among `points`, at most ten.
///
/// Recomputed from the current positions. Nothing persists between frames.
#[must_use]
pub fn bridges(points: &[Vec3], mid: f32) -> Vec<Bridge> {
    let mut found = Vec::new();
    let len = points.len();
    for left in 0..len {
        for right in (left + 1)..len {
            let gap = loop_gap(left, right, len);
            let distance = points[left].distance(points[right]);
            if !bridge_forms(distance, gap, mid) {
                continue;
            }
            let reach = reach_for(mid).max(1.0e-4);
            found.push(Bridge {
                a: u32_from_usize(left),
                b: u32_from_usize(right),
                strength: (1.0 - distance / reach).clamp(0.0, 1.0),
            });
        }
    }
    found.sort_by(|left, right| right.strength.total_cmp(&left.strength));
    found.truncate(MAX_BRIDGES);
    found
}

fn loop_gap(left: usize, right: usize, len: usize) -> usize {
    let delta = left.abs_diff(right);
    delta.min(len.saturating_sub(delta))
}

#[cfg(test)]
mod tests {
    use super::{bridge_forms, bridges};
    use crate::vec3::{Vec3, len_f32};

    fn almost_touching() -> Vec<Vec3> {
        let mut points = Vec::with_capacity(32);
        for index in 0..32 {
            let angle = len_f32(index) / 32.0 * std::f32::consts::TAU;
            points.push(Vec3::new(angle.cos() * 2.0, 0.0, angle.sin() * 2.0));
        }
        points[16] = points[0].add(Vec3::new(0.2, 0.0, 0.0));
        points
    }

    #[test]
    fn higher_mids_bridge_nearby_non_adjacent_samples() {
        let points = almost_touching();
        assert_eq!(loop_gap_of_interest(), 16);
        assert!(!bridge_forms(0.2, 16, 0.0), "mid 0 reaches 0.12, short of 0.2");
        assert!(bridge_forms(0.2, 16, 1.0), "mid 1 reaches 0.62");
        assert!(
            bridges(&points, 0.0).iter().all(|bridge| !is_pair(bridge.a, bridge.b)),
            "low mids do not connect the pair"
        );
        assert!(
            bridges(&points, 1.0).iter().any(|bridge| is_pair(bridge.a, bridge.b)),
            "higher mids connect samples that pass within reach"
        );
    }

    #[test]
    fn adjacent_samples_never_bridge() {
        assert!(!bridge_forms(0.0, 1, 1.0));
    }

    fn loop_gap_of_interest() -> usize {
        super::loop_gap(0, 16, 32)
    }

    fn is_pair(a: u32, b: u32) -> bool {
        (a, b) == (0, 16) || (a, b) == (16, 0)
    }
}
