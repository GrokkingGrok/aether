// SPDX-License-Identifier: GPL-2.0-or-later

//! Rest pose, band displacement, lip separation, and the drifting camera.

use aether_analysis::FeatureFrame;

use crate::vec3::{Vec3, len_f32, positive};

/// Samples around the closed filament.
pub const SAMPLES: usize = 96;

/// One sample of the filament after displacement and lip separation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Center of the ribbon.
    pub position: Vec3,
    /// Direction along the strand, toward the next sample.
    pub tangent: Vec3,
    /// Outward direction in the plane of the loop.
    pub normal: Vec3,
    /// Ribbon up, perpendicular to the tangent and the normal.
    pub binormal: Vec3,
    /// Torsion of the ribbon around the tangent, in radians.
    pub twist: f32,
}

/// Centerline at `time` for `frame`.
///
/// `motion` scales the idle drift. Zero holds the rest pose still. Band energy
/// moves the line in proportion: bass and low-mid are the long bends, mids
/// twist that displacement, air adds a fine ripple, and width shears it.
/// The break is not part of this curve.
#[must_use]
pub fn centerline(time: f32, motion: f32, frame: &FeatureFrame) -> Vec<Vec3> {
    shape(time, motion, frame).into_iter().map(|sample| sample.position).collect()
}

/// Eye position for a slow drift around the origin.
///
/// `motion` scales the drift. Zero keeps the eye where it is at any `time`.
/// The camera looks at the origin with up as positive Y. It is not a flown camera.
#[must_use]
pub fn camera_eye(time: f32, motion: f32) -> Vec3 {
    let motion = motion.max(0.0);
    let yaw = 0.12 * time * motion;
    let elevation = 0.38 + (time * motion * 0.25).sin() * 0.06;
    let distance = 3.5 + (time * motion * 0.2).sin() * 0.1;
    let horizontal = distance * elevation.cos();
    Vec3::new(yaw.sin() * horizontal, distance * elevation.sin(), yaw.cos() * horizontal)
}

pub(crate) fn shape(time: f32, motion: f32, frame: &FeatureFrame) -> Vec<Sample> {
    let rest = rest_points(time, motion);
    let basis = frames_of(&rest);
    let positions = displace(&rest, &basis, time, frame);
    let mut samples = frames_of(&positions);
    write_twist(&mut samples, frame);
    samples
}

pub(crate) fn separate_lips(samples: &[Sample], break_at: f32, gap: f32) -> Vec<Sample> {
    let len = samples.len().max(1);
    samples
        .iter()
        .enumerate()
        .map(|(index, sample)| {
            let delta = wrap_signed(len_f32(index) / len_f32(len) - break_at);
            let mut next = *sample;
            next.position = sample.position.add(sample.binormal.scale(lip_window(delta) * gap));
            next
        })
        .collect()
}

fn rest_points(time: f32, motion: f32) -> Vec<Vec3> {
    let drift = time * motion.max(0.0);
    (0..SAMPLES)
        .map(|index| {
            let angle = angle_at(index, SAMPLES) + drift * 0.15;
            let radius = 0.92 + (drift * 0.37).sin() * 0.06;
            let y = (angle * 2.0 + drift * 0.4).sin() * 0.1;
            Vec3::new(angle.cos() * radius, y, angle.sin() * radius * 0.72)
        })
        .collect()
}

fn displace(rest: &[Vec3], basis: &[Sample], time: f32, frame: &FeatureFrame) -> Vec<Vec3> {
    let drive = positive(frame.bands.bass) + positive(frame.bands.low_mid);
    let air = positive(frame.bands.air);
    let mid = positive(frame.bands.mid);
    let width = positive(frame.width);
    rest.iter()
        .enumerate()
        .zip(basis)
        .map(|((index, point), sample)| {
            let angle = angle_at(index, rest.len());
            let bend = sample.binormal.scale((angle * 2.0).sin() * drive * 0.42);
            let ripple = sample.binormal.scale((angle * 11.0 + time * 3.0).sin() * air * 0.1);
            let shear = Vec3::new(0.0, angle.sin() * width * 0.18, angle.cos() * width * 0.12);
            let offset = bend.add(ripple).add(shear);
            let twist = mid * (angle * 3.0).sin() * 1.1;
            point.add(offset.rotate_around(sample.tangent, twist))
        })
        .collect()
}

fn write_twist(samples: &mut [Sample], frame: &FeatureFrame) {
    let mid = positive(frame.bands.mid);
    let width = positive(frame.width);
    let len = samples.len();
    for (index, sample) in samples.iter_mut().enumerate() {
        let angle = angle_at(index, len);
        sample.twist = mid * (angle * 3.0).sin() * 0.9 + width * 0.35;
    }
}

fn frames_of(points: &[Vec3]) -> Vec<Sample> {
    points
        .iter()
        .enumerate()
        .map(|(index, position)| {
            let tangent = tangent_at(points, index);
            let radial =
                if position.length() > 1.0e-4 { *position } else { Vec3::new(1.0, 0.0, 0.0) };
            let mut normal = radial.sub(tangent.scale(radial.dot(tangent))).normalize_or_zero();
            if normal.length() <= 1.0e-6 {
                normal = Vec3::new(0.0, 1.0, 0.0);
            }
            let binormal = tangent.cross(normal).normalize_or_zero();
            Sample { position: *position, tangent, normal, binormal, twist: 0.0 }
        })
        .collect()
}

fn tangent_at(points: &[Vec3], index: usize) -> Vec3 {
    let len = points.len().max(1);
    let prev = points[(index + len - 1) % len];
    let next = points[(index + 1) % len];
    next.sub(prev).normalize_or_zero()
}

fn angle_at(index: usize, len: usize) -> f32 {
    len_f32(index) / len_f32(len.max(1)) * std::f32::consts::TAU
}

fn wrap_signed(delta: f32) -> f32 {
    (delta + 0.5).rem_euclid(1.0) - 0.5
}

fn lip_window(delta: f32) -> f32 {
    const WIDTH: f32 = 0.07;
    let distance = delta.abs();
    if distance >= WIDTH || distance == 0.0 {
        return 0.0;
    }
    let t = 1.0 - distance / WIDTH;
    let smooth = t * t * (3.0 - 2.0 * t);
    delta.signum() * smooth
}

#[cfg(test)]
mod tests {
    use super::{camera_eye, centerline};
    use crate::vec3::len_f32;
    use aether_analysis::FeatureFrame;

    #[test]
    fn bass_and_low_mid_move_the_strand_farther_than_silence() {
        let time = 1.25;
        let silence = centerline(time, 1.0, &FeatureFrame::default());
        let mut loud = FeatureFrame::default();
        loud.bands.bass = 1.0;
        loud.bands.low_mid = 1.0;
        let bent = centerline(time, 1.0, &loud);
        let mean =
            silence.iter().zip(&bent).map(|(quiet, moved)| quiet.distance(*moved)).sum::<f32>()
                / len_f32(silence.len().max(1));
        assert!(mean > 0.2, "{mean}");
    }

    #[test]
    fn zero_motion_holds_the_pose_and_the_camera() {
        let start = centerline(0.0, 0.0, &FeatureFrame::default());
        let later = centerline(5.0, 0.0, &FeatureFrame::default());
        let drift = start.iter().zip(&later).map(|(a, b)| a.distance(*b)).fold(0.0_f32, f32::max);
        assert!(drift < 1.0e-4, "{drift}");
        let eye = camera_eye(0.0, 0.0);
        assert!(eye.distance(camera_eye(5.0, 0.0)) < 1.0e-5);
        assert!(eye.distance(camera_eye(5.0, 1.0)) > 0.05);
    }
}
