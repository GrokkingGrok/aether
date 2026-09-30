// SPDX-License-Identifier: GPL-2.0-or-later

//! `pw-record` aimed at the default sink, plus the parsing that chooses it.

use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};

use nix::sys::prctl;
use nix::sys::signal::Signal;

use crate::mix::fold_interleaved;

/// A sink the capture should follow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SinkInfo {
    /// `PipeWire` node name, suitable for `pw-record --target`.
    pub name: String,
    /// Channel count reported by `pactl`, usually 2 or 4.
    pub channels: u16,
}

/// Why capture could not start or continue.
#[derive(Debug)]
pub enum CaptureError {
    /// `pactl` or `pw-record` could not be spawned, or a read failed.
    Io(io::Error),
    /// The default sink line could not be parsed.
    Sink(String),
    /// The recorder exited or stopped producing bytes.
    Ended,
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "audio command failed: {error}"),
            Self::Sink(detail) => write!(formatter, "default sink: {detail}"),
            Self::Ended => write!(formatter, "audio capture ended"),
        }
    }
}

impl std::error::Error for CaptureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Sink(_) | Self::Ended => None,
        }
    }
}

impl From<io::Error> for CaptureError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Reads the channel count from one `pactl list sinks short` line.
///
/// Columns are separated by tabs: id, name, driver, `s32le 4ch 48000Hz`, state.
#[must_use]
pub fn parse_sink_channels(short_line: &str) -> Option<u16> {
    let spec = short_line.split('\t').nth(3)?;
    spec.split_whitespace().find_map(|token| token.strip_suffix("ch")?.parse().ok())
}

/// Name column of a `pactl list sinks short` line.
#[must_use]
pub fn sink_name(short_line: &str) -> Option<&str> {
    let name = short_line.split('\t').nth(1)?;
    if name.is_empty() { None } else { Some(name) }
}

/// Resolves the current default sink.
///
/// # Errors
/// `pactl` failed, or its output did not name a sink.
pub fn default_sink() -> Result<SinkInfo, CaptureError> {
    let default = command_stdout(&["get-default-sink"])?;
    let name = default.trim().to_owned();
    if name.is_empty() {
        return Err(CaptureError::Sink("pactl returned an empty name".to_owned()));
    }
    let listing = command_stdout(&["list", "sinks", "short"])?;
    let channels = listing
        .lines()
        .find_map(|line| (sink_name(line)? == name).then(|| parse_sink_channels(line))?)
        .unwrap_or(2);
    Ok(SinkInfo { name, channels })
}

/// A live monitor of one sink.
///
/// Dropping the value kills `pw-record`. If this process is killed outright,
/// the child still receives `SIGTERM` via `PR_SET_PDEATHSIG`.
pub struct Capture {
    child: Child,
    channels: u16,
    pending: Vec<u8>,
}

impl Capture {
    /// Starts recording `sink`.
    ///
    /// # Errors
    /// `pw-record` could not be spawned.
    pub fn start(sink: &SinkInfo) -> Result<Self, CaptureError> {
        let channels = recorded_channels(sink.channels);
        let mut command = Command::new("pw-record");
        command
            .arg("--media-category")
            .arg("Capture")
            .arg("-P")
            .arg("stream.capture.sink=true")
            .arg("--target")
            .arg(&sink.name)
            .arg("--rate")
            .arg("48000")
            .arg("--channels")
            .arg(channels.to_string())
            .arg("--channel-map")
            .arg(channel_map(channels))
            .arg("--format")
            .arg("f32")
            .arg("--latency")
            .arg("20ms")
            .arg("--raw")
            .arg("-")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // SAFETY: `pre_exec` runs in the forked child, before `exec`, with no
        // other threads. `set_pdeathsig` is one syscall asking the kernel to
        // deliver SIGTERM to this child if the parent dies, so recording stops
        // when Aether is killed.
        unsafe {
            command.pre_exec(|| {
                prctl::set_pdeathsig(Signal::SIGTERM).map_err(io::Error::other)?;
                Ok(())
            });
        }
        let child = command.spawn()?;
        if child.stdout.is_none() {
            return Err(CaptureError::Sink("pw-record stdout was not piped".to_owned()));
        }
        Ok(Self { child, channels, pending: Vec::new() })
    }

    /// Opens the current default sink.
    ///
    /// # Errors
    /// The sink could not be resolved, or `pw-record` failed to start.
    pub fn open_default_monitor() -> Result<Self, CaptureError> {
        Self::start(&default_sink()?)
    }

    /// Channel count being recorded, before the stereo fold.
    #[must_use]
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Reads interleaved stereo into `dst`, which must be an even length.
    ///
    /// The recorder blocks until a full buffer is available.
    ///
    /// # Errors
    /// The recorder closed its output or a read failed.
    pub fn read_stereo(&mut self, dst: &mut [f32]) -> Result<usize, CaptureError> {
        let frames = dst.len() / 2;
        if frames == 0 {
            return Ok(0);
        }
        let channels = usize::from(self.channels);
        let raw_samples = frames.saturating_mul(channels);
        let byte_count = raw_samples.saturating_mul(std::mem::size_of::<f32>());
        self.fill_pending(byte_count)?;
        let mut raw = vec![0.0_f32; raw_samples];
        for (index, sample) in raw.iter_mut().enumerate() {
            let start = index.saturating_mul(std::mem::size_of::<f32>());
            let end = start + std::mem::size_of::<f32>();
            let bytes = self.pending.get(start..end).ok_or(CaptureError::Ended)?;
            let array: [u8; 4] = bytes.try_into().map_err(|_| CaptureError::Ended)?;
            *sample = f32::from_le_bytes(array);
        }
        self.pending.drain(..byte_count);
        let folded = fold_interleaved(self.channels, &raw);
        let count = folded.len().min(dst.len());
        dst[..count].copy_from_slice(&folded[..count]);
        Ok(count)
    }

    fn fill_pending(&mut self, bytes_needed: usize) -> Result<(), CaptureError> {
        let stdout = self.child.stdout.as_mut().ok_or(CaptureError::Ended)?;
        let mut chunk = [0_u8; 4096];
        while self.pending.len() < bytes_needed {
            let read = stdout.read(&mut chunk)?;
            if read == 0 {
                return Err(CaptureError::Ended);
            }
            self.pending.extend_from_slice(&chunk[..read]);
        }
        Ok(())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn recorded_channels(channels: u16) -> u16 {
    match channels {
        1 => 1,
        4 => 4,
        _ => 2,
    }
}

fn channel_map(channels: u16) -> &'static str {
    match channels {
        1 => "MONO",
        4 => "FL,FR,RL,RR",
        _ => "FL,FR",
    }
}

fn command_stdout(args: &[&str]) -> Result<String, CaptureError> {
    let output = Command::new("pactl").args(args).output()?;
    if !output.status.success() {
        return Err(CaptureError::Sink(format!(
            "pactl {} exited with {}",
            args.join(" "),
            output.status
        )));
    }
    String::from_utf8(output.stdout)
        .map_err(|_| CaptureError::Sink("pactl wrote bytes that are not UTF-8".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::{parse_sink_channels, sink_name};

    const LINE: &str =
        "53\talsa_output.pci-0000_c2_00.6.analog-surround-40\tPipeWire\ts32le 4ch 48000Hz\tRUNNING";

    #[test]
    fn parses_the_pactl_short_line() {
        assert_eq!(sink_name(LINE), Some("alsa_output.pci-0000_c2_00.6.analog-surround-40"));
        assert_eq!(parse_sink_channels(LINE), Some(4));
        assert_eq!(parse_sink_channels("no tabs here"), None);
    }
}
