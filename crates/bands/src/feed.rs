// SPDX-License-Identifier: GPL-2.0-or-later

//! The hand-off from the analysis thread to the frame loop.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::{BAND_COUNT, BandFrame};

/// After this long without a tick, readers see silence instead of the last frame.
const STALE: Duration = Duration::from_millis(250);

#[derive(Debug, Default)]
struct Shared {
    level: [f32; BAND_COUNT],
    hit: [f32; BAND_COUNT],
    updated: Option<Instant>,
}

/// Latest levels plus every hit since the last read.
///
/// The analysis thread calls [`Self::publish`] at the tick rate. The frame
/// loop calls [`Self::take`] once per frame. A hit between two frames is held
/// at its strongest until it is taken, so no hit is lost to frame timing.
#[derive(Debug, Clone, Default)]
pub struct BandFeed {
    shared: Arc<Mutex<Shared>>,
}

impl BandFeed {
    /// An empty feed.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores one analysis tick.
    pub fn publish(&self, frame: &BandFrame) {
        let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        shared.level = frame.level;
        for (held, hit) in shared.hit.iter_mut().zip(frame.hit) {
            *held = held.max(hit);
        }
        shared.updated = Some(Instant::now());
    }

    /// Returns `true` when recent audio has non-negligible level or hit energy,
    /// without consuming held hits.
    #[must_use]
    pub fn has_signal(&self) -> bool {
        let shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        if shared.updated.is_none_or(|at| at.elapsed() >= STALE) {
            return false;
        }
        shared.level.iter().any(|&v| v >= 1e-3) || shared.hit.iter().any(|&v| v >= 1e-3)
    }

    /// The latest levels and the strongest hit per band since the last call.
    ///
    /// Levels read as silence once the analysis thread has gone quiet.
    #[must_use]
    pub fn take(&self) -> BandFrame {
        let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        let fresh = shared.updated.is_some_and(|at| at.elapsed() < STALE);
        let frame = BandFrame {
            level: if fresh { shared.level } else { [0.0; BAND_COUNT] },
            hit: if fresh { shared.hit } else { [0.0; BAND_COUNT] },
        };
        shared.hit = [0.0; BAND_COUNT];
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::BandFeed;
    use crate::BandFrame;

    #[test]
    fn hits_wait_until_taken_and_only_once() {
        let feed = BandFeed::new();
        let mut frame = BandFrame::default();
        frame.hit[1] = 0.8;
        feed.publish(&frame);
        frame.hit[1] = 0.0;
        frame.level[1] = 0.5;
        feed.publish(&frame);
        let first = feed.take();
        assert!((first.hit[1] - 0.8).abs() < f32::EPSILON);
        assert!((first.level[1] - 0.5).abs() < f32::EPSILON);
        assert!(feed.take().hit[1].abs() < f32::EPSILON);
    }

    #[test]
    fn a_feed_that_never_ticked_reads_silent() {
        assert_eq!(BandFeed::new().take(), BandFrame::default());
    }
}
