// SPDX-License-Identifier: GPL-2.0-or-later

//! Hop-by-hop FFT, envelopes, and the slow loudness rider.

use std::sync::Arc;

use rustfft::{Fft, FftPlanner, num_complex::Complex};

use crate::frame::{
    AnalysisParams, Bands, FeatureFrame, NOMINAL_LOUDNESS, perceptual, positive_change,
};

/// Samples in one FFT window.
pub const FFT_LEN: usize = 2048;

/// Samples advanced between windows. At 48 kHz this is 60 hops per second.
pub const HOP_LEN: usize = 800;

const BAND_EDGES_HZ: [u32; 6] = [60, 250, 500, 2_000, 6_000, u32::MAX];

/// Streaming analyzer.
///
/// Feed interleaved stereo with [`Self::push`]. Each returned frame is one hop.
pub struct Analyzer {
    sample_rate: u32,
    params: AnalysisParams,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    left: Vec<f32>,
    right: Vec<f32>,
    envelopes: Bands,
    previous_linear: Bands,
    rider: f32,
}

impl Analyzer {
    /// Builds an analyzer for `sample_rate` hertz.
    ///
    /// The rider starts at [`NOMINAL_LOUDNESS`], so the first moments of a song
    /// keep their own loudness instead of being snapped to a target.
    ///
    /// # Panics
    /// Panics if `sample_rate` is zero. A capture that reports no rate cannot
    /// place frequencies.
    #[must_use]
    pub fn new(sample_rate: u32, params: AnalysisParams) -> Self {
        assert!(sample_rate > 0, "sample rate must be positive");
        let mut planner = FftPlanner::<f32>::new();
        Self {
            sample_rate,
            params,
            fft: planner.plan_fft_forward(FFT_LEN),
            window: hann(FFT_LEN),
            left: Vec::new(),
            right: Vec::new(),
            envelopes: Bands::default(),
            previous_linear: Bands::default(),
            rider: NOMINAL_LOUDNESS,
        }
    }

    /// Replaces the knobs. State (envelopes, rider, queued samples) is kept.
    pub fn set_params(&mut self, params: AnalysisParams) {
        self.params = params;
    }

    /// Pushes interleaved stereo samples and returns every hop they complete.
    ///
    /// A trailing sample with no pair is ignored.
    #[must_use]
    pub fn push(&mut self, interleaved: &[f32]) -> Vec<FeatureFrame> {
        for pair in interleaved.chunks_exact(2) {
            self.left.push(pair[0]);
            self.right.push(pair[1]);
        }
        let mut frames = Vec::new();
        while self.left.len() >= FFT_LEN && self.right.len() >= FFT_LEN {
            let left = self.left[..FFT_LEN].to_vec();
            let right = self.right[..FFT_LEN].to_vec();
            self.left.drain(..HOP_LEN);
            self.right.drain(..HOP_LEN);
            frames.push(self.analyze_window(&left, &right));
        }
        frames
    }

    fn analyze_window(&mut self, left: &[f32], right: &[f32]) -> FeatureFrame {
        let dt = hop_seconds(self.sample_rate);
        let (mid, side) = mid_side(left, right);
        let mid_bins = bin_power(&mid, &self.window, self.fft.as_ref());
        let side_bins = bin_power(&side, &self.window, self.fft.as_ref());
        let mid_ms = mean_square(&mid);
        let side_ms = mean_square(&side);
        let linear = add_bands(
            band_mean_squares(&mid_bins, mid_ms, self.sample_rate),
            band_mean_squares(&side_bins, side_ms, self.sample_rate),
        );
        let loudness = mid_ms + side_ms;
        self.rider = follow(self.rider, loudness, dt, self.params.rider_secs.max(0.05));
        let gain = self.params.sensitivity.max(0.0) * NOMINAL_LOUDNESS / self.rider.max(1e-8);
        let scaled = linear.map(|value| value * gain);
        let onset = positive_change(self.previous_linear, scaled);
        self.previous_linear = scaled;
        let shaped = perceptual(scaled, self.params.gamma);
        self.envelopes = follow_bands(self.envelopes, shaped, dt, self.params.release_secs);
        FeatureFrame {
            bands: self.envelopes,
            onset,
            centroid: centroid(&mid_bins, &side_bins, self.sample_rate),
            flatness: flatness(&mid_bins, &side_bins),
            width: width_from_ms(mid_ms, side_ms),
            loudness: loudness * gain,
        }
    }
}

fn hop_seconds(sample_rate: u32) -> f32 {
    exact_f32(u32::try_from(HOP_LEN).unwrap_or(1)) / exact_f32(sample_rate.max(1))
}

/// `value` is a hop count or sample rate below `2^24`, so it is an exact `f32`.
#[allow(clippy::cast_precision_loss)]
fn exact_f32(value: u32) -> f32 {
    value as f32
}

fn hann(len: usize) -> Vec<f32> {
    let last = len.saturating_sub(1).max(1);
    (0..len)
        .map(|i| {
            let x = f64::from(u32::try_from(i).unwrap_or(0));
            let denom = f64::from(u32::try_from(last).unwrap_or(1));
            let raised = 0.5 * (1.0 - (std::f64::consts::TAU * x / denom).cos());
            unit_f32(raised)
        })
        .collect()
}

/// `value` is a window coefficient in `0..=1`.
#[allow(clippy::cast_possible_truncation)]
fn unit_f32(value: f64) -> f32 {
    value as f32
}

fn mid_side(left: &[f32], right: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mid = left.iter().zip(right).map(|(l, r)| 0.5 * (l + r)).collect();
    let side = left.iter().zip(right).map(|(l, r)| 0.5 * (l - r)).collect();
    (mid, side)
}

fn mean_square(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples.iter().map(|sample| sample * sample).sum();
    sum / exact_f32(u32::try_from(samples.len()).unwrap_or(1))
}

fn bin_power(samples: &[f32], window: &[f32], fft: &dyn Fft<f32>) -> Vec<f32> {
    let mut buffer: Vec<Complex<f32>> = samples
        .iter()
        .zip(window)
        .map(|(sample, coeff)| Complex { re: sample * coeff, im: 0.0 })
        .collect();
    fft.process(&mut buffer);
    buffer.iter().map(Complex::norm_sqr).collect()
}

fn band_mean_squares(bin_power: &[f32], time_ms: f32, sample_rate: u32) -> Bands {
    let half = bin_power.len() / 2;
    let mut weights = [0.0_f32; 6];
    let mut total = 0.0_f32;
    for k in 0..=half {
        let power = folded_power(bin_power, k, half);
        total += power;
        let freq = bin_frequency(k, sample_rate, bin_power.len());
        weights[band_index(freq)] += power;
    }
    if total <= f32::EPSILON {
        return Bands::default();
    }
    let mut bands = Bands::default();
    let values = weights.map(|weight| weight / total * time_ms);
    bands.sub = values[0];
    bands.bass = values[1];
    bands.low_mid = values[2];
    bands.mid = values[3];
    bands.high_mid = values[4];
    bands.air = values[5];
    bands
}

fn folded_power(bin_power: &[f32], k: usize, half: usize) -> f32 {
    if k == 0 || k == half { bin_power[k] } else { bin_power[k] + bin_power[bin_power.len() - k] }
}

fn bin_frequency(bin: usize, sample_rate: u32, fft_len: usize) -> u32 {
    let bin = u32::try_from(bin).unwrap_or(0);
    let len = u32::try_from(fft_len).unwrap_or(1).max(1);
    bin.saturating_mul(sample_rate) / len
}

fn band_index(freq_hz: u32) -> usize {
    BAND_EDGES_HZ.iter().position(|edge| freq_hz < *edge).unwrap_or(BAND_EDGES_HZ.len() - 1)
}

fn add_bands(left: Bands, right: Bands) -> Bands {
    left.zip(right, |a, b| a + b)
}

fn follow(state: f32, target: f32, dt: f32, release_secs: f32) -> f32 {
    if target >= state {
        return target;
    }
    let tau = release_secs.max(1e-3);
    let coeff = 1.0 - (-dt / tau).exp();
    state + (target - state) * coeff
}

fn follow_bands(state: Bands, target: Bands, dt: f32, release_secs: f32) -> Bands {
    state.zip(target, |old, new| follow(old, new, dt, release_secs))
}

fn width_from_ms(mid_ms: f32, side_ms: f32) -> f32 {
    let total = mid_ms + side_ms;
    if total <= f32::EPSILON { 0.0 } else { (side_ms / total).clamp(0.0, 1.0) }
}

fn centroid(mid_bins: &[f32], side_bins: &[f32], sample_rate: u32) -> f32 {
    let half = mid_bins.len() / 2;
    let mut weighted = 0.0_f64;
    let mut total = 0.0_f64;
    for k in 0..=half {
        let power = f64::from(folded_power(mid_bins, k, half) + folded_power(side_bins, k, half));
        let freq = f64::from(bin_frequency(k, sample_rate, mid_bins.len()));
        weighted += freq * power;
        total += power;
    }
    if total <= f64::EPSILON {
        return 0.0;
    }
    let hz = weighted / total;
    let nyquist = f64::from(sample_rate) * 0.5;
    if nyquist <= f64::EPSILON {
        return 0.0;
    }
    unit_f32((hz / nyquist).clamp(0.0, 1.0))
}

fn flatness(mid_bins: &[f32], side_bins: &[f32]) -> f32 {
    let half = mid_bins.len() / 2;
    if half <= 1 {
        return 0.0;
    }
    let mut log_sum = 0.0_f64;
    let mut arith = 0.0_f64;
    let mut count = 0.0_f64;
    for k in 1..half {
        let power = f64::from(folded_power(mid_bins, k, half) + folded_power(side_bins, k, half));
        let stabilized = power + 1e-20;
        log_sum += stabilized.ln();
        arith += stabilized;
        count += 1.0;
    }
    if count == 0.0 || arith <= f64::EPSILON {
        return 0.0;
    }
    let geometric = (log_sum / count).exp();
    let mean = arith / count;
    unit_f32((geometric / mean).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::{Analyzer, FFT_LEN, HOP_LEN};
    use crate::frame::{AnalysisParams, FeatureFrame};

    const RATE: u32 = 48_000;

    fn analyzer() -> Analyzer {
        Analyzer::new(RATE, AnalysisParams::default())
    }

    fn tone(freq_hz: f32, amplitude: f32, samples: usize, phase: f32) -> Vec<f32> {
        (0..samples)
            .map(|i| {
                let t = f64::from(u32::try_from(i).unwrap_or(0)) / f64::from(RATE);
                let value = f64::from(amplitude)
                    * (std::f64::consts::TAU * f64::from(freq_hz) * t + f64::from(phase)).sin();
                super::unit_f32(value)
            })
            .collect()
    }

    fn stereo(left: &[f32], right: &[f32]) -> Vec<f32> {
        left.iter().zip(right).flat_map(|(l, r)| [*l, *r]).collect()
    }

    fn first_frame(interleaved: &[f32]) -> FeatureFrame {
        let mut engine = analyzer();
        let frames = engine.push(interleaved);
        *frames.first().expect("a full window should emit a frame")
    }

    fn steady(interleaved: &[f32]) -> FeatureFrame {
        let mut engine = analyzer();
        let frames = engine.push(interleaved);
        *frames.last().expect("several hops should emit a frame")
    }

    #[test]
    fn louder_bass_is_larger_and_still_proportional() {
        let count = FFT_LEN;
        let quiet = stereo(&tone(100.0, 0.05, count, 0.0), &tone(100.0, 0.05, count, 0.0));
        let loud = stereo(&tone(100.0, 0.20, count, 0.0), &tone(100.0, 0.20, count, 0.0));
        let quiet_frame = first_frame(&quiet);
        let loud_frame = first_frame(&loud);
        assert!(quiet_frame.bands.bass > 0.0);
        assert!(loud_frame.bands.bass > quiet_frame.bands.bass);
        let ratio = loud_frame.bands.bass / quiet_frame.bands.bass;
        assert!((2.0..30.0).contains(&ratio), "expected a graded response, got ratio {ratio}");
    }

    #[test]
    fn onset_grows_with_the_step() {
        let count = FFT_LEN;
        let quiet = stereo(&tone(100.0, 0.05, count, 0.0), &tone(100.0, 0.05, count, 0.0));
        let loud = stereo(&tone(100.0, 0.20, count, 0.0), &tone(100.0, 0.20, count, 0.0));
        let quiet_frame = first_frame(&quiet);
        let loud_frame = first_frame(&loud);
        assert!(quiet_frame.onset.bass > 0.0);
        assert!(loud_frame.onset.bass > quiet_frame.onset.bass);
    }

    #[test]
    fn low_and_high_land_in_different_bands() {
        let count = FFT_LEN + HOP_LEN * 8;
        let low = stereo(&tone(100.0, 0.2, count, 0.0), &tone(100.0, 0.2, count, 0.0));
        let high = stereo(&tone(10_000.0, 0.2, count, 0.0), &tone(10_000.0, 0.2, count, 0.0));
        let low_frame = steady(&low);
        let high_frame = steady(&high);
        assert!(low_frame.bands.bass > low_frame.bands.air * 8.0);
        assert!(high_frame.bands.air > high_frame.bands.bass * 8.0);
        assert!(low_frame.centroid < high_frame.centroid);
    }

    #[test]
    fn silence_releases_the_envelope() {
        let count = FFT_LEN;
        let hit = stereo(&tone(100.0, 0.3, count, 0.0), &tone(100.0, 0.3, count, 0.0));
        let mut engine = analyzer();
        let charged = *engine.push(&hit).last().expect("charge frame");
        let zeros = vec![0.0_f32; 48_000 * 2 * 2];
        let decayed = *engine.push(&zeros).last().expect("decay frame");
        assert!(decayed.bands.bass < charged.bands.bass * 0.05);
    }

    #[test]
    fn width_distinguishes_mono_from_opposite_channels() {
        let count = FFT_LEN;
        let mono_ch = tone(440.0, 0.2, count, 0.0);
        let mono = stereo(&mono_ch, &mono_ch);
        let flipped = stereo(&mono_ch, &tone(440.0, 0.2, count, std::f32::consts::PI));
        let mono_frame = first_frame(&mono);
        let wide_frame = first_frame(&flipped);
        assert!(mono_frame.width < 0.05, "mono width {}", mono_frame.width);
        assert!(wide_frame.width > 0.9, "wide width {}", wide_frame.width);
    }

    #[test]
    fn a_tone_is_less_flat_than_noise() {
        let count = FFT_LEN;
        let tone_ch = tone(440.0, 0.2, count, 0.0);
        let tonal = first_frame(&stereo(&tone_ch, &tone_ch));
        let mut noise = vec![0.0_f32; count];
        let mut state = 0x1234_5678_u32;
        for sample in &mut noise {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let unit = f64::from(state >> 8) / f64::from(1_u32 << 24);
            *sample = super::unit_f32(unit * 2.0 - 1.0) * 0.2;
        }
        let noise_frame = first_frame(&stereo(&noise, &noise));
        assert!(tonal.flatness < noise_frame.flatness);
    }
}
