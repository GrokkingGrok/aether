// SPDX-License-Identifier: GPL-2.0-or-later

//! The window: one frame of listening, driving, drawing, and the panel.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use aether_audio::Listener;
use aether_bands::{BAND_COUNT, BandFeed};
use aether_drive::Driver;
use aether_effect::{Effect, EffectInfo, Gpu as EffectGpu, Look, Update};
use aether_protocol::{DisplayInfo, HostMessage, ToolkitMonitor, select_monitor};
use aether_render::{Layers, Renderer, UiLayer, UiPaint};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::monitor::MonitorHandle;
use winit::window::{Fullscreen, Window, WindowId};

use crate::gpu::Gpu;
use crate::panel::{self, DisplayChoice, View};
use crate::screenshot::Screenshot;
use crate::settings::{self, Settings};

/// How long switching effects cross-fades.
const CROSSFADE_SECS: f32 = 0.5;
/// Settings are written this long after the last change.
const SAVE_AFTER: Duration = Duration::from_millis(800);

/// How the app was started.
pub struct Launch {
    pub settings: Settings,
    pub settings_path: Option<PathBuf>,
    pub displays: Vec<DisplayInfo>,
    pub inbox: Option<Receiver<HostMessage>>,
    pub windowed: bool,
}

struct Live {
    window: Arc<Window>,
    gpu: Gpu,
    renderer: Renderer,
    ui: UiLayer,
    egui: egui_winit::State,
}

/// The running app.
pub struct App {
    launch: Launch,
    feed: BandFeed,
    listener: Listener,
    driver: Driver,
    live: Option<Live>,
    effect: Box<dyn Effect>,
    fading: Option<(Box<dyn Effect>, f32)>,
    egui_ctx: egui::Context,
    levels: [f32; BAND_COUNT],
    hits: [f32; BAND_COUNT],
    last_frame: Instant,
    dirty_since: Option<Instant>,
    choices: Vec<DisplayChoice>,
    textures: egui::TexturesDelta,
    screenshot: Option<Screenshot>,
}

impl App {
    /// An app that will open its window when the event loop starts.
    pub fn new(mut launch: Launch) -> Self {
        let entry = aether_registry::find_or_default(&launch.settings.effect);
        entry.info().id.clone_into(&mut launch.settings.effect);
        let feed = BandFeed::new();
        let listener = Listener::start(feed.clone());
        Self {
            launch,
            feed,
            listener,
            driver: Driver::new(),
            live: None,
            effect: (entry.make)(),
            fading: None,
            egui_ctx: egui::Context::default(),
            levels: [0.0; BAND_COUNT],
            hits: [0.0; BAND_COUNT],
            last_frame: Instant::now(),
            dirty_since: None,
            choices: Vec::new(),
            textures: egui::TexturesDelta::default(),
            screenshot: Screenshot::from_env(),
        }
    }

    fn settings(&self) -> &Settings {
        &self.launch.settings
    }

    #[allow(clippy::cast_possible_truncation)]
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let attributes = Window::default_attributes()
            .with_title("Aether")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(
            event_loop.create_window(attributes).map_err(|error| format!("window: {error}"))?,
        );
        let gpu = Gpu::new(Arc::clone(&window))?;
        eprintln!("aether: drawing on {}", gpu.adapter_name());
        let [width, height] = gpu.size();
        let renderer = Renderer::new(&gpu.device, gpu.format(), width, height);
        let ui = UiLayer::new(&gpu.device, gpu.format());
        let egui = egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );
        self.effect.prepare(&EffectGpu { device: &gpu.device, queue: &gpu.queue });
        panel::style(&self.egui_ctx, self.effect.info().accent);
        window.set_cursor_visible(self.settings().panel_open);
        self.choices = display_choices(event_loop, &self.launch.displays);
        self.live = Some(Live { window, gpu, renderer, ui, egui });
        self.place(event_loop);
        Ok(())
    }

    /// Puts the window fullscreen on the chosen display.
    fn place(&self, event_loop: &ActiveEventLoop) {
        let Some(live) = &self.live else { return };
        if self.launch.windowed {
            return;
        }
        let handles: Vec<MonitorHandle> = event_loop.available_monitors().collect();
        let toolkit: Vec<ToolkitMonitor> = handles.iter().map(toolkit_monitor).collect();
        let displays = if self.launch.displays.is_empty() {
            displays_from_toolkit(&toolkit)
        } else {
            self.launch.displays.clone()
        };
        let chosen = select_monitor(&displays, &self.settings().display, &toolkit)
            .and_then(|index| handles.get(index).cloned())
            .or_else(|| event_loop.primary_monitor())
            .or_else(|| handles.first().cloned());
        if let Some(monitor) = chosen {
            let size = monitor.size();
            eprintln!(
                "aether: fullscreen on {} ({}x{})",
                monitor.name().unwrap_or_else(|| "a display".to_owned()),
                size.width,
                size.height
            );
            live.window.set_fullscreen(Some(Fullscreen::Borderless(Some(monitor))));
        }
    }

    fn switch_effect(&mut self) {
        let entry = aether_registry::find_or_default(&self.launch.settings.effect);
        let mut next = (entry.make)();
        if let Some(live) = &self.live {
            next.prepare(&EffectGpu { device: &live.gpu.device, queue: &live.gpu.queue });
        }
        let old = std::mem::replace(&mut self.effect, next);
        self.fading = Some((old, 1.0));
        panel::style(&self.egui_ctx, self.effect.info().accent);
    }

    fn changed(&mut self) {
        self.dirty_since = Some(Instant::now());
    }

    fn save(&mut self) {
        self.dirty_since = None;
        if let Some(path) = &self.launch.settings_path
            && let Err(error) = settings::save(path, &self.launch.settings)
        {
            eprintln!("aether: saving {}: {error}", path.display());
        }
    }

    fn toggle_panel(&mut self) {
        self.launch.settings.panel_open = !self.launch.settings.panel_open;
        if let Some(live) = &self.live {
            live.window.set_cursor_visible(self.launch.settings.panel_open);
        }
        self.changed();
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().clamp(0.0, 0.1);
        self.last_frame = now;
        let Some([width, height]) = self.live.as_ref().map(|live| live.gpu.size()) else { return };
        self.animate(dt, aspect(width, height));
        let (changes, edited, jobs, pixels_per_point) = self.run_panel();
        self.draw(&jobs, pixels_per_point);

        if changes.settings {
            self.launch.settings = edited;
            self.changed();
        }
        if changes.hide {
            self.toggle_panel();
        }
        if changes.effect {
            self.switch_effect();
        }
        if changes.display {
            self.place(event_loop);
        }
    }

    /// Listens, drives, and moves every effect on screen by `dt`.
    fn animate(&mut self, dt: f32, aspect: f32) {
        let frame = self.feed.take();
        for index in 0..BAND_COUNT {
            self.levels[index] = frame.level[index].max(self.levels[index] * (-dt / 0.08).exp());
            self.hits[index] = frame.hit[index].max(self.hits[index] * (-dt / 0.12).exp());
        }
        let settings = &self.launch.settings;
        let drives = self.driver.step(&frame, &settings.bands, &settings.feel, dt);
        let fading = self.fading.as_mut().map(|(old, left)| {
            *left -= dt / CROSSFADE_SECS;
            old
        });
        for effect in std::iter::once(&mut self.effect).chain(fading) {
            let info = effect.info();
            let stored = settings.effects.get(info.id).cloned().unwrap_or_default();
            let look = Look::resolve(info.controls, &stored);
            effect.update(&Update {
                drives: &drives,
                feel: &settings.feel,
                look: &look,
                dt,
                aspect,
            });
        }
        if self.fading.as_ref().is_some_and(|(_, left)| *left <= 0.0) {
            self.fading = None;
        }
    }

    /// Lays out the panel. Edits come back as a changed copy of the settings.
    fn run_panel(&mut self) -> (panel::Changes, Settings, Vec<egui::ClippedPrimitive>, f32) {
        let mut changes = panel::Changes::default();
        let mut edited = self.launch.settings.clone();
        let Some(live) = self.live.as_mut() else { return (changes, edited, Vec::new(), 1.0) };
        let status = self.listener.status().describe();
        let effects: Vec<&'static EffectInfo> =
            aether_registry::EFFECTS.iter().map(aether_registry::Entry::info).collect();
        let view = View {
            info: self.effect.info(),
            effects: &effects,
            displays: &self.choices,
            levels: &self.levels,
            hits: &self.hits,
            status: &status,
        };
        let open = edited.panel_open;
        let input = live.egui.take_egui_input(&live.window);
        let output = self.egui_ctx.run_ui(input, |ui| {
            if open {
                changes = panel::show(ui, &mut edited, &view);
            }
        });
        live.egui.handle_platform_output(&live.window, output.platform_output);
        self.textures.append(output.textures_delta);
        let jobs = self.egui_ctx.tessellate(output.shapes, output.pixels_per_point);
        (changes, edited, jobs, output.pixels_per_point)
    }

    /// Draws the effects and the panel, then presents.
    fn draw(&mut self, jobs: &[egui::ClippedPrimitive], pixels_per_point: f32) {
        let Some(live) = self.live.as_mut() else { return };
        live.window.request_redraw();
        let Some(frame) = live.gpu.frame() else {
            std::thread::sleep(Duration::from_millis(16));
            return;
        };
        let size = live.gpu.size();
        let device = &live.gpu.device;
        let queue = &live.gpu.queue;
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        let fading =
            self.fading.as_mut().map(|(old, left)| (old.as_mut() as &mut dyn Effect, *left));
        let layers =
            Layers { effect: self.effect.as_mut(), fading, glow: self.launch.settings.feel.glow };
        live.renderer.render(device, queue, &mut encoder, &frame.view, layers);
        let mut paint = UiPaint { jobs, textures: &mut self.textures, pixels_per_point };
        let mut buffers = live.ui.paint(device, queue, &mut encoder, &frame.view, size, &mut paint);
        buffers.push(encoder.finish());
        queue.submit(buffers);
        if self.screenshot.as_ref().is_some_and(Screenshot::due)
            && let Some(screenshot) = self.screenshot.take()
        {
            screenshot.save(device, queue, frame.texture());
        }
        live.window.pre_present_notify();
        frame.present(queue);
    }

    fn pump_inbox(&mut self, event_loop: &ActiveEventLoop) {
        let Some(inbox) = &self.launch.inbox else { return };
        loop {
            match inbox.try_recv() {
                Ok(HostMessage::Hello { displays }) => {
                    self.launch.displays = displays;
                    self.choices = display_choices(event_loop, &self.launch.displays);
                    self.place(event_loop);
                }
                Ok(HostMessage::Quit) | Err(TryRecvError::Disconnected) => {
                    event_loop.exit();
                    return;
                }
                Err(TryRecvError::Empty) => return,
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.live.is_some() {
            return;
        }
        if let Err(error) = self.open(event_loop) {
            eprintln!("aether: {error}");
            event_loop.exit();
            return;
        }
        if let Some(live) = &self.live {
            live.window.request_redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(live) = self.live.as_mut() else { return };
        if live.window.id() != id {
            return;
        }
        let _ = live.egui.on_window_event(&live.window, &event);
        match &event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                live.gpu.resize(size.width, size.height);
                let [width, height] = live.gpu.size();
                live.renderer.resize(&live.gpu.device, width, height);
            }
            WindowEvent::KeyboardInput { event: key, .. } => {
                if is_escape(key.state, &key.logical_key, key.physical_key) {
                    event_loop.exit();
                } else if is_panel_toggle(key.state, &key.logical_key, key.physical_key, key.repeat)
                {
                    self.toggle_panel();
                }
            }
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.pump_inbox(event_loop);
        if self.dirty_since.is_some_and(|since| since.elapsed() >= SAVE_AFTER) {
            self.save();
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if self.dirty_since.is_some() {
            self.save();
        }
        // The surface must go before the window it draws to.
        self.live = None;
        self.textures.clear();
    }
}

#[allow(clippy::cast_precision_loss)]
fn aspect(width: u32, height: u32) -> f32 {
    width as f32 / height.max(1) as f32
}

fn toolkit_monitor(monitor: &MonitorHandle) -> ToolkitMonitor {
    let position = monitor.position();
    let size = monitor.size();
    ToolkitMonitor {
        name: monitor.name(),
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    }
}

fn displays_from_toolkit(monitors: &[ToolkitMonitor]) -> Vec<DisplayInfo> {
    monitors
        .iter()
        .enumerate()
        .map(|(index, monitor)| DisplayInfo {
            connector: monitor.name.clone().unwrap_or_else(|| format!("Display {}", index + 1)),
            x: monitor.x,
            y: monitor.y,
            width: monitor.width,
            height: monitor.height,
            primary: index == 0,
            scale: 1.0,
        })
        .collect()
}

fn display_choices(event_loop: &ActiveEventLoop, displays: &[DisplayInfo]) -> Vec<DisplayChoice> {
    let displays = if displays.is_empty() {
        let toolkit: Vec<ToolkitMonitor> =
            event_loop.available_monitors().map(|monitor| toolkit_monitor(&monitor)).collect();
        displays_from_toolkit(&toolkit)
    } else {
        displays.to_vec()
    };
    displays
        .iter()
        .map(|display| DisplayChoice {
            connector: display.connector.clone(),
            label: format!("{} · {}×{}", display.connector, display.width, display.height),
        })
        .collect()
}

/// Escape closes the window even if Super or another chord key is still down.
fn is_escape(state: ElementState, logical: &Key, physical: PhysicalKey) -> bool {
    state == ElementState::Pressed
        && (logical == &Key::Named(NamedKey::Escape)
            || physical == PhysicalKey::Code(KeyCode::Escape))
}

/// `S` toggles the panel. Key repeat is ignored so a held key toggles once.
fn is_panel_toggle(
    state: ElementState,
    logical: &Key,
    physical: PhysicalKey,
    repeat: bool,
) -> bool {
    if state != ElementState::Pressed || repeat {
        return false;
    }
    let logical_s = matches!(logical, Key::Character(text) if text.eq_ignore_ascii_case("s"));
    logical_s || physical == PhysicalKey::Code(KeyCode::KeyS)
}

#[cfg(test)]
mod tests {
    use winit::event::ElementState;
    use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

    use super::{is_escape, is_panel_toggle};

    #[test]
    fn escape_closes_with_or_without_a_modifier_chord() {
        let escape = Key::Named(NamedKey::Escape);
        assert!(is_escape(ElementState::Pressed, &escape, PhysicalKey::Code(KeyCode::Escape)));
        assert!(is_escape(
            ElementState::Pressed,
            &Key::Named(NamedKey::Super),
            PhysicalKey::Code(KeyCode::Escape)
        ));
        assert!(!is_escape(ElementState::Released, &escape, PhysicalKey::Code(KeyCode::Escape)));
    }

    #[test]
    fn s_toggles_once_per_press() {
        let s = Key::Character("s".into());
        assert!(is_panel_toggle(
            ElementState::Pressed,
            &s,
            PhysicalKey::Code(KeyCode::KeyS),
            false
        ));
        assert!(!is_panel_toggle(
            ElementState::Pressed,
            &s,
            PhysicalKey::Code(KeyCode::KeyS),
            true
        ));
        assert!(!is_panel_toggle(
            ElementState::Released,
            &s,
            PhysicalKey::Code(KeyCode::KeyS),
            false
        ));
    }
}
