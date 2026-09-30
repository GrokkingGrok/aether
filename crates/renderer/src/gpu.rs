// SPDX-License-Identifier: GPL-2.0-or-later

//! A Vulkan surface that draws the string, the nebula, the ferrofluid, or accrete, then the egui panel.

use std::sync::Arc;

use winit::window::Window;

use crate::accrete_pass::{AccretePass, Draw as AccreteDraw};
use crate::ferro_pass::{Draw as FerroDraw, FerroPass};
use crate::mesh::Scene;
use crate::nebula_pass::{Draw, NebulaPass};
use crate::string_pass::StringPass;

/// The picture under the panel for one frame.
pub(crate) enum Picture<'a> {
    /// The quantum string.
    String(&'a Scene<'a>),
    /// The nebulous fractal.
    Nebula(&'a Draw<'a>),
    /// Ferrofluid on the screen edges and a hidden center magnet.
    Ferro(&'a FerroDraw<'a>),
    /// A body that grows limbs and resorbs them.
    Accrete(&'a AccreteDraw<'a>),
}

/// A failed device or surface step.
#[derive(Debug)]
pub(crate) enum GpuError {
    /// No Vulkan adapter can drive the window.
    Adapter,
    /// Device creation failed.
    Device(String),
    /// The surface could not be created or configured.
    Surface(String),
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Adapter => write!(formatter, "no Vulkan adapter for the window"),
            Self::Device(detail) | Self::Surface(detail) => write!(formatter, "{detail}"),
        }
    }
}

impl std::error::Error for GpuError {}

/// GPU state for one window.
pub(crate) struct Gpu {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    egui: egui_wgpu::Renderer,
    string: StringPass,
    nebula: NebulaPass,
    ferro: FerroPass,
    accrete: AccretePass,
}

impl Gpu {
    /// Creates a device and a swapchain for `window`.
    ///
    /// # Errors
    /// Vulkan could not present to the window.
    pub(crate) async fn new(window: Arc<Window>) -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|error| GpuError::Surface(error.to_string()))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or(GpuError::Adapter)?;
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("aether"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await
            .map_err(|error| GpuError::Device(error.to_string()))?;
        let size = window.inner_size();
        let config = surface_config(&surface, &adapter, size.width, size.height)?;
        surface.configure(&device, &config);
        let egui = egui_wgpu::Renderer::new(&device, config.format, None, 1, false);
        let string = StringPass::new(&device, &adapter, config.width, config.height, config.format);
        let nebula = NebulaPass::new(
            &device,
            config.width,
            config.height,
            config.format,
            string.has_bloom(),
        );
        let ferro =
            FerroPass::new(&device, config.width, config.height, config.format, string.has_bloom());
        let accrete = AccretePass::new(
            &device,
            config.width,
            config.height,
            config.format,
            string.has_bloom(),
        );
        Ok(Self { surface, device, queue, config, egui, string, nebula, ferro, accrete })
    }

    /// Updates the swapchain after a resize. Zero-sized frames are ignored.
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.string.resize(&self.device, width, height);
        self.nebula.resize(&self.device, width, height);
        self.ferro.resize(&self.device, width, height);
        self.accrete.resize(&self.device, width, height);
    }

    /// Draws `picture`, then paints `jobs` on top.
    pub(crate) fn draw(
        &mut self,
        picture: &Picture<'_>,
        jobs: &[egui::ClippedPrimitive],
        textures: &egui::TexturesDelta,
        pixels_per_point: f32,
    ) {
        for (id, image) in &textures.set {
            self.egui.update_texture(&self.device, &self.queue, *id, image);
        }
        self.paint(picture, jobs, pixels_per_point);
        for id in &textures.free {
            self.egui.free_texture(id);
        }
    }

    fn paint(
        &mut self,
        picture: &Picture<'_>,
        jobs: &[egui::ClippedPrimitive],
        pixels_per_point: f32,
    ) {
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            Err(_) => return,
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point,
        };
        self.encode_picture(&mut encoder, &view, picture);
        let extra =
            self.egui.update_buffers(&self.device, &self.queue, &mut encoder, jobs, &screen);
        let load = wgpu::LoadOp::Load;
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("field"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    occlusion_query_set: None,
                    timestamp_writes: None,
                })
                .forget_lifetime();
            self.egui.render(&mut pass, jobs, &screen);
        }
        self.queue.submit(extra.into_iter().chain(std::iter::once(encoder.finish())));
        frame.present();
    }

    fn encode_picture(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        picture: &Picture<'_>,
    ) {
        match picture {
            Picture::String(scene) => self.string.encode(encoder, &self.queue, view, scene),
            Picture::Nebula(draw) => {
                let hdr = self.string.hdr_view();
                self.nebula.encode(encoder, &self.queue, view, hdr.as_ref(), draw);
                if hdr.is_some() {
                    self.string.encode_bloom(encoder, &self.queue, view, draw.glow);
                }
            }
            Picture::Ferro(draw) => {
                let hdr = self.string.hdr_view();
                self.ferro.encode(encoder, &self.queue, view, hdr.as_ref(), draw);
                if hdr.is_some() {
                    self.string.encode_bloom(encoder, &self.queue, view, draw.glow);
                }
            }
            Picture::Accrete(draw) => {
                let hdr = self.string.hdr_view();
                self.accrete.encode(encoder, &self.queue, view, hdr.as_ref(), draw);
                if hdr.is_some() {
                    self.string.encode_bloom(encoder, &self.queue, view, draw.glow);
                }
            }
        }
    }
}

fn surface_config(
    surface: &wgpu::Surface<'_>,
    adapter: &wgpu::Adapter,
    width: u32,
    height: u32,
) -> Result<wgpu::SurfaceConfiguration, GpuError> {
    let caps = surface.get_capabilities(adapter);
    let format = caps
        .formats
        .iter()
        .copied()
        .find(wgpu::TextureFormat::is_srgb)
        .or_else(|| caps.formats.first().copied())
        .ok_or_else(|| GpuError::Surface("surface has no texture formats".to_owned()))?;
    let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
        wgpu::PresentMode::Fifo
    } else {
        caps.present_modes
            .first()
            .copied()
            .ok_or_else(|| GpuError::Surface("surface has no present mode".to_owned()))?
    };
    let alpha_mode = caps
        .alpha_modes
        .first()
        .copied()
        .ok_or_else(|| GpuError::Surface("surface has no alpha mode".to_owned()))?;
    Ok(wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: width.max(1),
        height: height.max(1),
        present_mode,
        alpha_mode,
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
    })
}
