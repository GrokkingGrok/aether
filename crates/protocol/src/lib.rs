// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Lines between the GNOME launcher and the app.
//!
//! The launcher starts `aether` with a pipe on standard input and writes one
//! JSON object per line: a [`HostMessage::Hello`] listing the displays, and a
//! [`HostMessage::Quit`] when the user turns Aether off. Settings belong to the
//! app, so nothing else crosses.

mod monitor;

pub use monitor::{DisplayInfo, ToolkitMonitor, select_monitor};
use serde::{Deserialize, Serialize};

/// A message from the launcher to the app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum HostMessage {
    /// The connected displays, in compositor order.
    Hello {
        /// Connected displays.
        displays: Vec<DisplayInfo>,
    },
    /// Close the app.
    Quit,
}

/// Parses one JSON line from the launcher.
///
/// # Errors
/// The line is not a [`HostMessage`].
pub fn decode_host_line(line: &str) -> Result<HostMessage, serde_json::Error> {
    serde_json::from_str(line)
}

/// Encodes a message as one JSON line, including the trailing newline.
///
/// # Errors
/// Serialization failed. The stock messages do not fail.
pub fn encode_host_line(message: &HostMessage) -> Result<String, serde_json::Error> {
    Ok(format!("{}\n", serde_json::to_string(message)?))
}

#[cfg(test)]
mod tests {
    use super::{HostMessage, decode_host_line, encode_host_line};

    #[test]
    fn the_shared_fixtures_decode() {
        let hello = decode_host_line(include_str!("../../../protocol/fixtures/hello.json"))
            .expect("hello decodes");
        let HostMessage::Hello { displays } = hello else { panic!("hello is a hello") };
        assert_eq!(displays.len(), 2);
        assert_eq!(displays[1].connector, "DP-3");
        let quit = decode_host_line(include_str!("../../../protocol/fixtures/quit.json"))
            .expect("quit decodes");
        assert_eq!(quit, HostMessage::Quit);
    }

    #[test]
    fn lines_round_trip() {
        let line = encode_host_line(&HostMessage::Quit).expect("encodes");
        assert_eq!(line, "{\"op\":\"quit\"}\n");
        assert_eq!(decode_host_line(line.trim()).expect("decodes"), HostMessage::Quit);
    }
}
