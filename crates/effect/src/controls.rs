// SPDX-License-Identifier: GPL-2.0-or-later

//! Look controls an effect declares, and the values the panel sets.

use std::collections::BTreeMap;

/// One Look control. The panel draws it from this description alone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Control {
    /// Stable id used in `settings.toml`, such as `mirrors`.
    pub id: &'static str,
    /// Label in the panel.
    pub label: &'static str,
    /// One sentence shown when hovering the control.
    pub help: &'static str,
    /// What kind of control it is, with its range and default.
    pub kind: ControlKind,
}

/// The kinds of control the panel knows how to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ControlKind {
    /// A continuous slider.
    Slider {
        /// Lowest value.
        min: f32,
        /// Highest value.
        max: f32,
        /// Starting value.
        default: f32,
    },
    /// Whole numbers with minus and plus buttons.
    Stepper {
        /// Lowest value.
        min: i32,
        /// Highest value.
        max: i32,
        /// Starting value.
        default: i32,
    },
    /// A row of swatches from [`crate::color::PALETTES`]. The value is an index.
    Palette {
        /// Index of the starting palette.
        default: usize,
    },
    /// On or off. The value is 1 or 0.
    Toggle {
        /// Starting state.
        default: bool,
    },
}

impl Control {
    /// The value a fresh install uses.
    #[must_use]
    pub fn default_value(&self) -> f32 {
        match self.kind {
            ControlKind::Slider { default, .. } => default,
            ControlKind::Stepper { default, .. } => int_f32(default),
            ControlKind::Palette { default } => small_f32(default),
            ControlKind::Toggle { default } => f32::from(u8::from(default)),
        }
    }

    /// `value` held to what this control allows. Non-numbers become the default.
    #[must_use]
    pub fn clamp(&self, value: f32) -> f32 {
        if !value.is_finite() {
            return self.default_value();
        }
        match self.kind {
            ControlKind::Slider { min, max, .. } => value.clamp(min, max),
            ControlKind::Stepper { min, max, .. } => {
                value.round().clamp(int_f32(min), int_f32(max))
            }
            ControlKind::Palette { .. } => {
                let last = small_f32(crate::color::PALETTES.len().saturating_sub(1));
                value.round().clamp(0.0, last)
            }
            ControlKind::Toggle { .. } => {
                if value >= 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// Every Look value of one effect, with defaults filled in.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Look {
    values: Vec<(&'static str, f32)>,
}

impl Look {
    /// Resolves stored values against `controls`. Unknown ids are dropped and
    /// missing ones take their defaults, so old settings files keep working.
    #[must_use]
    pub fn resolve(controls: &'static [Control], stored: &BTreeMap<String, f32>) -> Self {
        let values = controls
            .iter()
            .map(|control| {
                let value =
                    stored.get(control.id).copied().unwrap_or_else(|| control.default_value());
                (control.id, control.clamp(value))
            })
            .collect();
        Self { values }
    }

    /// The value of control `id`, or 0 when the effect declared no such control.
    #[must_use]
    pub fn get(&self, id: &str) -> f32 {
        self.values.iter().find(|(name, _)| *name == id).map_or(0.0, |(_, value)| *value)
    }

    /// Control `id` as a whole number, such as a stepper or a palette index.
    #[must_use]
    pub fn index(&self, id: &str) -> usize {
        to_index(self.get(id))
    }
}

/// Stepper bounds are small whole numbers.
#[allow(clippy::cast_precision_loss)]
const fn int_f32(value: i32) -> f32 {
    value as f32
}

/// Palette indices are small.
#[allow(clippy::cast_precision_loss)]
const fn small_f32(value: usize) -> f32 {
    value as f32
}

/// Values were rounded and clamped to small non-negative numbers.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_index(value: f32) -> usize {
    value.round().max(0.0) as usize
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{Control, ControlKind, Look};

    const CONTROLS: &[Control] = &[
        Control {
            id: "mirrors",
            label: "Mirrors",
            help: "",
            kind: ControlKind::Stepper { min: 3, max: 12, default: 6 },
        },
        Control {
            id: "palette",
            label: "Palette",
            help: "",
            kind: ControlKind::Palette { default: 1 },
        },
    ];

    #[test]
    fn missing_values_take_defaults_and_bad_ones_are_clamped() {
        let mut stored = BTreeMap::new();
        stored.insert("mirrors".to_owned(), 40.0);
        stored.insert("gone".to_owned(), 1.0);
        let look = Look::resolve(CONTROLS, &stored);
        assert_eq!(look.index("mirrors"), 12);
        assert_eq!(look.index("palette"), 1);
        assert!(look.get("gone").abs() < f32::EPSILON);
    }
}
