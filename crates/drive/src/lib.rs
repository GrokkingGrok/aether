// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Turns band levels and hits into the motion effects receive.
//!
//! The panel's band sliders, Punch, and Smoothness are applied here, once,
//! for every effect. An effect only sees [`Drives`]: per-band amounts that
//! are already weighted and smoothed. Effects add those up over time as
//! rates and impulses; nothing should map a drive straight to a position.

use aether_bands::{BAND_COUNT, BandFrame};
use serde::{Deserialize, Serialize};

/// The panel's Feel sliders.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feel {
    /// How hard sudden hits jolt the picture compared with steady sound,
    /// from 0 to 2. At 0 only sustained sound moves it.
    pub punch: f32,
    /// How slowly motion settles after a sound, from 0 (snappy) to 1 (smooth).
    pub smoothness: f32,
    /// How fast the effect travels on its own, from 0 to 2. Music adds on top.
    pub speed: f32,
    /// Bloom brightness, from 0 to 2.
    pub glow: f32,
}

impl Default for Feel {
    fn default() -> Self {
        Self { punch: 1.0, smoothness: 0.5, speed: 1.0, glow: 1.0 }
    }
}

impl Feel {
    /// The same values held to their ranges. Non-numbers become defaults.
    #[must_use]
    pub fn clamped(self) -> Self {
        let fallback = Self::default();
        Self {
            punch: within(self.punch, 0.0, 2.0, fallback.punch),
            smoothness: within(self.smoothness, 0.0, 1.0, fallback.smoothness),
            speed: within(self.speed, 0.0, 2.0, fallback.speed),
            glow: within(self.glow, 0.0, 2.0, fallback.glow),
        }
    }
}

/// How much the picture dances to each band, from 0 to 2. `1` is as heard.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Weights(pub [f32; BAND_COUNT]);

impl Default for Weights {
    fn default() -> Self {
        Self([1.0; BAND_COUNT])
    }
}

impl Weights {
    /// The highest a band slider goes.
    pub const MAX: f32 = 2.0;

    /// The same weights held to `0..=2`. Non-numbers become 1.
    #[must_use]
    pub fn clamped(self) -> Self {
        Self(self.0.map(|weight| within(weight, 0.0, Self::MAX, 1.0)))
    }
}

/// What one band contributes this frame, after its slider and the Feel.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Band {
    /// Smoothed sustained level times the band slider, from 0 to 2.
    pub level: f32,
    /// Decaying hit envelope times the band slider and Punch, from 0 to 4.
    pub hit: f32,
    /// A hit that started this frame, for one-shot events. Usually 0.
    pub strike: f32,
    /// `level + hit`: the band's total push, the usual thing to scale a rate by.
    pub push: f32,
}

/// Everything an effect learns about the music in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Drives {
    /// The ten bands, from 30 Hz to 15 kHz.
    pub bands: [Band; BAND_COUNT],
    /// Mean push across the bands. Near 0 in silence.
    pub energy: f32,
}

impl Drives {
    /// Band `index`, or a silent band when `index` is out of range.
    #[must_use]
    pub fn band(&self, index: usize) -> Band {
        self.bands.get(index).copied().unwrap_or_default()
    }
}

/// Holds the smoothing state between frames.
#[derive(Debug, Clone, Default)]
pub struct Driver {
    level: [f32; BAND_COUNT],
    hit: [f32; BAND_COUNT],
}

impl Driver {
    /// A driver that starts from silence.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Advances by `dt` seconds with the newest frame and the panel's sliders.
    pub fn step(&mut self, frame: &BandFrame, weights: &Weights, feel: &Feel, dt: f32) -> Drives {
        let feel = feel.clamped();
        let weights = weights.clamped();
        let dt = dt.clamp(0.0, 0.25);
        let smooth = feel.smoothness;
        let attack = follow_factor(dt, 0.012 + 0.07 * smooth);
        let release = follow_factor(dt, 0.05 + 0.75 * smooth);
        let fade = (-dt / (0.08 + 0.32 * smooth)).exp();
        let mut drives = Drives::default();
        for index in 0..BAND_COUNT {
            let level = frame.level[index].clamp(0.0, 1.0);
            let step = if level > self.level[index] { attack } else { release };
            self.level[index] += (level - self.level[index]) * step;
            let raw = frame.hit[index].clamp(0.0, 1.0);
            let faded = self.hit[index] * fade;
            let strike = (raw - faded).max(0.0);
            self.hit[index] = faded.max(raw);
            let weight = weights.0[index];
            let band = Band {
                level: self.level[index] * weight,
                hit: self.hit[index] * weight * feel.punch,
                strike: strike * weight * feel.punch,
                push: 0.0,
            };
            drives.bands[index] = Band { push: band.level + band.hit, ..band };
        }
        drives.energy = drives.bands.iter().map(|band| band.push).sum::<f32>() / band_count_f32();
        drives
    }
}

fn follow_factor(dt: f32, secs: f32) -> f32 {
    1.0 - (-dt / secs.max(1e-4)).exp()
}

fn within(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() { value.clamp(min, max) } else { fallback }
}

/// The band count is 10.
#[allow(clippy::cast_precision_loss)]
const fn band_count_f32() -> f32 {
    BAND_COUNT as f32
}

#[cfg(test)]
mod tests {
    use super::{Driver, Feel, Weights};
    use aether_bands::BandFrame;

    const DT: f32 = 1.0 / 60.0;

    fn loud() -> BandFrame {
        BandFrame { level: [0.8; 10], hit: [0.0; 10] }
    }

    fn settle(
        driver: &mut Driver,
        frame: &BandFrame,
        weights: &Weights,
        feel: &Feel,
    ) -> super::Drives {
        let mut drives = super::Drives::default();
        for _ in 0..240 {
            drives = driver.step(frame, weights, feel, DT);
        }
        drives
    }

    #[test]
    fn silence_drives_nothing() {
        let drives = settle(
            &mut Driver::new(),
            &BandFrame::default(),
            &Weights::default(),
            &Feel::default(),
        );
        assert!(drives.energy.abs() < 1e-6);
    }

    #[test]
    fn a_band_at_zero_percent_moves_nothing() {
        let mut weights = Weights::default();
        weights.0[2] = 0.0;
        let drives = settle(&mut Driver::new(), &loud(), &weights, &Feel::default());
        assert!(drives.band(2).push.abs() < 1e-6);
        assert!(drives.band(3).push > 0.7);
    }

    #[test]
    fn the_slider_scales_the_band() {
        let mut weights = Weights::default();
        weights.0[0] = 2.0;
        let drives = settle(&mut Driver::new(), &loud(), &weights, &Feel::default());
        assert!((drives.band(0).level - 2.0 * drives.band(1).level).abs() < 1e-3);
    }

    #[test]
    fn punch_zero_ignores_hits() {
        let mut driver = Driver::new();
        let feel = Feel { punch: 0.0, ..Feel::default() };
        let frame = BandFrame { level: [0.0; 10], hit: [1.0; 10] };
        let drives = driver.step(&frame, &Weights::default(), &feel, DT);
        assert!(drives.band(4).hit.abs() < 1e-6);
        assert!(drives.band(4).strike.abs() < 1e-6);
    }

    #[test]
    fn a_strike_fires_once_per_hit() {
        let mut driver = Driver::new();
        let mut frame = BandFrame::default();
        frame.hit[1] = 1.0;
        let first = driver.step(&frame, &Weights::default(), &Feel::default(), DT);
        let second = driver.step(&BandFrame::default(), &Weights::default(), &Feel::default(), DT);
        assert!(first.band(1).strike > 0.9);
        assert!(second.band(1).strike.abs() < 1e-6);
        assert!(second.band(1).hit > 0.5, "the envelope keeps decaying, not dropping");
    }

    #[test]
    fn smoother_settles_slower() {
        let measure = |smoothness: f32| {
            let feel = Feel { smoothness, ..Feel::default() };
            let mut driver = Driver::new();
            let _ = settle(&mut driver, &loud(), &Weights::default(), &feel);
            let mut drives = super::Drives::default();
            for _ in 0..12 {
                drives = driver.step(&BandFrame::default(), &Weights::default(), &feel, DT);
            }
            drives.band(5).level
        };
        assert!(measure(1.0) > measure(0.0) * 2.0);
    }

    #[test]
    fn out_of_range_settings_are_held_in_range() {
        let feel = Feel { punch: f32::NAN, smoothness: 9.0, speed: -1.0, glow: 3.0 }.clamped();
        assert_eq!(feel, Feel { punch: 1.0, smoothness: 1.0, speed: 0.0, glow: 2.0 });
        assert_eq!(Weights([5.0; 10]).clamped(), Weights([2.0; 10]));
    }
}
