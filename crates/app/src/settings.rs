// SPDX-License-Identifier: GPL-2.0-or-later

//! `settings.toml`: everything the panel changes, owned by the app.
//!
//! The file lives at `$XDG_CONFIG_HOME/aether/settings.toml`, or
//! `~/.config/aether/settings.toml`. Unknown or broken values fall back to
//! defaults one by one, so an old or hand-edited file never stops Aether.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use aether_drive::{Feel, Weights};
use serde::{Deserialize, Serialize};

/// Everything the panel remembers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Id of the effect on screen.
    pub effect: String,
    /// Connector of the display to fill, or empty for the primary display.
    pub display: String,
    /// Whether the panel shows.
    pub panel_open: bool,
    /// Punch, Smoothness, Speed, and Glow.
    pub feel: Feel,
    /// How much the picture dances to each band.
    pub bands: Weights,
    /// Each effect's own Look values, by effect id and control id.
    pub effects: BTreeMap<String, BTreeMap<String, f32>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            effect: String::new(),
            display: String::new(),
            panel_open: true,
            feel: Feel::default(),
            bands: Weights::default(),
            effects: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// The same settings with every number in range.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.feel = self.feel.clamped();
        self.bands = self.bands.clamped();
        for values in self.effects.values_mut() {
            values.retain(|_, value| value.is_finite());
        }
        self
    }

    /// The stored Look values for `effect`.
    pub fn look_mut(&mut self, effect: &str) -> &mut BTreeMap<String, f32> {
        self.effects.entry(effect.to_owned()).or_default()
    }
}

/// Where settings are kept.
#[must_use]
pub fn path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("aether").join("settings.toml"))
}

/// Reads settings, or defaults when the file is missing or unreadable.
#[must_use]
pub fn load(path: &Path) -> Settings {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings::default(),
        Err(error) => {
            eprintln!("aether: {}: {error}", path.display());
            Settings::default()
        }
    }
}

/// Parses a settings file, keeping every section that still makes sense.
#[must_use]
pub fn parse(text: &str) -> Settings {
    if let Ok(settings) = toml::from_str::<Settings>(text) {
        return settings.sanitized();
    }
    // One bad value should not reset everything: take what parses.
    let Ok(table) = toml::from_str::<toml::Table>(text) else {
        eprintln!("aether: settings.toml is not TOML; using defaults");
        return Settings::default();
    };
    let mut settings = Settings::default();
    let field = |key: &str| table.get(key).cloned();
    if let Some(toml::Value::String(effect)) = field("effect") {
        settings.effect = effect;
    }
    if let Some(toml::Value::String(display)) = field("display") {
        settings.display = display;
    }
    if let Some(toml::Value::Boolean(open)) = field("panel_open") {
        settings.panel_open = open;
    }
    if let Some(feel) = field("feel").and_then(|value| value.try_into().ok()) {
        settings.feel = feel;
    }
    if let Some(bands) = field("bands").and_then(|value| value.try_into().ok()) {
        settings.bands = bands;
    }
    if let Some(effects) = field("effects").and_then(|value| value.try_into().ok()) {
        settings.effects = effects;
    }
    settings.sanitized()
}

/// Writes settings atomically: a temporary file, then a rename.
///
/// # Errors
/// The directory or file could not be written.
pub fn save(path: &Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = toml::to_string_pretty(settings).map_err(std::io::Error::other)?;
    let temporary = path.with_extension("toml.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::{Settings, parse};

    #[test]
    fn settings_round_trip() {
        let mut settings = Settings {
            effect: "kaleido".to_owned(),
            display: "DP-3".to_owned(),
            ..Settings::default()
        };
        settings.feel.punch = 1.5;
        settings.bands.0[3] = 0.25;
        settings.look_mut("kaleido").insert("mirrors".to_owned(), 8.0);
        let text = toml::to_string_pretty(&settings).expect("serializes");
        assert_eq!(parse(&text), settings);
    }

    #[test]
    fn missing_values_take_defaults() {
        let settings = parse("effect = \"kaleido\"\n[feel]\npunch = 0.5\n");
        assert_eq!(settings.effect, "kaleido");
        assert!((settings.feel.punch - 0.5).abs() < 1e-6);
        assert!((settings.feel.glow - 1.0).abs() < 1e-6);
        assert!(settings.panel_open);
    }

    #[test]
    fn one_bad_section_keeps_the_rest() {
        let settings = parse("effect = \"kaleido\"\nbands = \"loud\"\n[feel]\nspeed = 9.0\n");
        assert_eq!(settings.effect, "kaleido");
        assert_eq!(settings.bands, Settings::default().bands);
        assert!((settings.feel.speed - 2.0).abs() < 1e-6, "out of range values clamp");
    }

    #[test]
    fn garbage_gives_defaults() {
        assert_eq!(parse("{{{"), Settings::default());
    }
}
