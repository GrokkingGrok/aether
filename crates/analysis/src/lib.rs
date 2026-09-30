// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Turns stereo samples into a [`FeatureFrame`] whose size follows the sound.
//!
//! Quiet events stay small, louder events of the same kind grow, and a slow
//! level rider keeps a soft recording and a hot master in a usable range
//! without flattening the contrast inside a song.

mod analyzer;
mod emphasis;
mod frame;

pub use analyzer::{Analyzer, FFT_LEN, HOP_LEN};
pub use emphasis::Emphasis;
pub use frame::{AnalysisParams, Bands, FeatureFrame, NOMINAL_LOUDNESS};
