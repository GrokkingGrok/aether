// SPDX-License-Identifier: GPL-2.0-or-later

//! The hideable panel on the left of the field.
//!
//! It slides in from the left edge and spans the window from top to bottom.
//! It edits [`aether_protocol::Settings`] in place. The caller publishes a
//! change and moves the window when the chosen display changes. `S` is handled
//! outside egui so it still works while a slider is focused. The caller steps
//! this every frame so the slide plays on the way out.

use aether_analysis::Bands;
use aether_protocol::{DisplayInfo, EffectId, Emphasis, Settings};
use winit::window::Window;

use crate::meter::{BAND_COLORS, BAND_LABELS, meter_fraction};

/// Triangles and texture updates for one panel frame.
pub(crate) struct Paint {
    /// Tessellated egui meshes. Empty when the panel is hidden.
    pub jobs: Vec<egui::ClippedPrimitive>,
    /// Font and image atlas changes since the previous frame.
    pub textures: egui::TexturesDelta,
    /// Physical pixels per egui point, used to place the meshes.
    pub pixels_per_point: f32,
}

impl Paint {
    pub(crate) fn empty(pixels_per_point: f32) -> Self {
        Self { jobs: Vec::new(), textures: egui::TexturesDelta::default(), pixels_per_point }
    }
}

/// egui state for the one Aether window.
pub(crate) struct Panel {
    context: egui::Context,
    state: egui_winit::State,
}

impl Panel {
    /// Builds the panel for `window`.
    pub(crate) fn new(window: &Window) -> Self {
        let context = egui::Context::default();
        context.set_visuals(egui::Visuals::dark());
        let state = egui_winit::State::new(
            context.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(scale_factor(window)),
            window.theme(),
            None,
        );
        Self { context, state }
    }

    /// Feeds one window event. The caller still sees Escape and `S`.
    pub(crate) fn on_event(
        &mut self,
        window: &Window,
        event: &winit::event::WindowEvent,
    ) -> egui_winit::EventResponse {
        self.state.on_window_event(window, event)
    }

    /// Draws the panel and writes edits into `settings`.
    pub(crate) fn show(
        &mut self,
        window: &Window,
        settings: &mut Settings,
        displays: &[DisplayInfo],
        bands: Bands,
    ) -> Paint {
        let raw = self.state.take_egui_input(window);
        let full = self.context.run(raw, |ctx| {
            apply_accent(ctx, settings.effect);
            paint(ctx, settings, displays, bands);
        });
        self.state.handle_platform_output(window, full.platform_output);
        let pixels_per_point = full.pixels_per_point;
        let jobs = self.context.tessellate(full.shapes, pixels_per_point);
        Paint { jobs, textures: full.textures_delta, pixels_per_point }
    }
}

/// The toolkit scale as egui's point size.
///
/// egui stores pixels-per-point as `f32`. The fraction lost from the `f64`
/// scale is smaller than a subpixel.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub(crate) fn scale_factor(window: &Window) -> f32 {
    window.scale_factor() as f32
}

fn apply_accent(ctx: &egui::Context, effect: EffectId) {
    let accent = match effect {
        EffectId::String => egui::Color32::from_rgb(140, 96, 242),
        EffectId::Nebula => egui::Color32::from_rgb(64, 180, 176),
        EffectId::Ferro => egui::Color32::from_rgb(120, 168, 190),
        EffectId::Accrete => egui::Color32::from_rgb(196, 140, 92),
    };
    ctx.style_mut(|style| {
        style.visuals.selection.bg_fill = accent;
        style.visuals.widgets.active.bg_fill = accent;
        style.visuals.widgets.active.weak_bg_fill = accent;
    });
}

/// Outer width of the drawer, in points. The slide travels by this much.
const DRAWER_WIDTH: f32 = 300.0;

fn paint(ctx: &egui::Context, settings: &mut Settings, displays: &[DisplayInfo], bands: Bands) {
    let open =
        ctx.animate_bool_with_time(egui::Id::new("aether-drawer"), settings.panel_open, 0.18);
    if open <= 0.001 {
        return;
    }
    let x = (open - 1.0) * DRAWER_WIDTH;
    egui::Area::new(egui::Id::new("aether-panel"))
        .fixed_pos(egui::pos2(x, 0.0))
        .order(egui::Order::Foreground)
        .fade_in(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(16, 12))
                .corner_radius(0.0)
                .fill(egui::Color32::from_rgba_unmultiplied(12, 14, 20, 220))
                .stroke(egui::Stroke::new(1.0, egui::Color32::from_white_alpha(28)))
                .show(ui, |ui| {
                    let height = (ctx.screen_rect().height() - 24.0).max(0.0);
                    ui.set_width(DRAWER_WIDTH - 32.0);
                    ui.set_min_height(height);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.spacing_mut().slider_width = 150.0;
                    drawer_rows(ui, settings, displays, bands);
                });
        });
}

fn drawer_rows(ui: &mut egui::Ui, settings: &mut Settings, displays: &[DisplayInfo], bands: Bands) {
    ui.heading("Aether");
    effect_row(ui, settings);
    section(ui, "Display");
    display_rows(ui, settings, displays);
    section(ui, "Response");
    response_rows(ui, settings);
    section(ui, "Balance");
    balance_rows(ui, settings);
    ui.label("Mids stay at full strength.");
    section(ui, "Look");
    look_rows(ui, settings);
    section(ui, "Bands");
    meter_rows(ui, bands);
    let spare = (ui.available_height() - 28.0).max(0.0);
    ui.add_space(spare);
    if ui.button("Hide (S)").clicked() {
        settings.panel_open = false;
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(title).strong());
}

fn effect_row(ui: &mut egui::Ui, settings: &mut Settings) {
    let label = match settings.effect {
        EffectId::String => "Quantum string",
        EffectId::Nebula => "Nebula",
        EffectId::Ferro => "Ferrofluid",
        EffectId::Accrete => "Accrete",
    };
    egui::ComboBox::from_id_salt("effect").selected_text(label).show_ui(ui, |ui| {
        ui.selectable_value(&mut settings.effect, EffectId::String, "Quantum string");
        ui.selectable_value(&mut settings.effect, EffectId::Nebula, "Nebula");
        ui.selectable_value(&mut settings.effect, EffectId::Ferro, "Ferrofluid");
        ui.selectable_value(&mut settings.effect, EffectId::Accrete, "Accrete");
    });
}

fn display_rows(ui: &mut egui::Ui, settings: &mut Settings, displays: &[DisplayInfo]) {
    if displays.is_empty() {
        ui.label("Primary display");
        return;
    }
    for display in displays {
        let selected = display_selected(settings, display, displays);
        if ui.selectable_label(selected, display_label(display)).clicked() {
            settings.target_display.clone_from(&display.connector);
        }
    }
}

fn display_selected(settings: &Settings, display: &DisplayInfo, displays: &[DisplayInfo]) -> bool {
    if !settings.target_display.is_empty() {
        return settings.target_display == display.connector;
    }
    if displays.iter().any(|item| item.primary) {
        return display.primary;
    }
    displays.first().is_some_and(|item| item.connector == display.connector)
}

fn display_label(display: &DisplayInfo) -> String {
    if display.connector.is_empty() {
        return "Display".to_owned();
    }
    if display.primary {
        format!("{} · primary", display.connector)
    } else {
        display.connector.clone()
    }
}

fn response_rows(ui: &mut egui::Ui, settings: &mut Settings) {
    slider(ui, &mut settings.sensitivity, 0.25..=4.0, "Sensitivity");
    slider(ui, &mut settings.dynamics, 0.35..=1.4, "Dynamics");
    slider(ui, &mut settings.release, 0.1..=0.5, "Release");
}

fn balance_rows(ui: &mut egui::Ui, settings: &mut Settings) {
    for axis in Emphasis::axes() {
        let mut value = settings.emphasis.get(axis.id);
        let response = slider(ui, &mut value, 0.0..=2.0, axis.label);
        if response.changed() {
            let _ = settings.emphasis.set(axis.id, value);
        }
    }
}

fn look_rows(ui: &mut egui::Ui, settings: &mut Settings) {
    slider(ui, &mut settings.glow, 0.0..=2.0, "Glow");
    slider(ui, &mut settings.particles, 0.0..=2.0, "Particles");
    slider(ui, &mut settings.color, 0.0..=1.0, "Color");
    slider(ui, &mut settings.motion, 0.0..=2.0, "Motion");
    slider(ui, &mut settings.size, 0.0..=2.0, "Size");
    ui.label("Particles: limit. Color: drift. Size: average.");
    ui.checkbox(&mut settings.symmetry, "Mirror");
    seed_row(ui, settings);
}

fn seed_row(ui: &mut egui::Ui, settings: &mut Settings) {
    let mut value = seed_as_f32(settings.nebula_seed);
    let response = ui.add(egui::Slider::new(&mut value, 0.0..=9999.0).integer().text("Seed"));
    if response.changed() {
        settings.nebula_seed = f32_as_seed(value);
    }
}

/// `0..=9999` is exact in `f32`.
#[allow(clippy::cast_precision_loss)]
fn seed_as_f32(seed: i32) -> f32 {
    seed as f32
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn f32_as_seed(value: f32) -> i32 {
    value.round().clamp(0.0, 9999.0) as i32
}

fn slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    label: &str,
) -> egui::Response {
    ui.add(egui::Slider::new(value, range).text(label).min_decimals(2).max_decimals(2))
}

fn meter_rows(ui: &mut egui::Ui, bands: Bands) {
    let values = bands.as_array();
    for (index, label) in BAND_LABELS.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.add_sized([72.0, 14.0], egui::Label::new(*label));
            ui.add(
                egui::ProgressBar::new(meter_fraction(values[index]))
                    .fill(BAND_COLORS[index])
                    .desired_height(12.0),
            );
        });
    }
}
