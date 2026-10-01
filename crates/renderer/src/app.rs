// SPDX-License-Identifier: GPL-2.0-or-later

//! The winit window: fullscreen field, live analysis, and the panel.

use std::io::{self, Write};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use aether_accrete::{AccreteSim, Look as AccreteLook};
use aether_analysis::{AnalysisParams, Analyzer, Emphasis as PictureEmphasis, FeatureFrame};
use aether_ferro::{FerroSim, Look as FerroLook};
use aether_nebula::{Look as NebulaLook, NebulaSim};
use aether_protocol::{
    DisplayInfo, EffectId, HostMessage, RendererMessage, Settings, ToolkitMonitor,
    decode_host_line, encode_renderer_line, select_monitor,
};
use aether_string::{Look as StringLook, StringSim};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::accrete_pass;
use crate::ferro_mesh;
use crate::ferro_pass;
use crate::gpu::{Gpu, Picture};
use crate::mesh::{self, Scene};
use crate::nebula_mesh;
use crate::nebula_pass;
use crate::panel::{self, Paint, Panel};

/// Runs the window until Escape, a quit line, or a closed stdin.
pub(crate) fn run(
    settings: Settings,
    displays: Vec<DisplayInfo>,
    inbox: Receiver<String>,
    samples: Receiver<Vec<f32>>,
) -> Result<(), winit::error::EventLoopError> {
    let event_loop = match EventLoop::new() {
        Ok(loop_) => loop_,
        Err(error) => {
            eprintln!("aether: event loop: {error}");
            return Err(error);
        }
    };
    let mut app = App::new(settings, displays, inbox, samples);
    event_loop.run_app(&mut app)
}

struct App {
    settings: Settings,
    displays: Vec<DisplayInfo>,
    inbox: Receiver<String>,
    samples: Receiver<Vec<f32>>,
    analyzer: Analyzer,
    latest: FeatureFrame,
    string: StringSim,
    nebula: NebulaSim,
    ferro: FerroSim,
    accrete: AccreteSim,
    aspect: f32,
    shown: EffectId,
    stepped: Instant,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    panel: Option<Panel>,
    quit: bool,
    display_dirty: bool,
}

impl App {
    fn new(
        settings: Settings,
        displays: Vec<DisplayInfo>,
        inbox: Receiver<String>,
        samples: Receiver<Vec<f32>>,
    ) -> Self {
        let settings = settings.sanitized();
        let shown = settings.effect;
        let analyzer = Analyzer::new(48_000, analysis_params(&settings));
        Self {
            settings,
            displays,
            inbox,
            samples,
            analyzer,
            latest: FeatureFrame::default(),
            string: StringSim::new(),
            nebula: NebulaSim::new(),
            ferro: FerroSim::new(),
            accrete: AccreteSim::new(),
            aspect: 16.0 / 9.0,
            shown,
            stepped: Instant::now(),
            window: None,
            gpu: None,
            panel: None,
            quit: false,
            display_dirty: false,
        }
    }

    fn pump(&mut self) {
        loop {
            match self.inbox.try_recv() {
                Ok(line) => self.on_line(&line),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.quit = true;
                    break;
                }
            }
        }
        while let Ok(chunk) = self.samples.try_recv() {
            if let Some(frame) = self.analyzer.push(&chunk).into_iter().next_back() {
                self.latest = frame;
            }
        }
    }

    fn on_line(&mut self, line: &str) {
        match decode_host_line(line.trim()) {
            Ok(HostMessage::Quit) => self.quit = true,
            Ok(HostMessage::Hello { settings, displays }) => {
                self.displays = displays;
                self.adopt_settings(settings);
            }
            Ok(HostMessage::Settings { settings }) => self.adopt_settings(settings),
            Err(error) => eprintln!("aether: stdin: {error}"),
        }
    }

    fn adopt_settings(&mut self, next: Settings) {
        self.store_settings(next, false);
    }

    fn commit_settings(&mut self, next: Settings) {
        self.store_settings(next, true);
    }

    fn store_settings(&mut self, next: Settings, publish: bool) {
        let next = next.sanitized();
        if next == self.settings {
            return;
        }
        if next.target_display != self.settings.target_display {
            self.display_dirty = true;
        }
        self.settings = next;
        self.analyzer.set_params(analysis_params(&self.settings));
        if publish {
            publish_settings(&self.settings);
        }
    }

    fn toggle_panel(&mut self) {
        let mut next = self.settings.clone();
        next.panel_open = !next.panel_open;
        self.commit_settings(next);
    }

    fn settle_display(&mut self, event_loop: &ActiveEventLoop, window: &Window) {
        if !self.display_dirty {
            return;
        }
        place_window(event_loop, window, &self.settings, &self.displays);
        self.display_dirty = false;
    }

    fn paint(&mut self, window: &Window) -> Paint {
        let pixels = panel::scale_factor(window);
        if !self.settings.panel_open {
            return Paint::empty(pixels);
        }
        let mut edited = self.settings.clone();
        let bands = picture_emphasis(edited.emphasis).apply(self.latest).bands;
        let paint = {
            let Some(panel) = self.panel.as_mut() else {
                return Paint::empty(pixels);
            };
            panel.show(window, &mut edited, &self.displays, bands)
        };
        self.commit_settings(edited);
        paint
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop, window: &Window) {
        self.pump();
        if self.quit {
            event_loop.exit();
            return;
        }
        self.settle_display(event_loop, window);
        self.note_frame(window);
        self.step_sims();
        let paint = self.paint(window);
        self.present(&paint);
        window.request_redraw();
    }

    fn note_frame(&mut self, window: &Window) {
        let size = window.inner_size();
        if size.height == 0 {
            return;
        }
        self.aspect = frame_aspect(size.width, size.height);
    }

    fn step_sims(&mut self) {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.stepped).as_secs_f32().min(0.05);
        self.stepped = now;
        let frame = picture_emphasis(self.settings.emphasis).apply(self.latest);
        let (string_look, nebula_look, ferro_look, accrete_look) = picture_look(&self.settings);
        if self.settings.effect == EffectId::Ferro && self.shown != EffectId::Ferro {
            self.ferro.restart(self.aspect);
        }
        self.shown = self.settings.effect;
        self.string.step(&frame, string_look, dt);
        self.nebula.step(&frame, nebula_look, dt);
        self.ferro.step(&frame, ferro_look, dt, self.aspect);
        self.accrete.step(&frame, accrete_look, dt);
    }

    fn present(&mut self, paint: &Paint) {
        let Some(device) = self.gpu.as_mut() else {
            return;
        };
        match self.settings.effect {
            EffectId::String => {
                let snapshot = self.string.snapshot();
                let mesh = mesh::build(&snapshot);
                let scene = Scene { mesh: &mesh, eye: snapshot.eye, glow: self.settings.glow };
                let picture = Picture::String(&scene);
                device.draw(&picture, &paint.jobs, &paint.textures, paint.pixels_per_point);
            }
            EffectId::Nebula => {
                let snapshot = self.nebula.snapshot();
                let mesh = nebula_mesh::build(&snapshot);
                let draw = nebula_pass::Draw {
                    shape: &snapshot.shape,
                    mesh: &mesh,
                    eye: snapshot.eye,
                    glow: self.settings.glow,
                };
                let picture = Picture::Nebula(&draw);
                device.draw(&picture, &paint.jobs, &paint.textures, paint.pixels_per_point);
            }
            EffectId::Ferro => {
                let snapshot = self.ferro.snapshot();
                let mesh = ferro_mesh::build(&snapshot);
                let draw = ferro_pass::Draw { mesh: &mesh, glow: self.settings.glow };
                let picture = Picture::Ferro(&draw);
                device.draw(&picture, &paint.jobs, &paint.textures, paint.pixels_per_point);
            }
            EffectId::Accrete => {
                let snapshot = self.accrete.snapshot();
                let draw = accrete_pass::Draw { snapshot: &snapshot, glow: self.settings.glow };
                let picture = Picture::Accrete(&draw);
                device.draw(&picture, &paint.jobs, &paint.textures, paint.pixels_per_point);
            }
        }
    }
}

fn picture_look(settings: &Settings) -> (StringLook, NebulaLook, FerroLook, AccreteLook) {
    let string = StringLook {
        particles: settings.particles,
        color: settings.color,
        motion: settings.motion,
    };
    let nebula = NebulaLook {
        particles: settings.particles,
        color: settings.color,
        motion: settings.motion,
        symmetry: settings.symmetry,
        seed: nebula_seed(settings.nebula_seed),
    };
    let ferro =
        FerroLook { particles: settings.particles, color: settings.color, motion: settings.motion };
    let accrete = AccreteLook {
        particles: settings.particles,
        color: settings.color,
        motion: settings.motion,
        symmetry: settings.symmetry,
        seed: nebula_seed(settings.nebula_seed),
        size: settings.size,
    };
    (string, nebula, ferro, accrete)
}

/// Width over height for the ferrofluid's screen rectangle.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
const fn frame_aspect(width: u32, height: u32) -> f32 {
    let tall = height as f32;
    if tall < 1.0 {
        return 16.0 / 9.0;
    }
    ((width as f32) / tall).clamp(0.25, 8.0)
}

fn nebula_seed(seed: i32) -> u32 {
    u32::try_from(seed.clamp(0, 9_999)).unwrap_or(1)
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes().with_title("Aether");
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                eprintln!("aether: create window: {error}");
                event_loop.exit();
                return;
            }
        };
        match pollster::block_on(Gpu::new(window.clone())) {
            Ok(device) => self.gpu = Some(device),
            Err(error) => {
                eprintln!("aether: gpu: {error}");
                event_loop.exit();
                return;
            }
        }
        self.panel = Some(Panel::new(window.as_ref()));
        place_window(event_loop, &window, &self.settings, &self.displays);
        self.display_dirty = false;
        window.request_redraw();
        self.window = Some(window);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.clone() else {
            return;
        };
        if window.id() != id {
            return;
        }
        if self.settings.panel_open
            && let Some(panel) = self.panel.as_mut()
        {
            let _ = panel.on_event(&window, &event);
        }
        if is_close(&event) || is_escape_event(&event) {
            event_loop.exit();
            return;
        }
        if is_panel_event(&event) {
            self.toggle_panel();
        }
        if let WindowEvent::Resized(size) = &event
            && let Some(device) = self.gpu.as_mut()
        {
            device.resize(size.width, size.height);
        }
        if matches!(event, WindowEvent::RedrawRequested) {
            self.redraw(event_loop, &window);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.pump();
        if self.quit {
            event_loop.exit();
            return;
        }
        if self.display_dirty
            && let Some(window) = self.window.clone()
        {
            self.settle_display(event_loop, &window);
        }
    }
}

fn analysis_params(settings: &Settings) -> AnalysisParams {
    AnalysisParams {
        gamma: settings.dynamics,
        sensitivity: settings.sensitivity,
        release_secs: settings.release,
        rider_secs: AnalysisParams::default().rider_secs,
    }
}

fn picture_emphasis(emphasis: aether_protocol::Emphasis) -> PictureEmphasis {
    PictureEmphasis { low: emphasis.low, high: emphasis.high }
}

fn publish_settings(settings: &Settings) {
    let message = RendererMessage::Settings { settings: settings.clone() };
    let line = match encode_renderer_line(&message) {
        Ok(line) => line,
        Err(error) => {
            eprintln!("aether: settings: {error}");
            return;
        }
    };
    let mut stdout = io::stdout().lock();
    if stdout.write_all(line.as_bytes()).is_ok() {
        let _ = stdout.flush();
    }
}

fn place_window(
    event_loop: &ActiveEventLoop,
    window: &Window,
    settings: &Settings,
    displays: &[DisplayInfo],
) {
    let handles: Vec<_> = event_loop.available_monitors().collect();
    let toolkit: Vec<ToolkitMonitor> = handles.iter().map(toolkit_monitor).collect();
    let chosen = select_monitor(displays, &settings.target_display, &toolkit)
        .and_then(|index| handles.get(index).cloned())
        .or_else(|| event_loop.primary_monitor());
    if let Some(monitor) = chosen {
        let name = monitor.name().unwrap_or_else(|| "primary".to_owned());
        let size = monitor.size();
        eprintln!("aether: fullscreen on {name} ({}x{})", size.width, size.height);
        window.set_fullscreen(Some(Fullscreen::Borderless(Some(monitor))));
    }
}

fn toolkit_monitor(monitor: &winit::monitor::MonitorHandle) -> ToolkitMonitor {
    let position = monitor.position();
    let PhysicalSize { width, height } = monitor.size();
    ToolkitMonitor { name: monitor.name(), x: position.x, y: position.y, width, height }
}

fn is_close(event: &WindowEvent) -> bool {
    matches!(event, WindowEvent::CloseRequested)
}

fn is_escape_event(event: &WindowEvent) -> bool {
    let WindowEvent::KeyboardInput { event: key, .. } = event else {
        return false;
    };
    is_escape(key.state, &key.logical_key, key.physical_key)
}

fn is_panel_event(event: &WindowEvent) -> bool {
    let WindowEvent::KeyboardInput { event: key, .. } = event else {
        return false;
    };
    is_panel_toggle(key.state, &key.logical_key, key.physical_key, key.repeat)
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
    let logical_s = match logical {
        Key::Character(text) => text.eq_ignore_ascii_case("s"),
        _ => false,
    };
    logical_s || physical == PhysicalKey::Code(KeyCode::KeyS)
}

#[cfg(test)]
mod tests {
    use super::{is_escape, is_panel_toggle};
    use winit::event::ElementState;
    use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

    #[test]
    fn escape_closes_with_or_without_a_modifier_chord() {
        let escape = Key::Named(NamedKey::Escape);
        let other = Key::Named(NamedKey::Super);
        assert!(is_escape(ElementState::Pressed, &escape, PhysicalKey::Code(KeyCode::KeyA)));
        assert!(is_escape(ElementState::Pressed, &other, PhysicalKey::Code(KeyCode::Escape)));
        assert!(!is_escape(ElementState::Released, &escape, PhysicalKey::Code(KeyCode::Escape)));
        assert!(!is_escape(ElementState::Pressed, &other, PhysicalKey::Code(KeyCode::KeyA)));
    }

    #[test]
    fn s_toggles_the_panel_once_per_press() {
        let lower = Key::Character("s".into());
        let upper = Key::Character("S".into());
        let other = Key::Character("a".into());
        assert!(is_panel_toggle(
            ElementState::Pressed,
            &lower,
            PhysicalKey::Code(KeyCode::KeyS),
            false
        ));
        assert!(is_panel_toggle(
            ElementState::Pressed,
            &upper,
            PhysicalKey::Code(KeyCode::KeyA),
            false
        ));
        assert!(is_panel_toggle(
            ElementState::Pressed,
            &other,
            PhysicalKey::Code(KeyCode::KeyS),
            false
        ));
        assert!(!is_panel_toggle(
            ElementState::Pressed,
            &lower,
            PhysicalKey::Code(KeyCode::KeyS),
            true
        ));
        assert!(!is_panel_toggle(
            ElementState::Released,
            &lower,
            PhysicalKey::Code(KeyCode::KeyS),
            false
        ));
        assert!(!is_panel_toggle(
            ElementState::Pressed,
            &other,
            PhysicalKey::Code(KeyCode::KeyA),
            false
        ));
    }
}
