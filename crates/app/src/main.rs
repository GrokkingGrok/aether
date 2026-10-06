// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Aether: a fullscreen music visualizer with its panel.
//!
//! ```text
//! aether [--windowed]
//! ```
//!
//! Run by the GNOME launcher, standard input carries a hello line with the
//! displays and a quit line. Run from a terminal, it fills the display saved
//! in `settings.toml`. Escape closes it; `S` hides and shows the panel.

mod app;
mod gpu;
mod panel;
mod screenshot;
mod settings;

use std::io::{BufRead, IsTerminal};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use aether_protocol::{DisplayInfo, HostMessage, decode_host_line};
use winit::event_loop::{ControlFlow, EventLoop};

fn main() {
    let mut windowed = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--windowed" => windowed = true,
            "--help" | "-h" => {
                println!(
                    "aether [--windowed]\n\nEscape closes Aether. S hides and shows the panel."
                );
                return;
            }
            other => {
                eprintln!("aether: unknown option {other}");
                std::process::exit(2);
            }
        }
    }

    let settings_path = settings::path();
    let settings = settings_path.as_deref().map(settings::load).unwrap_or_default();
    let (inbox, displays) = if std::io::stdin().is_terminal() {
        (None, Vec::new())
    } else {
        let inbox = read_stdin();
        let displays = wait_for_hello(&inbox);
        (Some(inbox), displays)
    };

    let event_loop = match EventLoop::new() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            eprintln!("aether: no display to open a window on: {error}");
            std::process::exit(1);
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = app::App::new(app::Launch { settings, settings_path, displays, inbox, windowed });
    if let Err(error) = event_loop.run_app(&mut app) {
        eprintln!("aether: {error}");
        std::process::exit(1);
    }
}

/// Lines from the launcher. A closed pipe reads as a quit.
fn read_stdin() -> Receiver<HostMessage> {
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("aether-stdin".to_owned())
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                match decode_host_line(line.trim()) {
                    Ok(message) => {
                        if sender.send(message).is_err() {
                            return;
                        }
                    }
                    Err(error) => eprintln!("aether: ignoring a launcher line: {error}"),
                }
            }
            let _ = sender.send(HostMessage::Quit);
        })
        .expect("the stdin thread starts");
    receiver
}

/// Waits briefly for the launcher's display list.
fn wait_for_hello(inbox: &Receiver<HostMessage>) -> Vec<DisplayInfo> {
    match inbox.recv_timeout(Duration::from_secs(1)) {
        Ok(HostMessage::Hello { displays }) => displays,
        Ok(HostMessage::Quit) => std::process::exit(0),
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Vec::new(),
    }
}
