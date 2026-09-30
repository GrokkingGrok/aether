// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Fullscreen visualizer with a hideable panel.
//!
//! The shell writes a hello line, then settings and quit lines, on stdin.
//! The panel writes a settings line on stdout when a control changes.
//! Escape closes the window. `S` hides and shows the panel.

mod accrete_pass;
mod app;
mod ferro_mesh;
mod ferro_pass;
mod gpu;
mod mesh;
mod meter;
mod nebula_mesh;
mod nebula_pass;
mod panel;
mod string_pass;

use std::io::{self, BufRead};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use aether_audio::Capture;
use aether_protocol::{DisplayInfo, HostMessage, Settings, decode_host_line};

fn main() {
    let inbox = spawn_stdin();
    let (settings, displays) = wait_for_hello(&inbox);
    let samples = spawn_capture();
    if app::run(settings, displays, inbox, samples).is_err() {
        std::process::exit(1);
    }
}

fn spawn_stdin() -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(line) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    eprintln!("aether: stdin: {error}");
                    break;
                }
            }
        }
    });
    rx
}

fn wait_for_hello(inbox: &Receiver<String>) -> (Settings, Vec<DisplayInfo>) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match inbox.recv_timeout(remaining.min(Duration::from_millis(50))) {
            Ok(line) => {
                if let Ok(HostMessage::Hello { settings, displays }) = decode_host_line(line.trim())
                {
                    return (settings.sanitized(), displays);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    (Settings::default(), Vec::new())
}

fn spawn_capture() -> Receiver<Vec<f32>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut capture = match Capture::open_default_monitor() {
            Ok(capture) => capture,
            Err(error) => {
                eprintln!("aether: capture unavailable: {error}");
                return;
            }
        };
        let mut buffer = vec![0.0_f32; 2048];
        loop {
            match capture.read_stereo(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    if tx.send(buffer[..count].to_vec()).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    eprintln!("aether: capture ended: {error}");
                    break;
                }
            }
        }
    });
    rx
}
