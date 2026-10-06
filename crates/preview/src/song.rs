// SPDX-License-Identifier: GPL-2.0-or-later

//! A built-in test song that works every band, in sections.
//!
//! 120 beats per minute: an intro of pads and hats, a full groove, a
//! breakdown with only the pad, then a drop with everything.

use std::f32::consts::TAU;

/// Sample rate of the song.
pub const RATE: u32 = 48_000;

/// Interleaved stereo samples for `seconds` of the song.
#[must_use]
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn render(seconds: f32) -> Vec<f32> {
    let frames = (seconds.max(0.0) * RATE as f32) as usize;
    let mut out = Vec::with_capacity(frames * 2);
    let mut noise = Noise(0x9e37_79b9);
    let mut hat_hp = 0.0_f32;
    let mut snare_hp = 0.0_f32;
    let beat = 0.5_f32;
    let chords: [[f32; 3]; 4] = [
        [220.0, 277.18, 329.63],
        [196.0, 246.94, 293.66],
        [174.61, 220.0, 261.63],
        [196.0, 246.94, 311.13],
    ];
    let bass_notes = [110.0_f32, 98.0, 87.31, 98.0];
    for index in 0..frames {
        let t = index as f32 / RATE as f32;
        let section = section(t);
        let beats = t / beat;
        let in_beat = beats.fract() * beat;
        let bar = (beats / 4.0) as usize % 4;
        let white = noise.next();

        let kick = if section.kick {
            // Pitch falls from 135 Hz to 45 Hz; this is its integral.
            let env = (-in_beat * 9.0).exp();
            let phase = TAU * (45.0 * in_beat + 90.0 / 30.0 * (1.0 - (-in_beat * 30.0).exp()));
            phase.sin() * env * 0.9
        } else {
            0.0
        };
        let duck = if section.kick { 0.35 + 0.65 * (1.0 - (-in_beat * 6.0).exp()) } else { 1.0 };
        let sub = if section.sub { (TAU * 31.0 * t).sin() * 0.35 * duck } else { 0.0 };

        let eighth = (beats * 2.0).fract() * beat * 0.5;
        let bass = if section.bass {
            let f = bass_notes[bar];
            let tone = (TAU * f * t).sin() + 0.4 * (TAU * 2.0 * f * t).sin();
            tone * (-eighth * 7.0).exp() * 0.35 * duck
        } else {
            0.0
        };

        let pad = if section.pad {
            let swell = 0.6 + 0.4 * (TAU * t / 8.0).sin();
            chords[bar]
                .iter()
                .map(|&f| {
                    (TAU * f * t).sin()
                        + 0.3 * (TAU * 2.0 * f * t).sin()
                        + 0.2 * (TAU * 4.0 * f * t).sin()
                })
                .sum::<f32>()
                * 0.09
                * swell
                * duck
        } else {
            0.0
        };

        let lead = if section.lead {
            let step = (beats * 2.0) as usize % 8;
            let f = [880.0, 1046.5, 1318.5, 1046.5, 1760.0, 1568.0, 1318.5, 1046.5][step];
            let env = (-eighth * 5.0).exp();
            ((TAU * f * t).sin() + 0.5 * (TAU * 2.0 * f * t).sin()) * env * 0.08
        } else {
            0.0
        };

        let backbeat = beats as usize % 2 == 1;
        snare_hp = 0.6 * snare_hp + 0.4 * white;
        let snare = if section.snare && backbeat {
            let env = (-in_beat * 14.0).exp();
            ((white - snare_hp) * 0.5 + (TAU * 190.0 * in_beat).sin() * 0.3) * env * 0.6
        } else {
            0.0
        };

        let sixteenth = (beats * 4.0).fract() * beat * 0.25;
        let hat_raw = white - hat_hp;
        hat_hp = white;
        let hat = if section.hats {
            let open = if (beats * 2.0) as usize % 2 == 1 { 9.0 } else { 40.0 };
            hat_raw * (-sixteenth * open).exp() * 0.12
        } else {
            0.0
        };
        let air = if section.air { (white - snare_hp) * 0.03 } else { 0.0 };

        let mid = kick + sub + bass + snare;
        let left = mid + pad + lead * 0.8 + hat * 0.7 + air;
        let right = mid + pad * 0.9 + lead + hat + air;
        out.push((left * 0.7).clamp(-1.0, 1.0));
        out.push((right * 0.7).clamp(-1.0, 1.0));
    }
    out
}

#[allow(clippy::struct_excessive_bools)]
struct Section {
    kick: bool,
    sub: bool,
    bass: bool,
    pad: bool,
    lead: bool,
    snare: bool,
    hats: bool,
    air: bool,
}

fn section(t: f32) -> Section {
    let looped = t % 32.0;
    if looped < 8.0 {
        Section {
            kick: false,
            sub: false,
            bass: false,
            pad: true,
            lead: false,
            snare: false,
            hats: true,
            air: true,
        }
    } else if looped < 16.0 {
        Section {
            kick: true,
            sub: true,
            bass: true,
            pad: true,
            lead: false,
            snare: true,
            hats: true,
            air: false,
        }
    } else if looped < 20.0 {
        Section {
            kick: false,
            sub: false,
            bass: false,
            pad: true,
            lead: true,
            snare: false,
            hats: false,
            air: false,
        }
    } else {
        Section {
            kick: true,
            sub: true,
            bass: true,
            pad: true,
            lead: true,
            snare: true,
            hats: true,
            air: true,
        }
    }
}

struct Noise(u32);

impl Noise {
    #[allow(clippy::cast_precision_loss)]
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}
