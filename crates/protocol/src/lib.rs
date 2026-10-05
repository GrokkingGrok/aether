// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Newline-delimited JSON spoken between the extension and the renderer.
//!
//! The extension writes [`HostMessage`] values on the renderer's stdin. The
//! renderer writes [`RendererMessage`] values on stdout when the on-screen
//! panel changes a setting. `extension/protocol.js` builds the same JSON, and
//! both sides check `protocol/fixtures`.

mod monitor;

pub use monitor::{DisplayInfo, ToolkitMonitor, select_monitor};

use serde::{Deserialize, Serialize};

/// Which picture is shown. The panel and the preferences share this value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EffectId {
    /// The quantum string.
    #[default]
    String,
    /// The nebulous fractal: smoke that pours and thins with the sound, plus gas.
    Nebula,
    /// Globs of ferrofluid in a field the music drives. Hits tear them apart.
    Ferro,
    /// A body that grows limbs and resorbs them.
    Accrete,
}

/// How many displays a future build will cover.
///
/// Version 1 only honors [`Self::Single`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DisplayMode {
    /// One connector, [`Settings::target_display`].
    #[default]
    Single,
    /// Reserved. The same frame on every display.
    Mirror,
    /// Reserved. One scene split across the displays.
    Span,
}

/// One named weight the panel can grow.
///
/// A new axis is a field on [`Emphasis`], an entry returned by [`Emphasis::axes`],
/// a `GSettings` key, a field in `extension/protocol.js`, and a preferences row.
/// The default weight is 1, which leaves that part of the sound unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmphasisAxis {
    /// Stable id used in JSON and `GSettings`, such as `low`.
    pub id: &'static str,
    /// Short name shown on the slider.
    pub label: &'static str,
}

/// Picture-only weights. They do not change the captured mix.
///
/// `low` covers sub, bass, and low-mid. `high` covers high-mid and air.
/// Mid stays at 1. See [`Emphasis::axes`] for how to add another axis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Emphasis {
    /// Weight for the low bands. `1` leaves them unchanged.
    #[serde(default = "default_emphasis_weight")]
    pub low: f32,
    /// Weight for the high bands. `1` leaves them unchanged.
    #[serde(default = "default_emphasis_weight")]
    pub high: f32,
}

impl Default for Emphasis {
    fn default() -> Self {
        Self { low: default_emphasis_weight(), high: default_emphasis_weight() }
    }
}

impl Emphasis {
    /// The axes the panel draws, in slider order.
    #[must_use]
    pub const fn axes() -> [EmphasisAxis; 2] {
        [EmphasisAxis { id: "low", label: "Low" }, EmphasisAxis { id: "high", label: "High" }]
    }

    /// Weight for `id`, or `1` when `id` is not an axis this version knows.
    #[must_use]
    pub fn get(self, id: &str) -> f32 {
        match id {
            "low" => self.low,
            "high" => self.high,
            _ => default_emphasis_weight(),
        }
    }

    /// Stores `value` for `id`. Returns false when `id` is not a known axis.
    pub fn set(&mut self, id: &str, value: f32) -> bool {
        match id {
            "low" => self.low = value,
            "high" => self.high = value,
            _ => return false,
        }
        true
    }
}

/// Values the extension and the panel agree on.
///
/// Numeric ranges match the `GSettings` schema. Missing JSON fields use the same
/// defaults as a fresh install, not the zero value of the Rust type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Display layout. Only `single` is read in this version.
    #[serde(default)]
    pub display_mode: DisplayMode,
    /// Connector name for [`DisplayMode::Single`]. Empty means the primary display.
    #[serde(default)]
    pub target_display: String,
    /// Executable name looked up on `PATH`.
    #[serde(default = "default_renderer_command")]
    pub renderer_command: String,
    /// Which picture to draw.
    #[serde(default)]
    pub effect: EffectId,
    /// Scales how large the sound appears. `1` aims at a typical music level.
    #[serde(default = "default_sensitivity")]
    pub sensitivity: f32,
    /// Exponent on band energy. Lower values keep quiet sounds easier to see.
    #[serde(default = "default_dynamics")]
    pub dynamics: f32,
    /// Seconds a band takes to fall after the sound does.
    #[serde(default = "default_release")]
    pub release: f32,
    /// Picture weights. Mid is not an entry; it stays at full strength.
    #[serde(default)]
    pub emphasis: Emphasis,
    /// Bloom strength. `1` is nominal. This does not move the picture.
    #[serde(default = "default_amount")]
    pub glow: f32,
    /// On the string, a multiplier on sparks, embers, and their speed.
    /// On the nebula, the maximum birth rate. The music sets the nebula's rate
    /// and speed. On the ferrofluid, how much fluid there is.
    /// On accrete, the limit on how many globs bass and sub can raise.
    /// `0` emits nothing. `1` is nominal.
    #[serde(default = "default_amount")]
    pub particles: f32,
    /// On the string, a hue offset in turns.
    /// On the nebula, how fast the color drifts with the music.
    /// On the ferrofluid, how fast glob hues drift with the music. `0` holds
    /// each glob's color. Globs mix when they combine.
    /// On accrete, how fast limb hues drift. `0` holds each limb's color.
    /// Touching limbs mix. On the string and the nebula, `0` holds the
    /// sound's own color.
    #[serde(default = "default_hue")]
    pub color: f32,
    /// Scales idle drift, the camera, the ferrofluid's flow, and accrete's flow.
    /// `0` holds the picture still.
    #[serde(default = "default_amount")]
    pub motion: f32,
    /// On accrete, the target average size of a main body. `0` is 10% of the
    /// screen height, `1` is the middle, and `2` is 75%. Loudness times the
    /// pace of the onsets moves the body around that average. On the
    /// ferrofluid, the size of the drops, from 55% at `0` to 145% at `2`.
    /// The string and the nebula ignore this.
    #[serde(default = "default_amount")]
    pub size: f32,
    /// Folds the nebula and accrete across the middle. The string and the ferrofluid ignore this.
    #[serde(default)]
    pub symmetry: bool,
    /// Starting seed for the nebula's drift, accrete's flow, and the
    /// ferrofluid's first color and tears. The string ignores this.
    /// Range `0..=9999`.
    #[serde(default = "default_seed")]
    pub nebula_seed: i32,
    /// Whether the on-screen panel is visible. `S` toggles it.
    #[serde(default = "default_panel_open")]
    pub panel_open: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            display_mode: DisplayMode::default(),
            target_display: String::new(),
            renderer_command: default_renderer_command(),
            effect: EffectId::default(),
            sensitivity: default_sensitivity(),
            dynamics: default_dynamics(),
            release: default_release(),
            emphasis: Emphasis::default(),
            glow: default_amount(),
            particles: default_amount(),
            color: default_hue(),
            motion: default_amount(),
            size: default_amount(),
            symmetry: false,
            nebula_seed: default_seed(),
            panel_open: default_panel_open(),
        }
    }
}

impl Settings {
    /// Clamps the numeric knobs to the ranges the schema and the panel share.
    ///
    /// Sensitivity is `0.25..=4`, dynamics `0.35..=1.4`, release `0.1..=0.5`,
    /// each emphasis weight `0..=2`, glow, particles, motion, and size `0..=2`,
    /// color `0..=1`, and the nebula seed `0..=9999`. A non-finite number
    /// becomes the default.
    #[must_use]
    pub fn sanitized(self) -> Self {
        Self {
            display_mode: self.display_mode,
            target_display: self.target_display,
            renderer_command: self.renderer_command,
            effect: self.effect,
            sensitivity: finite_in(self.sensitivity, 0.25, 4.0, default_sensitivity()),
            dynamics: finite_in(self.dynamics, 0.35, 1.4, default_dynamics()),
            release: finite_in(self.release, 0.1, 0.5, default_release()),
            emphasis: Emphasis {
                low: finite_in(self.emphasis.low, 0.0, 2.0, default_emphasis_weight()),
                high: finite_in(self.emphasis.high, 0.0, 2.0, default_emphasis_weight()),
            },
            glow: finite_in(self.glow, 0.0, 2.0, default_amount()),
            particles: finite_in(self.particles, 0.0, 2.0, default_amount()),
            color: finite_in(self.color, 0.0, 1.0, default_hue()),
            motion: finite_in(self.motion, 0.0, 2.0, default_amount()),
            size: finite_in(self.size, 0.0, 2.0, default_amount()),
            symmetry: self.symmetry,
            nebula_seed: self.nebula_seed.clamp(0, 9_999),
            panel_open: self.panel_open,
        }
    }
}

fn default_renderer_command() -> String {
    "aether".to_owned()
}

const fn default_sensitivity() -> f32 {
    1.0
}

const fn default_dynamics() -> f32 {
    0.7
}

const fn default_release() -> f32 {
    0.25
}

const fn default_emphasis_weight() -> f32 {
    1.0
}

const fn default_amount() -> f32 {
    1.0
}

const fn default_hue() -> f32 {
    0.0
}

const fn default_seed() -> i32 {
    1
}

const fn default_panel_open() -> bool {
    true
}

fn finite_in(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() { value.clamp(min, max) } else { fallback }
}

/// A message from the extension to the renderer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum HostMessage {
    /// Initial configuration, including the display list.
    Hello {
        /// Current settings.
        settings: Settings,
        /// Connected displays, in compositor order.
        displays: Vec<DisplayInfo>,
    },
    /// A later change. The display list from [`Self::Hello`] stays.
    Settings {
        /// Current settings.
        settings: Settings,
    },
    /// Ask the renderer to close.
    Quit,
}

/// A message from the renderer to the extension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum RendererMessage {
    /// The on-screen panel changed a value. The extension writes it to `GSettings`.
    Settings {
        /// Settings after the edit.
        settings: Settings,
    },
}

/// Parses one JSON line from the extension.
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

/// Parses one JSON line from the renderer.
///
/// # Errors
/// The line is not a [`RendererMessage`].
pub fn decode_renderer_line(line: &str) -> Result<RendererMessage, serde_json::Error> {
    serde_json::from_str(line)
}

/// Encodes a renderer message as one JSON line, including the trailing newline.
///
/// # Errors
/// Serialization failed. The stock messages do not fail.
pub fn encode_renderer_line(message: &RendererMessage) -> Result<String, serde_json::Error> {
    Ok(format!("{}\n", serde_json::to_string(message)?))
}

#[cfg(test)]
mod tests {
    use super::{
        DisplayInfo, DisplayMode, EffectId, Emphasis, HostMessage, RendererMessage, Settings,
        decode_host_line, decode_renderer_line,
    };
    use std::path::Path;

    fn fixture(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../protocol/fixtures").join(name);
        std::fs::read_to_string(path).expect("fixture should exist")
    }

    fn sample_settings() -> Settings {
        Settings {
            display_mode: DisplayMode::Single,
            target_display: "HDMI-1".to_owned(),
            renderer_command: "aether".to_owned(),
            effect: EffectId::String,
            sensitivity: 1.0,
            dynamics: 0.7,
            release: 0.25,
            emphasis: Emphasis { low: 1.0, high: 1.0 },
            glow: 1.0,
            particles: 1.0,
            color: 0.0,
            motion: 1.0,
            size: 1.0,
            symmetry: false,
            nebula_seed: 1,
            panel_open: true,
        }
    }

    fn sample_hello() -> HostMessage {
        HostMessage::Hello {
            settings: sample_settings(),
            displays: vec![DisplayInfo {
                connector: "HDMI-1".to_owned(),
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                primary: true,
                scale: 1.0,
            }],
        }
    }

    #[test]
    fn hello_fixture_round_trips() {
        let decoded = decode_host_line(fixture("hello.json").trim()).expect("hello fixture");
        assert_eq!(decoded, sample_hello());
        let again = decode_host_line(super::encode_host_line(&decoded).expect("encode").trim())
            .expect("redecode");
        assert_eq!(again, decoded);
    }

    #[test]
    fn quit_fixture_round_trips() {
        let decoded = decode_host_line(fixture("quit.json").trim()).expect("quit fixture");
        assert_eq!(decoded, HostMessage::Quit);
    }

    #[test]
    fn settings_fixture_round_trips_both_directions() {
        let text = fixture("settings.json");
        let host = decode_host_line(text.trim()).expect("host settings");
        assert_eq!(host, HostMessage::Settings { settings: sample_settings() });
        let renderer = decode_renderer_line(text.trim()).expect("renderer settings");
        assert_eq!(renderer, RendererMessage::Settings { settings: sample_settings() });
        let again =
            decode_renderer_line(super::encode_renderer_line(&renderer).expect("encode").trim())
                .expect("redecode");
        assert_eq!(again, renderer);
    }

    #[test]
    fn a_hello_without_the_new_fields_keeps_the_panel_defaults() {
        let line = r#"{"op":"hello","settings":{"display_mode":"single","target_display":"HDMI-1","renderer_command":"aether","effect":"string"},"displays":[]}"#;
        let HostMessage::Hello { settings, displays } =
            decode_host_line(line).expect("partial hello")
        else {
            panic!("expected hello");
        };
        assert!(displays.is_empty());
        assert_eq!(settings, sample_settings());
    }

    #[test]
    fn out_of_range_knobs_clamp_to_the_schema() {
        let dirty = Settings {
            sensitivity: 99.0,
            dynamics: f32::NAN,
            release: -1.0,
            emphasis: Emphasis { low: -2.0, high: 9.0 },
            glow: 9.0,
            particles: -0.5,
            color: -1.0,
            motion: f32::NAN,
            size: 9.0,
            nebula_seed: 20_000,
            ..Settings::default()
        };
        let clean = dirty.sanitized();
        assert!((clean.sensitivity - 4.0).abs() < f32::EPSILON);
        assert!((clean.dynamics - 0.7).abs() < f32::EPSILON);
        assert!((clean.release - 0.1).abs() < f32::EPSILON);
        assert!((clean.emphasis.low - 0.0).abs() < f32::EPSILON);
        assert!((clean.emphasis.high - 2.0).abs() < f32::EPSILON);
        assert!((clean.glow - 2.0).abs() < f32::EPSILON);
        assert!((clean.particles - 0.0).abs() < f32::EPSILON);
        assert!((clean.color - 0.0).abs() < f32::EPSILON);
        assert!((clean.motion - 1.0).abs() < f32::EPSILON);
        assert!((clean.size - 2.0).abs() < f32::EPSILON);
        assert_eq!(clean.nebula_seed, 9_999);
        let low = Settings { nebula_seed: -4, ..Settings::default() }.sanitized();
        assert_eq!(low.nebula_seed, 0);
    }

    #[test]
    fn emphasis_axes_round_trip() {
        let mut emphasis = Emphasis::default();
        for axis in Emphasis::axes() {
            assert!(emphasis.set(axis.id, 1.5), "{}", axis.id);
            assert!((emphasis.get(axis.id) - 1.5).abs() < f32::EPSILON);
        }
        assert!(!emphasis.set("mid", 2.0));
        assert!((emphasis.get("mid") - 1.0).abs() < f32::EPSILON);
        assert!((emphasis.low - 1.5).abs() < f32::EPSILON);
    }

    #[test]
    fn ferro_effect_is_named_ferro() {
        let line = serde_json::to_string(&EffectId::Ferro).expect("ferro encodes");
        assert_eq!(line, "\"ferro\"");
        let back: EffectId = serde_json::from_str(&line).expect("ferro decodes");
        assert_eq!(back, EffectId::Ferro);
    }

    #[test]
    fn accrete_effect_is_named_accrete() {
        let line = serde_json::to_string(&EffectId::Accrete).expect("accrete encodes");
        assert_eq!(line, "\"accrete\"");
        let back: EffectId = serde_json::from_str(&line).expect("accrete decodes");
        assert_eq!(back, EffectId::Accrete);
    }
}
