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
use winit::event_loop::{ControlFlow, EventLoop, EventLoopProxy};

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

    let event_loop = match EventLoop::<HostMessage>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            eprintln!("aether: no display to open a window on: {error}");
            std::process::exit(1);
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);

    let displays = if std::io::stdin().is_terminal() {
        Vec::new()
    } else {
        let hello_rx = read_stdin(event_loop.create_proxy());
        wait_for_hello(&hello_rx)
    };

    let mut app = app::App::new(app::Launch { settings, settings_path, displays, windowed });
    if let Err(error) = event_loop.run_app(&mut app) {
        eprintln!("aether: {error}");
        std::process::exit(1);
    }
}

/// Lines from the launcher. The first line goes to `hello_tx` so startup can
/// pick the right display; later lines wake the event loop directly via `proxy`.
fn read_stdin(proxy: EventLoopProxy<HostMessage>) -> Receiver<HostMessage> {
    let (hello_tx, hello_rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("aether-stdin".to_owned())
        .spawn(move || {
            let mut hello_tx = Some(hello_tx);
            let mut forward = |message: HostMessage| -> bool {
                if let Some(tx) = hello_tx.take() {
                    if tx.send(message).is_ok() {
                        return true;
                    }
                    return false;
                }
                proxy.send_event(message).is_ok()
            };
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                match decode_host_line(line.trim()) {
                    Ok(message) => {
                        if !forward(message) {
                            return;
                        }
                    }
                    Err(error) => eprintln!("aether: ignoring a launcher line: {error}"),
                }
            }
            let _ = forward(HostMessage::Quit);
        })
        .expect("the stdin thread starts");
    hello_rx
}

/// Waits briefly for the launcher's display list.
fn wait_for_hello(hello_rx: &Receiver<HostMessage>) -> Vec<DisplayInfo> {
    match hello_rx.recv_timeout(Duration::from_secs(1)) {
        Ok(HostMessage::Hello { displays }) => displays,
        Ok(HostMessage::Quit) => std::process::exit(0),
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Vec::new(),
    }
}
