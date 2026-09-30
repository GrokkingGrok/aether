// SPDX-License-Identifier: GPL-2.0-or-later

//! Seeded drift directions and warp frequencies.
//!
//! The same audio into two seeds does not walk the same path. Frequencies are
//! perturbed around incommensurate bases so the fold does not land on a short loop.

use crate::vec3::Vec3;

/// Drift directions, warp multipliers, and the starting phase for one seed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pose {
    /// Three unit directions. The smoke pours along these and wanders later.
    pub limbs: [Vec3; 3],
    /// Per-limb multipliers on the gyroid. They stay away from simple ratios.
    pub freq: [f32; 3],
    /// Radian offset mixed into the warp.
    pub phase: f32,
}

/// Directions and frequencies for `seed`.
pub(crate) fn from_seed(seed: u32) -> Pose {
    Pose {
        limbs: [limb(seed, 0), limb(seed, 1), limb(seed, 2)],
        freq: [frequency(seed, 0), frequency(seed, 1), frequency(seed, 2)],
        phase: unit(seed, 9) * std::f32::consts::TAU,
    }
}

/// `xorshift` state for this seed. Zero is replaced so the generator can step.
pub(crate) fn rng_state(seed: u32) -> u32 {
    let mixed = mix(seed, 0);
    if mixed == 0 { 0xA3C5_9F17 } else { mixed }
}

fn limb(seed: u32, index: u32) -> Vec3 {
    let yaw = unit(seed, index * 2 + 1) * std::f32::consts::TAU;
    let z = unit(seed, index * 2 + 2) * 2.0 - 1.0;
    let ring = (1.0 - z * z).max(0.0).sqrt();
    let dir = Vec3::new(yaw.cos() * ring, yaw.sin() * ring, z);
    let turned = dir.rotate_around(Vec3::new(0.0, 1.0, 0.0), spread(index)).normalize_or_zero();
    if turned.length() > 0.0 { turned } else { Vec3::new(0.0, 1.0, 0.0) }
}

fn spread(index: u32) -> f32 {
    match index {
        1 => 2.094_395_2,
        2 => 4.188_790_4,
        _ => 0.0,
    }
}

fn frequency(seed: u32, index: u32) -> f32 {
    let base = match index {
        1 => 0.55,
        2 => 0.91,
        _ => 0.85,
    };
    base + unit(seed, 20 + index) * 0.7
}

fn unit(seed: u32, lane: u32) -> f32 {
    unit_from_bits(mix(seed, lane))
}

fn mix(seed: u32, lane: u32) -> u32 {
    let mut bits =
        seed.wrapping_mul(0x9E37_79B1).wrapping_add(lane.wrapping_mul(0x85EB_CA6B)) ^ 0xA3C5_9F17;
    bits ^= bits >> 16;
    bits = bits.wrapping_mul(0x7FEB_352D);
    bits ^= bits >> 15;
    bits = bits.wrapping_mul(0x846C_A68B);
    bits ^= bits >> 16;
    bits
}

#[allow(clippy::cast_precision_loss)]
fn unit_from_bits(bits: u32) -> f32 {
    (bits >> 8) as f32 / 16_777_216.0
}

#[cfg(test)]
mod tests {
    use super::from_seed;

    #[test]
    fn two_seeds_do_not_share_a_pose() {
        let first = from_seed(1);
        let second = from_seed(2);
        let freq = (0..3).map(|index| (first.freq[index] - second.freq[index]).abs()).sum::<f32>();
        assert!(freq > 0.05, "freq delta {freq}");
        let limbs = (first.limbs[0].x - second.limbs[0].x).abs()
            + (first.limbs[1].y - second.limbs[1].y).abs()
            + (first.limbs[2].z - second.limbs[2].z).abs();
        assert!(limbs > 0.05, "limb delta {limbs}");
        for limb in first.limbs {
            let length = limb.length();
            assert!((length - 1.0).abs() < 1.0e-4, "{length}");
        }
    }
}
