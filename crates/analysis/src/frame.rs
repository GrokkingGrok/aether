// SPDX-License-Identifier: GPL-2.0-or-later

//! The numbers a frame of audio becomes, and the knobs that shape them.

/// Mean-square level the slow rider eases a recording toward.
///
/// `0.02` is about the mean square of music peaking near `0.2` on a float
/// stream. Sensitivity scales this target.
pub const NOMINAL_LOUDNESS: f32 = 0.02;

/// Mean-square energy of one frequency region, after the dynamics curve.
///
/// Zero is silence. The value grows with loudness and is not clipped at 1.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Bands {
    /// Energy below 60 Hz.
    pub sub: f32,
    /// Energy from 60 Hz up to 250 Hz.
    pub bass: f32,
    /// Energy from 250 Hz up to 500 Hz.
    pub low_mid: f32,
    /// Energy from 500 Hz up to 2 kHz.
    pub mid: f32,
    /// Energy from 2 kHz up to 6 kHz.
    pub high_mid: f32,
    /// Energy from 6 kHz up to the Nyquist frequency.
    pub air: f32,
}

impl Bands {
    /// The six bands from low to high, in the order of the field list.
    #[must_use]
    pub fn as_array(self) -> [f32; 6] {
        [self.sub, self.bass, self.low_mid, self.mid, self.high_mid, self.air]
    }

    pub(crate) fn map(self, mut f: impl FnMut(f32) -> f32) -> Self {
        Self {
            sub: f(self.sub),
            bass: f(self.bass),
            low_mid: f(self.low_mid),
            mid: f(self.mid),
            high_mid: f(self.high_mid),
            air: f(self.air),
        }
    }

    pub(crate) fn zip(self, other: Self, mut f: impl FnMut(f32, f32) -> f32) -> Self {
        Self {
            sub: f(self.sub, other.sub),
            bass: f(self.bass, other.bass),
            low_mid: f(self.low_mid, other.low_mid),
            mid: f(self.mid, other.mid),
            high_mid: f(self.high_mid, other.high_mid),
            air: f(self.air, other.air),
        }
    }
}

/// One analysis hop.
///
/// Band and onset values are mean-square energy after the level rider and,
/// for [`Self::bands`] only, after the dynamics curve. They stay proportional:
/// a louder version of the same sound produces a larger number, and a small
/// sound stays a small number.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FeatureFrame {
    /// Smoothed perceptual energy of each band.
    pub bands: Bands,
    /// Positive jump in linear band energy since the previous hop.
    ///
    /// A soft tick is a small onset. A hit is a large one. There is no beat gate.
    pub onset: Bands,
    /// Brightness from 0 (energy sits at the bottom of the spectrum) to 1
    /// (energy sits at the Nyquist frequency).
    pub centroid: f32,
    /// 0 when the spectrum is a pure tone, 1 when it is flat noise.
    pub flatness: f32,
    /// 0 when the channels match, 1 when they are opposite.
    pub width: f32,
    /// Average of the two channels' mean square, after the level rider.
    pub loudness: f32,
}

/// Knobs for [`crate::Analyzer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnalysisParams {
    /// Exponent applied to band energy. Values below 1 keep quiet sounds visible
    /// while still letting louder sounds grow further.
    pub gamma: f32,
    /// Scales the level rider's target. `1` aims at [`NOMINAL_LOUDNESS`].
    pub sensitivity: f32,
    /// Envelope release time constant, in seconds. Attack is a single hop.
    pub release_secs: f32,
    /// Level-rider time constant, in seconds.
    pub rider_secs: f32,
}

impl Default for AnalysisParams {
    fn default() -> Self {
        Self { gamma: 0.7, sensitivity: 1.0, release_secs: 0.25, rider_secs: 4.0 }
    }
}

pub(crate) fn perceptual(linear: Bands, gamma: f32) -> Bands {
    let gamma = gamma.clamp(0.05, 4.0);
    linear.map(|value| value.max(0.0).powf(gamma))
}

pub(crate) fn positive_change(previous: Bands, current: Bands) -> Bands {
    previous.zip(current, |old, new| (new - old).max(0.0))
}
