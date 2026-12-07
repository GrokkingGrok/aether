// SPDX-License-Identifier: GPL-2.0-or-later

//! Listens to whatever is playing through the default `PipeWire` sink and
//! publishes band levels.
//!
//! Capture is a native `PipeWire` stream on the default sink's monitor, asking
//! for 48 kHz stereo float so `PipeWire` does any resampling and downmixing.
//! Analysis runs right in the stream's process callback, which is not a
//! realtime thread. If the native stream cannot start, `pw-record` is the
//! fallback. Either way, a lost connection is retried every few seconds.

mod native;
mod record;

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use aether_bands::{Analyzer, BAND_COUNT, BandFeed, BandFrame};

/// The sample rate capture asks for.
pub const RATE: u32 = 48_000;

/// How capture is going, for the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Connecting.
    Starting,
    /// Listening through a native `PipeWire` stream.
    PipeWire,
    /// Listening through `pw-record`.
    Recorder,
    /// Not listening, and why. It retries on its own.
    Failed(String),
}

impl Status {
    /// A short line for the panel.
    #[must_use]
    pub fn describe(&self) -> Cow<'static, str> {
        match self {
            Self::Starting => Cow::Borrowed("Connecting to PipeWire"),
            Self::PipeWire => Cow::Borrowed("Listening to the default output"),
            Self::Recorder => Cow::Borrowed("Listening through pw-record"),
            Self::Failed(reason) => Cow::Owned(format!("Not listening: {reason}")),
        }
    }
}

const TAG_STARTING: u8 = 0;
const TAG_PIPEWIRE: u8 = 1;
const TAG_RECORDER: u8 = 2;
const TAG_FAILED: u8 = 3;

/// State shared between the listener and its thread.
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// Lock-free mirror of the status variant; `TAG_FAILED` falls back to `status`.
    status_tag: AtomicU8,
    status: Mutex<Option<Status>>,
    /// Stops whichever capture is running right now.
    interrupt: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Shared {
    fn set_status(&self, status: Status) {
        let tag = match &status {
            Status::Starting => TAG_STARTING,
            Status::PipeWire => TAG_PIPEWIRE,
            Status::Recorder => TAG_RECORDER,
            Status::Failed(_) => TAG_FAILED,
        };
        *self.status.lock().unwrap_or_else(PoisonError::into_inner) = Some(status);
        self.status_tag.store(tag, Ordering::Release);
    }

    fn status(&self) -> Status {
        match self.status_tag.load(Ordering::Acquire) {
            TAG_STARTING => Status::Starting,
            TAG_PIPEWIRE => Status::PipeWire,
            TAG_RECORDER => Status::Recorder,
            _ => self
                .status
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
                .unwrap_or(Status::Starting),
        }
    }

    fn set_interrupt(&self, interrupt: Option<Box<dyn FnOnce() + Send>>) {
        *self.interrupt.lock().unwrap_or_else(PoisonError::into_inner) = interrupt;
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

/// Capture running on its own thread. Dropping it stops capture.
pub struct Listener {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// Starts listening, publishing into `feed`.
    ///
    /// # Panics
    /// The thread could not be spawned.
    #[must_use]
    pub fn start(feed: BandFeed) -> Self {
        let shared = Arc::new(Shared::default());
        shared.set_status(Status::Starting);
        let thread_shared = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("aether-audio".to_owned())
            .spawn(move || listen(&thread_shared, &feed))
            .expect("the audio thread starts");
        Self { shared, thread: Some(thread) }
    }

    /// How capture is going.
    #[must_use]
    pub fn status(&self) -> Status {
        self.shared.status()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(interrupt) =
            self.shared.interrupt.lock().unwrap_or_else(PoisonError::into_inner).take()
        {
            interrupt();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

const RETRY: Duration = Duration::from_secs(3);

fn listen(shared: &Shared, feed: &BandFeed) {
    while !shared.stopping() {
        let native = native::run(shared, feed);
        if shared.stopping() {
            break;
        }
        let reason = match native {
            Ok(()) => "the PipeWire stream ended".to_owned(),
            Err(error) => error,
        };
        let recorded = record::run(shared, feed);
        if shared.stopping() {
            break;
        }
        let reason = match recorded {
            Ok(()) => reason,
            Err(error) => format!("{reason}; {error}"),
        };
        shared.set_status(Status::Failed(reason));
        let mut waited = Duration::ZERO;
        while waited < RETRY && !shared.stopping() {
            std::thread::sleep(Duration::from_millis(100));
            waited += Duration::from_millis(100);
        }
    }
}

/// Turns interleaved samples of any channel count into band frames.
struct Pipeline {
    analyzer: Analyzer,
    rate: u32,
    stereo: Vec<f32>,
}

impl Pipeline {
    fn new(rate: u32) -> Self {
        Self { analyzer: Analyzer::new(rate.max(8_000)), rate, stereo: Vec::new() }
    }

    fn set_rate(&mut self, rate: u32) {
        if rate >= 8_000 && rate != self.rate {
            *self = Self::new(rate);
        }
    }

    fn push(&mut self, channels: usize, samples: &[f32], feed: &BandFeed) {
        let stereo: &[f32] = if channels == 2 {
            samples
        } else {
            to_stereo(channels, samples, &mut self.stereo);
            &self.stereo
        };
        let mut latest: Option<BandFrame> = None;
        let mut hits = [0.0_f32; BAND_COUNT];
        self.analyzer.push_stereo(stereo, |frame| {
            for (held, hit) in hits.iter_mut().zip(frame.hit) {
                *held = held.max(hit);
            }
            latest = Some(frame);
        });
        if let Some(mut frame) = latest {
            frame.hit = hits;
            feed.publish(&frame);
        }
    }
}

/// Averages any layout into dual mono. The analyzer listens in mono anyway.
fn to_stereo(channels: usize, samples: &[f32], out: &mut Vec<f32>) {
    out.clear();
    if channels == 0 {
        return;
    }
    #[allow(clippy::cast_precision_loss)]
    let scale = 1.0 / channels as f32;
    for frame in samples.chunks_exact(channels) {
        let mean = frame.iter().sum::<f32>() * scale;
        out.extend([mean, mean]);
    }
}

#[cfg(test)]
mod tests {
    use super::{Status, to_stereo};

    #[test]
    fn any_layout_folds_to_dual_mono() {
        let mut out = Vec::new();
        to_stereo(1, &[0.5, -0.5], &mut out);
        assert_eq!(out, vec![0.5, 0.5, -0.5, -0.5]);
        to_stereo(4, &[1.0, 0.0, 0.0, 1.0], &mut out);
        assert_eq!(out, vec![0.5, 0.5]);
        to_stereo(0, &[1.0], &mut out);
        assert_eq!(out, [] as [f32; 0]);
    }

    #[test]
    fn statuses_read_as_sentences() {
        assert_eq!(Status::PipeWire.describe(), "Listening to the default output");
        assert!(Status::Failed("no PipeWire".to_owned()).describe().ends_with("no PipeWire"));
    }
}
