// SPDX-License-Identifier: GPL-2.0-or-later

//! Prints the ten band levels for a few seconds: `cargo run --example listen`.

use std::time::Duration;

use aether_audio::Listener;
use aether_bands::BandFeed;

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn main() {
    let feed = BandFeed::new();
    let listener = Listener::start(feed.clone());
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(250));
        let frame = feed.take();
        let pills: String = frame
            .level
            .iter()
            .map(|level| {
                [' ', '.', ':', '-', '=', '+', '*', '#', '%', '@']
                    [(level * 9.0).round().clamp(0.0, 9.0) as usize]
            })
            .collect();
        println!("[{pills}]  {}", listener.status().describe());
    }
}
