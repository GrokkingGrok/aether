// SPDX-License-Identifier: GPL-2.0-or-later

//! Picture-only weights applied after analysis.
//!
//! A new axis is a field on [`Emphasis`], an entry in the protocol axis list,
//! a `GSettings` key, a field in `extension/protocol.js`, and a preferences row.
//! The default weight is 1. Mid is intentionally missing: it stays at full strength.

use crate::frame::{Bands, FeatureFrame};

/// Weights that scale a [`FeatureFrame`] for the picture.
///
/// `low` scales sub, bass, and low-mid, and the onsets of those bands.
/// `high` scales high-mid and air the same way. Mid is unchanged.
/// Centroid, flatness, width, and loudness stay raw, because they describe
/// the mix rather than a band the picture should turn up or down.
///
/// Weights are clamped to `0..=4` here so a future axis can use a wider range
/// than the current sliders without another code path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Emphasis {
    /// Weight for sub, bass, and low-mid.
    pub low: f32,
    /// Weight for high-mid and air.
    pub high: f32,
}

impl Default for Emphasis {
    fn default() -> Self {
        Self { low: 1.0, high: 1.0 }
    }
}

impl Emphasis {
    /// Returns `frame` with the band and onset weights applied.
    #[must_use]
    pub fn apply(self, frame: FeatureFrame) -> FeatureFrame {
        let low = self.low.clamp(0.0, 4.0);
        let high = self.high.clamp(0.0, 4.0);
        FeatureFrame {
            bands: scale_bands(frame.bands, low, high),
            onset: scale_bands(frame.onset, low, high),
            centroid: frame.centroid,
            flatness: frame.flatness,
            width: frame.width,
            loudness: frame.loudness,
        }
    }
}

fn scale_bands(bands: Bands, low: f32, high: f32) -> Bands {
    Bands {
        sub: bands.sub * low,
        bass: bands.bass * low,
        low_mid: bands.low_mid * low,
        mid: bands.mid,
        high_mid: bands.high_mid * high,
        air: bands.air * high,
    }
}

#[cfg(test)]
mod tests {
    use super::Emphasis;
    use crate::frame::{Bands, FeatureFrame};

    fn sample() -> FeatureFrame {
        FeatureFrame {
            bands: Bands { sub: 0.25, bass: 0.5, low_mid: 1.0, mid: 0.4, high_mid: 0.2, air: 0.1 },
            onset: Bands { sub: 0.25, bass: 0.5, low_mid: 1.0, mid: 0.4, high_mid: 0.2, air: 0.1 },
            centroid: 0.3,
            flatness: 0.2,
            width: 0.1,
            loudness: 0.5,
        }
    }

    #[test]
    fn low_and_high_scale_their_bands_and_onsets() {
        let scaled = Emphasis { low: 2.0, high: 0.0 }.apply(sample());
        assert!((scaled.bands.sub - 0.5).abs() < f32::EPSILON);
        assert!((scaled.bands.bass - 1.0).abs() < f32::EPSILON);
        assert!((scaled.bands.low_mid - 2.0).abs() < f32::EPSILON);
        assert!((scaled.bands.mid - 0.4).abs() < f32::EPSILON);
        assert!((scaled.bands.high_mid - 0.0).abs() < f32::EPSILON);
        assert!((scaled.bands.air - 0.0).abs() < f32::EPSILON);
        assert!((scaled.onset.bass - 1.0).abs() < f32::EPSILON);
        assert!((scaled.onset.mid - 0.4).abs() < f32::EPSILON);
        assert!((scaled.centroid - 0.3).abs() < f32::EPSILON);
        assert!((scaled.flatness - 0.2).abs() < f32::EPSILON);
        assert!((scaled.width - 0.1).abs() < f32::EPSILON);
        assert!((scaled.loudness - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn a_weight_above_four_clamps() {
        let scaled = Emphasis { low: 8.0, high: 1.0 }.apply(sample());
        assert!((scaled.bands.sub - 1.0).abs() < f32::EPSILON);
        assert!((scaled.bands.air - 0.1).abs() < f32::EPSILON);
    }
}
