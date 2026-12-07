// SPDX-License-Identifier: GPL-2.0-or-later

//! Eighth-order Butterworth band-pass filters, one octave wide.
//!
//! Each filter is four second-order sections designed from the analog
//! Butterworth prototype, moved to a band-pass shape, and mapped to the sample
//! rate with a prewarped bilinear transform. A tone one octave from the center
//! comes through about 26 dB down, so a pure tone lights its own band and
//! barely touches the neighbors.

use std::f64::consts::PI;

/// Prototype order. The band-pass filter has twice this order.
const ORDER: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    fn add(self, other: Self) -> Self {
        Self::new(self.re + other.re, self.im + other.im)
    }

    fn sub(self, other: Self) -> Self {
        Self::new(self.re - other.re, self.im - other.im)
    }

    fn mul(self, other: Self) -> Self {
        Self::new(self.re * other.re - self.im * other.im, self.re * other.im + self.im * other.re)
    }

    fn scale(self, factor: f64) -> Self {
        Self::new(self.re * factor, self.im * factor)
    }

    fn div(self, other: Self) -> Self {
        let denominator = other.re * other.re + other.im * other.im;
        Self::new(
            (self.re * other.re + self.im * other.im) / denominator,
            (self.im * other.re - self.re * other.im) / denominator,
        )
    }

    fn norm(self) -> f64 {
        self.re.hypot(self.im)
    }

    fn sqrt(self) -> Self {
        let radius = self.norm().sqrt();
        let angle = self.im.atan2(self.re) * 0.5;
        Self::new(radius * angle.cos(), radius * angle.sin())
    }

    fn unit(angle: f64) -> Self {
        Self::new(angle.cos(), angle.sin())
    }
}

/// One second-order section, run in transposed direct form II.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Section {
    b0: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Section {
    /// A section with poles at `pole` and its conjugate, a zero at DC, and a
    /// zero at the Nyquist frequency. The numerator is `1 - z^-2`.
    fn from_pole(pole: Complex) -> Self {
        Self {
            b0: 1.0,
            b2: -1.0,
            a1: -2.0 * pole.re,
            a2: pole.re * pole.re + pole.im * pole.im,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn gain_at(&self, omega: f64) -> f64 {
        let z1 = Complex::unit(-omega);
        let z2 = Complex::unit(-2.0 * omega);
        let top = Complex::new(self.b0, 0.0).add(z2.scale(self.b2));
        let bottom = Complex::new(1.0, 0.0).add(z1.scale(self.a1)).add(z2.scale(self.a2));
        top.div(bottom).norm()
    }

    #[cfg(test)]
    fn run(&mut self, input: f64) -> f64 {
        let output = self.b0 * input + self.z1;
        self.z1 = -self.a1 * output + self.z2;
        self.z2 = self.b2 * input - self.a2 * output;
        output
    }
}

/// All ten one-octave filters packed stage-by-stage (`SoA`) so LLVM can
/// vectorize across bands without unsafe code.
#[derive(Debug, Clone)]
pub(crate) struct FilterBank {
    b0: [[f64; crate::BAND_COUNT]; ORDER],
    b2: [[f64; crate::BAND_COUNT]; ORDER],
    neg_a1: [[f64; crate::BAND_COUNT]; ORDER],
    neg_a2: [[f64; crate::BAND_COUNT]; ORDER],
    z1: [[f64; crate::BAND_COUNT]; ORDER],
    z2: [[f64; crate::BAND_COUNT]; ORDER],
}

/// Threshold below which decaying filter state is flushed to zero to prevent
/// x86 subnormal stalls (-600 dB, far below the -140 dB floor).
const TINY_STATE: f64 = 1e-30;

impl FilterBank {
    /// Builds a bank of ten one-octave filters centered at `centers_hz`.
    pub(crate) fn new(centers_hz: &[f32; crate::BAND_COUNT], sample_rate: f64) -> Self {
        let mut bank = Self {
            b0: [[0.0; crate::BAND_COUNT]; ORDER],
            b2: [[0.0; crate::BAND_COUNT]; ORDER],
            neg_a1: [[0.0; crate::BAND_COUNT]; ORDER],
            neg_a2: [[0.0; crate::BAND_COUNT]; ORDER],
            z1: [[0.0; crate::BAND_COUNT]; ORDER],
            z2: [[0.0; crate::BAND_COUNT]; ORDER],
        };
        for (band, &hz) in centers_hz.iter().enumerate() {
            let filter = OctaveFilter::new(f64::from(hz), sample_rate);
            for (stage, section) in filter.sections.iter().enumerate() {
                bank.b0[stage][band] = section.b0;
                bank.b2[stage][band] = section.b2;
                bank.neg_a1[stage][band] = -section.a1;
                bank.neg_a2[stage][band] = -section.a2;
            }
        }
        bank
    }

    /// Runs one mono sample through all ten filters simultaneously.
    #[inline]
    pub(crate) fn run(&mut self, input: f64) -> [f64; crate::BAND_COUNT] {
        let mut signal = [input; crate::BAND_COUNT];
        for stage in 0..ORDER {
            let b0 = &self.b0[stage];
            let b2 = &self.b2[stage];
            let na1 = &self.neg_a1[stage];
            let na2 = &self.neg_a2[stage];
            let z1 = &mut self.z1[stage];
            let z2 = &mut self.z2[stage];
            for i in 0..crate::BAND_COUNT {
                let x = signal[i];
                let y = b0[i].mul_add(x, z1[i]);
                z1[i] = na1[i].mul_add(y, z2[i]);
                z2[i] = b2[i].mul_add(x, na2[i] * y);
                signal[i] = y;
            }
        }
        signal
    }

    /// Flushes sub-floor states to zero; returns `true` when every state is zero.
    pub(crate) fn flush_tiny(&mut self) -> bool {
        let mut all_zero = true;
        for stage in 0..ORDER {
            for i in 0..crate::BAND_COUNT {
                if self.z1[stage][i].abs() < TINY_STATE {
                    self.z1[stage][i] = 0.0;
                } else {
                    all_zero = false;
                }
                if self.z2[stage][i].abs() < TINY_STATE {
                    self.z2[stage][i] = 0.0;
                } else {
                    all_zero = false;
                }
            }
        }
        all_zero
    }
}

/// A one-octave band-pass filter around `center_hz`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OctaveFilter {
    sections: [Section; ORDER],
}

impl OctaveFilter {
    /// Designs the filter. The upper edge is held below 45% of the sample
    /// rate so the top band still has a passband at 44.1 kHz.
    pub(crate) fn new(center_hz: f64, sample_rate: f64) -> Self {
        let low_hz = center_hz / std::f64::consts::SQRT_2;
        let high_hz = (center_hz * std::f64::consts::SQRT_2).min(sample_rate * 0.45);
        let warp = |hz: f64| 2.0 * sample_rate * (PI * hz / sample_rate).tan();
        let (low, high) = (warp(low_hz), warp(high_hz));
        let center = (low * high).sqrt();
        let width = high - low;
        let two_rate = Complex::new(2.0 * sample_rate, 0.0);
        let mut sections = [Section::from_pole(Complex::new(0.0, 0.0)); ORDER];
        let mut slot = 0;
        for k in 0..ORDER / 2 {
            let angle = PI * 0.5 + PI * (2.0 * index_f64(k) + 1.0) / (2.0 * index_f64(ORDER));
            let prototype = Complex::unit(angle).scale(width);
            let root =
                prototype.mul(prototype).sub(Complex::new(4.0 * center * center, 0.0)).sqrt();
            for analog in [prototype.add(root).scale(0.5), prototype.sub(root).scale(0.5)] {
                let digital = two_rate.add(analog).div(two_rate.sub(analog));
                sections[slot] = Section::from_pole(digital);
                slot += 1;
            }
        }
        let omega = 2.0 * (center / (2.0 * sample_rate)).atan();
        for section in &mut sections {
            let gain = section.gain_at(omega).max(1e-12);
            section.b0 /= gain;
            section.b2 /= gain;
        }
        Self { sections }
    }

    /// Filters one sample.
    #[cfg(test)]
    pub(crate) fn run(&mut self, input: f64) -> f64 {
        self.sections.iter_mut().fold(input, |signal, section| section.run(signal))
    }

    /// Magnitude response at `hz`, used by the tests.
    #[cfg(test)]
    pub(crate) fn gain(&self, hz: f64, sample_rate: f64) -> f64 {
        let omega = 2.0 * PI * hz / sample_rate;
        self.sections.iter().map(|section| section.gain_at(omega)).product()
    }
}

/// `index` is a small loop counter.
#[allow(clippy::cast_precision_loss)]
const fn index_f64(index: usize) -> f64 {
    index as f64
}

#[cfg(test)]
mod tests {
    use super::OctaveFilter;

    const RATE: f64 = 48_000.0;

    fn db(gain: f64) -> f64 {
        20.0 * gain.log10()
    }

    #[test]
    fn the_center_passes_at_unity() {
        for center in [30.0, 238.0, 1_900.0, 15_000.0] {
            let filter = OctaveFilter::new(center, RATE);
            let gain = db(filter.gain(center, RATE));
            assert!(gain.abs() < 0.5, "{center} Hz center at {gain:.2} dB");
        }
    }

    #[test]
    fn an_octave_away_is_far_down() {
        let filter = OctaveFilter::new(947.0, RATE);
        assert!(db(filter.gain(1_894.0, RATE)) < -20.0);
        assert!(db(filter.gain(473.5, RATE)) < -20.0);
        assert!(db(filter.gain(3_788.0, RATE)) < -45.0);
    }

    #[test]
    fn the_band_edges_are_near_three_db() {
        let filter = OctaveFilter::new(475.0, RATE);
        let edge = db(filter.gain(475.0 * std::f64::consts::SQRT_2, RATE));
        assert!((-4.5..-1.5).contains(&edge), "edge at {edge:.2} dB");
    }

    #[test]
    fn a_tone_settles_to_its_own_amplitude() {
        let mut filter = OctaveFilter::new(60.0, RATE);
        let mut peak = 0.0_f64;
        for index in 0..48_000_u32 {
            let t = f64::from(index) / RATE;
            let output = filter.run((std::f64::consts::TAU * 60.0 * t).sin());
            if index > 24_000 {
                peak = peak.max(output.abs());
            }
        }
        assert!((peak - 1.0).abs() < 0.06, "peak {peak}");
    }
}
