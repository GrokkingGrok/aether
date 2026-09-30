// SPDX-License-Identifier: GPL-2.0-or-later

//! Listens to whatever is playing through the default `PipeWire` sink.
//!
//! Capture is a `pw-record` process aimed at that sink's monitor, so the crate
//! builds without `PipeWire` headers. Channel folding is local: a 4.0 frame keeps
//! rear-channel differences in the stereo image instead of letting the recorder
//! mix them away first.

mod capture;
mod mix;

pub use capture::{Capture, CaptureError, SinkInfo, default_sink, parse_sink_channels};
pub use mix::{downmix_surround40, fold_interleaved};
