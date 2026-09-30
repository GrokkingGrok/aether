// SPDX-License-Identifier: GPL-2.0-or-later

//! Scale, evaporation, folds, core light, and the drifting camera.
//!
//! These are pure functions of one [`FeatureFrame`]. The running simulation
//! adds the burst and the puffs on top.

use aether_analysis::FeatureFrame;

use crate::vec3::{Vec3, positive};

/// Resting size of the body.
///
/// Silence sits near `0.55`. Loudness and bass grow it, continuously with the
/// envelope. The result stays inside `0.35..=2.4`.
#[must_use]
pub fn body_scale(frame: &FeatureFrame) -> f32 {
    let low = positive(frame.bands.bass) + positive(frame.bands.sub) * 0.35;
    let scale = 0.55 + positive(frame.loudness) * 4.0 + low * 0.55;
    scale.clamp(0.35, 2.4)
}

/// How hard air and high-mid strip the surface.
///
/// Zero leaves the smoke intact. The result stays inside `0..=1.6`. The shader
/// keeps `1 - evaporation * 0.45` of the density, and the simulation turns
/// that lost mass into gas.
#[must_use]
pub fn evaporation(frame: &FeatureFrame) -> f32 {
    let stripped = positive(frame.bands.air) * 0.62 + positive(frame.bands.high_mid) * 0.48;
    stripped.clamp(0.0, 1.6)
}

/// Filament frequency along the tunnel.
///
/// Mids move it the most. Low-mid adds a slower change. Silence is `1`.
#[must_use]
pub fn folds(frame: &FeatureFrame) -> f32 {
    1.0 + positive(frame.bands.mid) * 1.8 + positive(frame.bands.low_mid) * 0.4
}

/// Core brightness before the onset burst.
///
/// Bass leads. Sub adds a smaller share.
#[must_use]
pub fn core_light(frame: &FeatureFrame) -> f32 {
    positive(frame.bands.bass) + positive(frame.bands.sub) * 0.5
}

/// Cap on how far the smoke's pour eases, in world units.
///
/// The camera distance stays outside this cap. The visible tunnel is larger
/// and can leave the frame. It is not clipped to this cap.
pub const MAX_ARM: f32 = 4.2;

/// Camera distance. The eye stays outside [`MAX_ARM`].
const CAMERA_DISTANCE: f32 = 6.1;

/// How far the smoke wants to pour for this frame.
///
/// Silence stays short. Bass, sub, and loudness push the target out, and the
/// simulation eases toward it so a falling low end draws the smoke back in.
/// The result stays at or below [`MAX_ARM`].
#[must_use]
pub fn arm_target(frame: &FeatureFrame) -> f32 {
    let drive = positive(frame.bands.bass) * 0.85
        + positive(frame.loudness) * 2.4
        + positive(frame.bands.sub) * 0.45;
    (0.28 + drive * 1.7).min(MAX_ARM)
}

/// Low-frequency onset. Sub, bass, and low-mid. A stronger value is a larger kick.
#[must_use]
pub fn major_onset(frame: &FeatureFrame) -> f32 {
    let onset = &frame.onset;
    positive(onset.sub) + positive(onset.bass) + positive(onset.low_mid)
}

/// Higher onset. Mid, high-mid, and air. Same units as [`major_onset`], smaller kicks.
#[must_use]
pub fn minor_onset(frame: &FeatureFrame) -> f32 {
    let onset = &frame.onset;
    positive(onset.mid) + positive(onset.high_mid) + positive(onset.air)
}

/// Eye position for a slow drift around the origin.
///
/// `motion` scales the drift. Zero keeps the eye where it is at any `time`.
/// The camera looks at the origin with up as positive Y. It is not a flown
/// camera. The eye stays outside [`MAX_ARM`]. The tunnel is drawn past that
/// cap and can surround the view.
#[must_use]
pub fn camera_eye(time: f32, motion: f32) -> Vec3 {
    let turned = time * positive(motion);
    let yaw = 0.07 * turned;
    let elevation = 0.28 + (turned * 0.11).sin() * 0.04;
    let horizontal = CAMERA_DISTANCE * elevation.cos();
    Vec3::new(yaw.sin() * horizontal, CAMERA_DISTANCE * elevation.sin(), yaw.cos() * horizontal)
}

#[cfg(test)]
mod tests {
    use super::{MAX_ARM, arm_target, body_scale, camera_eye, core_light, evaporation, folds};
    use aether_analysis::{Bands, FeatureFrame};

    fn frame(bands: Bands, loudness: f32) -> FeatureFrame {
        FeatureFrame { bands, loudness, ..FeatureFrame::default() }
    }

    #[test]
    fn scale_tracks_loudness_and_bass() {
        let quiet = body_scale(&FeatureFrame::default());
        let loud = frame(Bands::default(), 0.25);
        let bass = frame(Bands { bass: 1.0, ..Bands::default() }, 0.0);
        assert!(body_scale(&loud) > quiet, "loud {} quiet {quiet}", body_scale(&loud));
        assert!(body_scale(&bass) > quiet, "bass {} quiet {quiet}", body_scale(&bass));
        let both = frame(Bands { bass: 1.0, ..Bands::default() }, 0.25);
        assert!(body_scale(&both) > body_scale(&loud));
        assert!(body_scale(&both) > body_scale(&bass));
        assert!(body_scale(&both) < 2.4);
    }

    #[test]
    fn evaporation_tracks_air_and_high_mid() {
        let none = evaporation(&FeatureFrame::default());
        assert!(none < 1.0e-6, "{none}");
        let air = frame(Bands { air: 1.0, ..Bands::default() }, 0.0);
        let high_mid = frame(Bands { high_mid: 1.0, ..Bands::default() }, 0.0);
        assert!(evaporation(&air) > none);
        assert!(evaporation(&high_mid) > none);
        let both = frame(Bands { air: 1.0, high_mid: 1.0, ..Bands::default() }, 0.0);
        assert!(evaporation(&both) > evaporation(&air));
        assert!(evaporation(&both) > evaporation(&high_mid));
    }

    #[test]
    fn folds_track_mids() {
        let rest = folds(&FeatureFrame::default());
        let mid = frame(Bands { mid: 1.0, ..Bands::default() }, 0.0);
        assert!(folds(&mid) > rest, "mid {} rest {rest}", folds(&mid));
    }

    #[test]
    fn the_core_follows_bass() {
        let dark = core_light(&FeatureFrame::default());
        let bass = frame(Bands { bass: 1.0, ..Bands::default() }, 0.0);
        assert!(core_light(&bass) > dark);
    }

    #[test]
    fn the_camera_stays_outside_the_body() {
        let eye = camera_eye(0.0, 1.0);
        let scale = body_scale(&FeatureFrame::default());
        assert!(eye.length() > scale + 0.5, "eye {} scale {scale}", eye.length());
        assert!(eye.length() > 2.4 + 0.5, "eye {}", eye.length());
        assert!(eye.length() > MAX_ARM + 0.5, "eye {} arm {MAX_ARM}", eye.length());
    }

    #[test]
    fn arms_reach_with_the_low_end_and_stay_capped() {
        let rest = arm_target(&FeatureFrame::default());
        let bass = frame(Bands { bass: 1.0, ..Bands::default() }, 0.0);
        assert!(arm_target(&bass) > rest + 0.5, "bass {} rest {rest}", arm_target(&bass));
        let heavy = frame(Bands { bass: 4.0, sub: 4.0, ..Bands::default() }, 2.0);
        assert!((arm_target(&heavy) - MAX_ARM).abs() < 1.0e-4, "{}", arm_target(&heavy));
        assert!(rest < body_scale(&FeatureFrame::default()));
    }

    #[test]
    fn motion_zero_holds_the_camera() {
        let at_start = camera_eye(0.0, 0.0);
        let later = camera_eye(5.0, 0.0);
        assert!((at_start.x - later.x).abs() < 1.0e-6, "{at_start:?} {later:?}");
        assert!((at_start.y - later.y).abs() < 1.0e-6, "{at_start:?} {later:?}");
        assert!((at_start.z - later.z).abs() < 1.0e-6, "{at_start:?} {later:?}");
        let moved = camera_eye(5.0, 1.0);
        let delta = (moved.x - at_start.x).abs() + (moved.z - at_start.z).abs();
        assert!(delta > 0.05, "{moved:?}");
    }
}
