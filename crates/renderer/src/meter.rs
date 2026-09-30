// SPDX-License-Identifier: GPL-2.0-or-later

//! The six-band meter drawn inside the panel.
//!
//! The knee keeps a quiet band visible and a loud band longer, without pinning
//! both of them to a full bar.

/// Names in low-to-high order, matching [`aether_analysis::Bands::as_array`].
pub(crate) const BAND_LABELS: [&str; 6] = ["Sub", "Bass", "Low mid", "Mid", "High mid", "Air"];

/// Bar colors in the same order as [`BAND_LABELS`].
pub(crate) const BAND_COLORS: [egui::Color32; 6] = [
    egui::Color32::from_rgb(242, 140, 56),
    egui::Color32::from_rgb(230, 92, 71),
    egui::Color32::from_rgb(199, 82, 158),
    egui::Color32::from_rgb(140, 97, 242),
    egui::Color32::from_rgb(92, 148, 250),
    egui::Color32::from_rgb(184, 230, 255),
];

/// Fraction of a bar that stays visible in silence.
const FLOOR: f32 = 0.02;
/// Soft knee for perceptual energy. Larger energy fills more of the bar.
const KNEE: f32 = 0.08;

/// How full a meter bar is for `value`.
///
/// Silence sits on a short floor. A louder band fills more of the bar and
/// approaches 1 without a hard ceiling.
#[must_use]
pub(crate) fn meter_fraction(value: f32) -> f32 {
    let value = value.max(0.0);
    let knee = value / (value + KNEE);
    FLOOR + (1.0 - FLOOR) * knee
}

#[cfg(test)]
mod tests {
    use super::meter_fraction;

    #[test]
    fn a_louder_band_fills_more_of_the_meter() {
        let quiet = meter_fraction(0.01);
        let loud = meter_fraction(0.4);
        assert!(loud > quiet);
        assert!(quiet > 0.0);
    }

    #[test]
    fn silence_stays_near_the_floor_and_a_loud_band_fills_the_meter() {
        let silent = meter_fraction(0.0);
        let loud = meter_fraction(10.0);
        assert!(silent < 0.05);
        assert!(silent > 0.0);
        assert!(loud > 0.9);
    }
}
