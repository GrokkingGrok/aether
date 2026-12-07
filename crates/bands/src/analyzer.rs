// SPDX-License-Identifier: GPL-2.0-or-later

//! Band power, the shared level reference, and hits.
//!
//! Every band is read against one reference that follows the loudest recent
//! moment of the whole mix, after a tilt that undoes the usual fall of music
//! energy toward the highs. Each band may also drift a few decibels from that
//! reference over several seconds, so a track that is genuinely dark up top
//! still moves the top pills. Volume changes therefore do not change how full
//! the pills look, while one band leaking into its neighbor stays small.

use crate::filter::FilterBank;
use crate::{BAND_COUNT, BandFrame, CENTERS_HZ};

/// Analysis ticks per second. Each tick produces one [`BandFrame`].
pub const TICK_HZ: u32 = 240;

/// Decibels from an empty pill to a full one.
const RANGE_DB: f32 = 30.0;

/// The reference never drops below this, so near silence stays near empty.
const REFERENCE_FLOOR_DB: f32 = -62.0;

/// How fast the reference falls after the loudest moment, in dB per second.
const REFERENCE_FALL_DB: f32 = 1.5;

/// How fast one band's own peak falls, in dB per second.
const PEAK_FALL_DB: f32 = 2.0;

/// How far one band may sit below its expected level and still fill.
const LIFT_MAX_DB: f32 = 9.0;

/// How far one band may sit above its expected level before it is trimmed.
const TRIM_MAX_DB: f32 = 6.0;

/// Time constant for that per-band drift, in seconds.
const DRIFT_SECS: f32 = 6.0;

/// Time constant of the slow level a hit is measured against.
const HIT_BASE_SECS: f32 = 0.25;

/// Rise over the slow level, in dB, before anything counts as a hit.
const HIT_THRESHOLD_DB: f32 = 3.0;

/// Rise over the threshold, in dB, that counts as a full hit.
const HIT_SPAN_DB: f32 = 9.0;

/// A band must be at least this full for its rise to count as a hit.
const HIT_GATE: f32 = 0.15;

/// Typical long-term music energy in each octave, in dB relative to 119 Hz.
/// Adding the negative of this flattens a typical mix.
const TYPICAL_DB: [f32; BAND_COUNT] =
    [-4.0, -1.0, 0.0, -3.0, -6.0, -9.0, -13.0, -17.0, -21.0, -28.0];

/// Power floor below which decaying power is flushed to zero (prevents denormals).
const TINY_POWER: f64 = 1e-30;

/// Streaming analyzer. Feed interleaved stereo with [`Self::push_stereo`].
#[derive(Debug, Clone)]
pub struct Analyzer {
    filters: FilterBank,
    power: [f64; BAND_COUNT],
    smoothing: [f64; BAND_COUNT],
    tick_len: u32,
    tick_fill: u32,
    dt: f32,
    drift_step: f32,
    base_step: f32,
    silent_state: bool,
    reference: f32,
    peaks: [f32; BAND_COUNT],
    drift: [f32; BAND_COUNT],
    base: [f32; BAND_COUNT],
}

impl Analyzer {
    /// Builds an analyzer for `sample_rate` hertz.
    ///
    /// # Panics
    /// Panics if `sample_rate` is below 8 kHz, where the top bands cannot exist.
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        assert!(sample_rate >= 8_000, "sample rate {sample_rate} is too low");
        let rate = f64::from(sample_rate);
        let filters = FilterBank::new(&CENTERS_HZ, rate);
        let smoothing = CENTERS_HZ.map(|hz| {
            let secs = (1.5 / f64::from(hz)).clamp(0.006, 0.06);
            1.0 - (-1.0 / (secs * rate)).exp()
        });
        let tick_len = (sample_rate / TICK_HZ).max(1);
        let dt = count_f32(tick_len) / count_f32(sample_rate);
        Self {
            filters,
            power: [0.0; BAND_COUNT],
            smoothing,
            tick_len,
            tick_fill: 0,
            dt,
            drift_step: 1.0 - (-dt / DRIFT_SECS).exp(),
            base_step: 1.0 - (-dt / HIT_BASE_SECS).exp(),
            silent_state: true,
            reference: REFERENCE_FLOOR_DB,
            peaks: [REFERENCE_FLOOR_DB; BAND_COUNT],
            drift: [0.0; BAND_COUNT],
            base: [REFERENCE_FLOOR_DB - RANGE_DB; BAND_COUNT],
        }
    }

    /// Pushes interleaved stereo and calls `emit` once per completed tick.
    ///
    /// A trailing sample without its pair is ignored.
    pub fn push_stereo(&mut self, interleaved: &[f32], mut emit: impl FnMut(BandFrame)) {
        let pairs = interleaved.as_chunks::<2>().0;
        if pairs.is_empty() {
            return;
        }
        if self.silent_state && pairs.iter().all(|pair| pair[0] == 0.0 && pair[1] == 0.0) {
            let total = u64::from(self.tick_fill) + pairs.len() as u64;
            let ticks = total / u64::from(self.tick_len);
            self.tick_fill = u32::try_from(total % u64::from(self.tick_len)).unwrap_or(0);
            for _ in 0..ticks {
                emit(self.tick());
            }
            return;
        }
        self.silent_state = false;
        for pair in pairs {
            let mono = f64::from(pair[0] + pair[1]) * 0.5;
            let outputs = self.filters.run(mono);
            for ((power, output), smoothing) in
                self.power.iter_mut().zip(outputs).zip(self.smoothing)
            {
                let sq = output * output;
                *power += (sq - *power) * smoothing;
            }
            self.tick_fill += 1;
            if self.tick_fill >= self.tick_len {
                self.tick_fill = 0;
                self.flush_tiny();
                emit(self.tick());
            }
        }
    }

    fn flush_tiny(&mut self) {
        let mut power_zero = true;
        for power in &mut self.power {
            if *power < TINY_POWER {
                *power = 0.0;
            } else {
                power_zero = false;
            }
        }
        self.silent_state = self.filters.flush_tiny() && power_zero;
    }

    fn tick(&mut self) -> BandFrame {
        let decibels = self.power.map(power_db);
        let flat: [f32; BAND_COUNT] = std::array::from_fn(|i| decibels[i] - TYPICAL_DB[i]);
        let loudest = flat.iter().copied().fold(f32::MIN, f32::max);
        self.reference = rise_or_fall(self.reference, loudest, REFERENCE_FALL_DB * self.dt)
            .max(REFERENCE_FLOOR_DB);
        let drift_step = self.drift_step;
        let base_step = self.base_step;
        let mut frame = BandFrame::default();
        for band in 0..BAND_COUNT {
            self.peaks[band] = rise_or_fall(self.peaks[band], flat[band], PEAK_FALL_DB * self.dt)
                .max(REFERENCE_FLOOR_DB - RANGE_DB);
            let wanted = (self.reference - self.peaks[band]).clamp(-TRIM_MAX_DB, LIFT_MAX_DB);
            self.drift[band] += (wanted - self.drift[band]) * drift_step;
            let top = self.reference;
            let level =
                ((flat[band] + self.drift[band] - (top - RANGE_DB)) / RANGE_DB).clamp(0.0, 1.0);
            let rise = decibels[band] - self.base[band];
            self.base[band] += (decibels[band] - self.base[band]) * base_step;
            let hit = if level >= HIT_GATE {
                ((rise - HIT_THRESHOLD_DB) / HIT_SPAN_DB).clamp(0.0, 1.0)
            } else {
                0.0
            };
            frame.level[band] = level;
            frame.hit[band] = hit;
        }
        frame
    }
}

/// Power of a band in dB, where a full-scale sine reads 0.
#[allow(clippy::cast_possible_truncation)]
fn power_db(power: f64) -> f32 {
    (10.0 * (power * 2.0 + 1e-14).log10()) as f32
}

fn rise_or_fall(state: f32, target: f32, fall: f32) -> f32 {
    if target >= state { target } else { (state - fall).max(target) }
}

/// Sample counts and rates are far below `2^24`, so they are exact.
#[allow(clippy::cast_precision_loss)]
const fn count_f32(count: u32) -> f32 {
    count as f32
}

#[cfg(test)]
mod tests {
    use super::{Analyzer, TICK_HZ};
    use crate::{BAND_COUNT, BandFrame, CENTERS_HZ};

    const RATE: u32 = 48_000;

    fn tone(hz: f32, amplitude: f32, secs: f32, start: u32) -> Vec<f32> {
        let count = secs_to_samples(secs);
        (start..start + count)
            .flat_map(|index| {
                let t = f64::from(index) / f64::from(RATE);
                let value =
                    f64::from(amplitude) * (std::f64::consts::TAU * f64::from(hz) * t).sin();
                let sample = narrow(value);
                [sample, sample]
            })
            .collect()
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn secs_to_samples(secs: f32) -> u32 {
        (secs * 48_000.0) as u32
    }

    #[allow(clippy::cast_possible_truncation)]
    fn narrow(value: f64) -> f32 {
        value as f32
    }

    fn run(analyzer: &mut Analyzer, samples: &[f32]) -> Vec<BandFrame> {
        let mut frames = Vec::new();
        analyzer.push_stereo(samples, |frame| frames.push(frame));
        frames
    }

    fn loudest_band(frame: &BandFrame) -> usize {
        (0..BAND_COUNT).max_by(|a, b| frame.level[*a].total_cmp(&frame.level[*b])).unwrap_or(0)
    }

    #[test]
    fn it_ticks_at_the_control_rate() {
        let mut analyzer = Analyzer::new(RATE);
        let frames = run(&mut analyzer, &tone(440.0, 0.1, 1.0, 0));
        assert_eq!(frames.len(), usize::try_from(TICK_HZ).unwrap_or(0));
    }

    #[test]
    fn each_tone_lights_its_own_pill() {
        for (band, hz) in CENTERS_HZ.iter().enumerate() {
            let mut analyzer = Analyzer::new(RATE);
            let frames = run(&mut analyzer, &tone(*hz, 0.3, 1.5, 0));
            let last = frames.last().copied().unwrap_or_default();
            assert_eq!(loudest_band(&last), band, "{hz} Hz lit {:?}", last.level);
            assert!(last.level[band] > 0.9, "{hz} Hz reads {}", last.level[band]);
            for (other, level) in last.level.iter().enumerate() {
                if other.abs_diff(band) >= 2 {
                    assert!(*level < 0.05, "{hz} Hz leaks {level} into band {other}");
                }
            }
        }
    }

    #[test]
    fn the_volume_knob_does_not_change_how_full_it_looks() {
        let mut loud = Analyzer::new(RATE);
        let mut quiet = Analyzer::new(RATE);
        let loud_level =
            run(&mut loud, &tone(238.0, 0.5, 2.0, 0)).last().copied().unwrap_or_default();
        let quiet_level =
            run(&mut quiet, &tone(238.0, 0.02, 2.0, 0)).last().copied().unwrap_or_default();
        assert!((loud_level.level[3] - quiet_level.level[3]).abs() < 0.05);
    }

    #[test]
    fn silence_empties_every_pill() {
        let mut analyzer = Analyzer::new(RATE);
        let _ = run(&mut analyzer, &tone(119.0, 0.4, 1.0, 0));
        let frames = run(&mut analyzer, &vec![0.0; 48_000 * 2]);
        let last = frames.last().copied().unwrap_or_default();
        assert!(last.level.iter().all(|level| *level < 0.01), "{:?}", last.level);
    }

    #[test]
    fn a_sudden_note_hits_and_a_held_one_does_not() {
        let mut analyzer = Analyzer::new(RATE);
        let _ = run(&mut analyzer, &vec![0.0; 24_000 * 2]);
        let onset = run(&mut analyzer, &tone(947.0, 0.3, 0.1, 0));
        let peak = onset.iter().map(|frame| frame.hit[5]).fold(0.0, f32::max);
        assert!(peak > 0.8, "onset hit {peak}");
        let held = run(&mut analyzer, &tone(947.0, 0.3, 2.0, 4_800));
        let late = held.last().copied().unwrap_or_default();
        assert!(late.hit[5] < 0.01, "held hit {}", late.hit[5]);
    }

    #[test]
    fn a_dark_mix_still_moves_the_top_pill() {
        let mut analyzer = Analyzer::new(RATE);
        let mut mix = tone(119.0, 0.5, 12.0, 0);
        let air = tone(15_000.0, 0.5 * 10.0_f32.powf(-45.0 / 20.0), 12.0, 0);
        for (sample, high) in mix.iter_mut().zip(&air) {
            *sample += high;
        }
        let last = run(&mut analyzer, &mix).last().copied().unwrap_or_default();
        assert!(last.level[9] > 0.3, "top pill {}", last.level[9]);
    }
}
