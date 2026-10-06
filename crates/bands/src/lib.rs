// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Ten octave bands that level themselves, plus hits.
//!
//! [`Analyzer`] filters stereo audio into ten one-octave bands and reads each
//! as a `level` from 0 to 1 and a `hit` from 0 to 1, 240 times a second.
//! [`BandFeed`] carries those frames to the frame loop without losing hits.
//! What a pill in the panel shows is exactly a [`BandFrame`].

mod analyzer;
mod feed;
mod filter;

pub use analyzer::{Analyzer, TICK_HZ};
pub use feed::BandFeed;

/// How many bands there are.
pub const BAND_COUNT: usize = 10;

/// Center of each band in hertz, from low to high. Each band spans one octave.
pub const CENTERS_HZ: [f32; BAND_COUNT] =
    [30.0, 60.0, 119.0, 238.0, 475.0, 947.0, 1_900.0, 3_800.0, 7_500.0, 15_000.0];

/// Short labels for the band centers, as the panel shows them.
pub const LABELS: [&str; BAND_COUNT] = [
    "30 Hz", "60 Hz", "119 Hz", "238 Hz", "475 Hz", "947 Hz", "1.9 kHz", "3.8 kHz", "7.5 kHz",
    "15 kHz",
];

/// One analysis tick.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BandFrame {
    /// How full each band is, from 0 (silent) to 1 (as loud as the mix has
    /// recently been, after the usual tilt toward the lows is undone).
    pub level: [f32; BAND_COUNT],
    /// How suddenly each band just rose, from 0 to 1.
    pub hit: [f32; BAND_COUNT],
}
