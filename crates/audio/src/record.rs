// SPDX-License-Identifier: GPL-2.0-or-later

//! The fallback: `pw-record` on the default sink's monitor.

use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};

use aether_bands::BandFeed;
use nix::sys::prctl;
use nix::sys::signal::Signal;

use crate::{Pipeline, RATE, Shared, Status};

/// Captures until stopped or the recorder exits.
pub(crate) fn run(shared: &Shared, feed: &BandFeed) -> Result<(), String> {
    let mut command = Command::new("pw-record");
    command
        .args(["--media-category", "Capture", "-P", "stream.capture.sink=true"])
        .args([
            "--rate",
            &RATE.to_string(),
            "--channels",
            "2",
            "--format",
            "f32",
            "--latency",
            "10ms",
            "--raw",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // SAFETY: `pre_exec` runs in the forked child, before `exec`, with no
    // other threads. `set_pdeathsig` is one syscall asking the kernel to
    // deliver SIGTERM to this child if the parent dies, so recording stops
    // when Aether is killed.
    unsafe {
        command.pre_exec(|| prctl::set_pdeathsig(Signal::SIGTERM).map_err(io::Error::other));
    }
    let mut child =
        command.spawn().map_err(|error| format!("pw-record did not start ({error})"))?;
    let mut stdout = child.stdout.take().ok_or("pw-record has no output")?;
    let child = Arc::new(Mutex::new(child));
    let killer = Arc::clone(&child);
    shared.set_interrupt(Some(Box::new(move || {
        let _ = killer.lock().unwrap_or_else(PoisonError::into_inner).kill();
    })));
    shared.set_status(Status::Recorder);

    let mut pipeline = Pipeline::new(RATE);
    let mut bytes = vec![0_u8; 4096];
    let mut pending = Vec::new();
    let mut samples = Vec::new();
    let result = loop {
        if shared.stopping() {
            break Ok(());
        }
        let read = match stdout.read(&mut bytes) {
            Ok(0) => break Err("pw-record stopped".to_owned()),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => break Err(format!("pw-record: {error}")),
        };
        pending.extend_from_slice(&bytes[..read]);
        let whole = pending.len() / 8 * 8;
        samples.clear();
        samples.extend(
            pending[..whole]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        );
        pending.drain(..whole);
        pipeline.push(2, &samples, feed);
    };
    shared.set_interrupt(None);
    let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = child.kill();
    let _ = child.wait();
    result
}
