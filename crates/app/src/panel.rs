// SPDX-License-Identifier: GPL-2.0-or-later

//! The panel on the left of the picture.
//!
//! From the top: the effect, the display, ten band pills, Feel, and the
//! effect's own Look controls. Look is drawn from what the effect declares,
//! so a new effect never needs panel code.

use std::sync::LazyLock;

use aether_bands::{BAND_COUNT, LABELS};
use aether_drive::Weights;
use aether_effect::color::{PALETTES, sample};
use aether_effect::{ControlKind, EffectInfo};
use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, Vec2, pos2, vec2,
};

use crate::settings::Settings;

/// Width of the panel in points.
pub const WIDTH: f32 = 300.0;

/// A display the picker can offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayChoice {
    /// Connector name, stored in settings.
    pub connector: String,
    /// What the picker shows.
    pub label: String,
}

/// What the panel shows besides settings.
pub struct View<'a> {
    pub info: &'static EffectInfo,
    pub effects: &'a [&'static EffectInfo],
    pub displays: &'a [DisplayChoice],
    pub levels: &'a [f32; BAND_COUNT],
    pub hits: &'a [f32; BAND_COUNT],
    pub status: &'a str,
}

/// What the user changed this frame.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Changes {
    pub effect: bool,
    pub display: bool,
    pub settings: bool,
    pub hide: bool,
}

/// Applies the panel's look to `ctx`.
pub fn style(ctx: &egui::Context, accent: [u8; 3]) {
    let accent = Color32::from_rgb(accent[0], accent[1], accent[2]);
    let mut visuals = egui::Visuals::dark();
    visuals.selection.bg_fill = accent;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.slider_trailing_fill = true;
    ctx.set_visuals(visuals);
    ctx.global_style_mut(|style| {
        style.spacing.slider_width = 150.0;
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.interaction.tooltip_delay = 0.25;
    });
}

/// Draws the panel. Returns what changed.
pub fn show(ui: &mut Ui, settings: &mut Settings, view: &View<'_>) -> Changes {
    let mut changes = Changes::default();
    let frame = egui::Frame::new()
        .fill(Color32::from_black_alpha(200))
        .inner_margin(egui::Margin::symmetric(18, 16));
    egui::Panel::left("aether-panel")
        .exact_size(WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Aether").size(20.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .small_button("Hide")
                            .on_hover_text("Hide the panel. Press S to bring it back.")
                            .clicked()
                        {
                            changes.hide = true;
                        }
                    });
                });
                ui.add_space(8.0);
                effect_and_display(ui, settings, view, &mut changes);
                ui.add_space(10.0);
                section(ui, "BANDS");
                bands(ui, settings, view, &mut changes);
                ui.add_space(10.0);
                section(ui, "FEEL");
                feel(ui, settings, &mut changes);
                if !view.info.controls.is_empty() {
                    ui.add_space(10.0);
                    section(ui, "LOOK");
                    look(ui, settings, view.info, &mut changes);
                }
                ui.add_space(14.0);
                ui.label(RichText::new(view.status).small().weak());
                ui.label(RichText::new("S hides the panel · Esc closes Aether").small().weak());
            });
        });
    changes
}

fn section(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).small().strong().color(Color32::from_gray(170)));
    ui.add_space(2.0);
}

fn effect_and_display(
    ui: &mut Ui,
    settings: &mut Settings,
    view: &View<'_>,
    changes: &mut Changes,
) {
    egui::Grid::new("pickers").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
        ui.label("Effect");
        egui::ComboBox::from_id_salt("effect").width(190.0).selected_text(view.info.name).show_ui(
            ui,
            |ui| {
                for info in view.effects {
                    if ui.selectable_label(info.id == view.info.id, info.name).clicked()
                        && info.id != view.info.id
                    {
                        info.id.clone_into(&mut settings.effect);
                        changes.effect = true;
                        changes.settings = true;
                    }
                }
            },
        );
        ui.end_row();

        ui.label("Display");
        let current = view
            .displays
            .iter()
            .find(|choice| choice.connector == settings.display)
            .map_or("Primary display", |choice| choice.label.as_str());
        egui::ComboBox::from_id_salt("display").width(190.0).selected_text(current).show_ui(
            ui,
            |ui| {
                if ui.selectable_label(settings.display.is_empty(), "Primary display").clicked()
                    && !settings.display.is_empty()
                {
                    settings.display.clear();
                    changes.display = true;
                    changes.settings = true;
                }
                for choice in view.displays {
                    if ui
                        .selectable_label(choice.connector == settings.display, &choice.label)
                        .clicked()
                        && choice.connector != settings.display
                    {
                        settings.display.clone_from(&choice.connector);
                        changes.display = true;
                        changes.settings = true;
                    }
                }
            },
        );
        ui.end_row();
    });
}

fn bands(ui: &mut Ui, settings: &mut Settings, view: &View<'_>, changes: &mut Changes) {
    let accent = Color32::from_rgb(view.info.accent[0], view.info.accent[1], view.info.accent[2]);
    for index in 0..BAND_COUNT {
        let pill = Pill {
            index,
            level: view.levels[index],
            hit: view.hits[index],
            role: view.info.band_roles[index],
            accent,
        };
        if pill.show(ui, &mut settings.bands) {
            changes.settings = true;
        }
    }
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let reset = ui.add_enabled(
            settings.bands != Weights::default(),
            egui::Button::new("Reset bands").small(),
        );
        if reset.on_hover_text("Put every band back to 100%.").clicked() {
            settings.bands = Weights::default();
            changes.settings = true;
        }
    });
}

/// One band: a pill that fills with the band's level and a handle that sets
/// how much the picture follows it.
struct Pill {
    index: usize,
    level: f32,
    hit: f32,
    role: &'static str,
    accent: Color32,
}

const PILL_HEIGHT: f32 = 20.0;
const HANDLE_WIDTH: f32 = 6.0;

impl Pill {
    fn show(&self, ui: &mut Ui, weights: &mut Weights) -> bool {
        let (rect, response) = ui
            .allocate_exact_size(vec2(ui.available_width(), PILL_HEIGHT), Sense::click_and_drag());
        let mut changed = false;
        let track = rect.shrink2(vec2(HANDLE_WIDTH * 0.5, 0.0));
        if response.double_clicked() {
            weights.0[self.index] = 1.0;
            changed = true;
        } else if (response.dragged() || response.clicked())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let mut wanted = ((pointer.x - track.left()) / track.width() * Weights::MAX)
                .clamp(0.0, Weights::MAX);
            if (wanted - 1.0).abs() < 0.04 {
                wanted = 1.0;
            }
            let shift = ui.input(|input| input.modifiers.shift);
            if shift && response.dragged() {
                let delta = wanted - weights.0[self.index];
                for value in &mut weights.0 {
                    *value = (*value + delta).clamp(0.0, Weights::MAX);
                }
            } else {
                weights.0[self.index] = wanted;
            }
            changed = true;
        }
        let weight = weights.0[self.index];

        let painter = ui.painter_at(rect.expand(2.0));
        let radius = CornerRadius::same(10);
        painter.rect_filled(rect, radius, Color32::from_white_alpha(16));
        let level = self.level.clamp(0.0, 1.0);
        if level > 0.002 {
            let fill = Rect::from_min_max(
                rect.min,
                pos2(rect.left() + rect.width() * level, rect.bottom()),
            );
            let strength = 0.45 + 0.4 * (weight / Weights::MAX).min(1.0);
            painter.rect_filled(fill, radius, self.accent.gamma_multiply(strength));
            // A hit flashes the fill.
            let hit = self.hit.clamp(0.0, 1.0);
            if hit > 0.05 {
                painter.rect_filled(fill, radius, Color32::from_white_alpha(alpha(hit * 110.0)));
            }
        }
        // The 100% mark.
        let middle = track.left() + track.width() * 0.5;
        painter.line_segment(
            [pos2(middle, rect.top() + 5.0), pos2(middle, rect.bottom() - 5.0)],
            Stroke::new(1.0, Color32::from_white_alpha(40)),
        );

        let label = LABELS[self.index];
        painter.text(
            pos2(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.0),
            Color32::from_gray(225),
        );
        let active = response.hovered() || response.dragged();
        if active || (weight - 1.0).abs() > 0.005 {
            let percent = format!("{:.0}%", weight * 100.0);
            let color = if active { Color32::WHITE } else { Color32::from_gray(150) };
            painter.text(
                pos2(rect.right() - 12.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                percent,
                FontId::proportional(11.0),
                color,
            );
        }

        let x = track.left() + track.width() * (weight / Weights::MAX);
        let handle = Rect::from_center_size(
            Pos2::new(x, rect.center().y),
            Vec2::new(HANDLE_WIDTH, PILL_HEIGHT + 4.0),
        );
        let handle_color = if active { Color32::WHITE } else { Color32::from_gray(215) };
        painter.rect_filled(handle, CornerRadius::same(3), handle_color);
        painter.rect_stroke(
            handle,
            CornerRadius::same(3),
            Stroke::new(1.0, Color32::from_black_alpha(120)),
            StrokeKind::Outside,
        );

        response.on_hover_ui(|ui| {
            ui.label(RichText::new(self.role).strong());
            ui.label("Drag to set how much the picture follows this band, from 0% to 200%.");
            ui.label(
                RichText::new("Double-click resets to 100%. Shift-drag moves all ten.")
                    .small()
                    .weak(),
            );
        });
        changed
    }
}

fn feel(ui: &mut Ui, settings: &mut Settings, changes: &mut Changes) {
    let feel = &mut settings.feel;
    egui::Grid::new("feel").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
        let percent = |value: f64, _: std::ops::RangeInclusive<usize>| format!("{:.0}%", value * 100.0);
        ui.label("Punch").on_hover_text("How hard sudden hits jolt the picture compared with steady sound. At 0% it follows only sustained sound.");
        changes.settings |= ui.add(egui::Slider::new(&mut feel.punch, 0.0..=2.0).custom_formatter(percent)).changed();
        ui.end_row();

        ui.label("Smoothness").on_hover_text("How quickly motion settles after a sound.");
        ui.horizontal(|ui| {
            ui.label(RichText::new("Snappy").small().weak());
            ui.spacing_mut().slider_width = 80.0;
            changes.settings |= ui.add(egui::Slider::new(&mut feel.smoothness, 0.0..=1.0).show_value(false)).changed();
            ui.label(RichText::new("Smooth").small().weak());
        });
        ui.end_row();

        ui.label("Speed").on_hover_text("How fast the picture travels on its own. The music adds on top. At 0% it moves only when sound pushes it.");
        changes.settings |= ui.add(egui::Slider::new(&mut feel.speed, 0.0..=2.0).custom_formatter(percent)).changed();
        ui.end_row();

        ui.label("Glow").on_hover_text("How brightly the light blooms.");
        changes.settings |= ui.add(egui::Slider::new(&mut feel.glow, 0.0..=2.0).custom_formatter(percent)).changed();
        ui.end_row();
    });
}

fn look(ui: &mut Ui, settings: &mut Settings, info: &'static EffectInfo, changes: &mut Changes) {
    let values = settings.look_mut(info.id);
    for control in info.controls {
        let stored = values.get(control.id).copied().unwrap_or_else(|| control.default_value());
        let mut value = control.clamp(stored);
        let before = value;
        match control.kind {
            ControlKind::Palette { .. } => {
                ui.label(control.label).on_hover_text(control.help);
                palette_row(ui, &mut value);
            }
            ControlKind::Stepper { min, max, .. } => {
                ui.horizontal(|ui| {
                    ui.label(control.label).on_hover_text(control.help);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        #[allow(clippy::cast_possible_truncation)]
                        let current = value.round() as i32;
                        if ui
                            .add_enabled(
                                current < max,
                                egui::Button::new("+").min_size(vec2(26.0, 22.0)),
                            )
                            .clicked()
                        {
                            value = f32_from(current + 1);
                        }
                        ui.label(RichText::new(current.to_string()).monospace().size(14.0));
                        if ui
                            .add_enabled(
                                current > min,
                                egui::Button::new("−").min_size(vec2(26.0, 22.0)),
                            )
                            .clicked()
                        {
                            value = f32_from(current - 1);
                        }
                    });
                });
            }
            ControlKind::Slider { min, max, .. } => {
                ui.horizontal(|ui| {
                    ui.label(control.label).on_hover_text(control.help);
                    ui.add(egui::Slider::new(&mut value, min..=max));
                });
            }
            ControlKind::Toggle { .. } => {
                let mut on = value > 0.5;
                if ui.checkbox(&mut on, control.label).on_hover_text(control.help).changed() {
                    value = if on { 1.0 } else { 0.0 };
                }
            }
        }
        if (value - before).abs() > f32::EPSILON {
            values.insert(control.id.to_owned(), control.clamp(value));
            changes.settings = true;
        }
    }
}

const SWATCH_SLICES: usize = 19;

static SWATCH_COLORS: LazyLock<Vec<[Color32; SWATCH_SLICES]>> = LazyLock::new(|| {
    PALETTES
        .iter()
        .map(|palette| {
            std::array::from_fn(|slice| {
                let position = f32_from_index(slice) / f32_from_index(SWATCH_SLICES);
                let [r, g, b] = sample(palette, position);
                egui::Rgba::from_rgb(r.max(0.0), g.max(0.0), b.max(0.0)).into()
            })
        })
        .collect()
});

fn palette_row(ui: &mut Ui, value: &mut f32) {
    let swatches = &*SWATCH_COLORS;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (index, palette) in PALETTES.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
            let painter = ui.painter_at(rect);
            let colors = &swatches[index];
            let step = rect.width() / f32_from_index(SWATCH_SLICES);
            for (slice, &color) in colors.iter().enumerate() {
                let left = rect.left() + step * f32_from_index(slice);
                let right = left + step;
                painter.rect_filled(
                    Rect::from_min_max(pos2(left, rect.top()), pos2(right + 0.5, rect.bottom())),
                    0.0,
                    color,
                );
            }
            let selected = (*value - f32_from_index(index)).abs() < 0.5;
            let stroke = if selected {
                Stroke::new(2.0, Color32::WHITE)
            } else if response.hovered() {
                Stroke::new(1.0, Color32::from_gray(200))
            } else {
                Stroke::new(1.0, Color32::from_black_alpha(160))
            };
            painter.rect_stroke(rect, CornerRadius::same(4), stroke, StrokeKind::Inside);
            if response.on_hover_text(palette.name).clicked() {
                *value = f32_from_index(index);
            }
        }
    });
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn alpha(value: f32) -> u8 {
    value.clamp(0.0, 255.0) as u8
}

#[allow(clippy::cast_precision_loss)]
fn f32_from(value: i32) -> f32 {
    value as f32
}

#[allow(clippy::cast_precision_loss)]
fn f32_from_index(value: usize) -> f32 {
    value as f32
}
