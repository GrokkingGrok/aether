// SPDX-License-Identifier: GPL-2.0-or-later

//! The window's GPU: adapter, device, and swapchain.

use std::sync::Arc;

use winit::window::Window;

/// The device and the window's surface.
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    adapter_name: String,
    reconfigure: bool,
}

/// A frame to draw into, shown by [`Frame::present`].
pub struct Frame {
    texture: wgpu::SurfaceTexture,
    pub view: wgpu::TextureView,
}

impl Frame {
    /// The swapchain texture, for copying out.
    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture.texture
    }

    /// Shows the frame.
    pub fn present(self, queue: &wgpu::Queue) {
        queue.present(self.texture);
    }
}

impl Gpu {
    /// Opens the GPU for `window`.
    ///
    /// # Errors
    /// No adapter can draw to the window, or the device would not open.
    pub fn new(window: Arc<Window>) -> Result<Self, String> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
                Box::new(Arc::clone(&window)),
            ));
        let size = window.inner_size();
        let surface =
            instance.create_surface(window).map_err(|error| format!("window surface: {error}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|error| format!("no GPU can draw to the window: {error}"))?;
        let required_features = adapter.features() & wgpu::Features::RG11B10UFLOAT_RENDERABLE;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("aether"),
            required_features,
            ..Default::default()
        }))
        .map_err(|error| format!("GPU device: {error}"))?;
        device.on_uncaptured_error(Arc::new(|error| eprintln!("aether: GPU error: {error}")));

        let caps = surface.get_capabilities(&adapter);
        // The frame shader encodes sRGB itself and dithers in that space.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|format| {
                matches!(format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm)
            })
            .or_else(|| caps.formats.first().copied())
            .ok_or("the window surface offers no formats")?;
        let alpha_mode = if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto)
        };
        // Copies out of the swapchain let AETHER_SCREENSHOT save a frame.
        let usage =
            wgpu::TextureUsages::RENDER_ATTACHMENT | (caps.usages & wgpu::TextureUsages::COPY_SRC);
        let config = wgpu::SurfaceConfiguration {
            usage,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: Vec::new(),
            color_space: wgpu::SurfaceColorSpace::default(),
        };
        surface.configure(&device, &config);
        let adapter_name = adapter.get_info().name;
        Ok(Self { device, queue, surface, config, adapter_name, reconfigure: false })
    }

    /// The swapchain format.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// The swapchain size in pixels.
    pub fn size(&self) -> [u32; 2] {
        [self.config.width, self.config.height]
    }

    /// The adapter's name, for the log.
    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    /// Follows a window resize. Zero sizes are ignored.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || (width == self.config.width && height == self.config.height)
        {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// The next swapchain image, or `None` to skip this frame.
    pub fn frame(&mut self) -> Option<Frame> {
        if std::mem::take(&mut self.reconfigure) {
            self.surface.configure(&self.device, &self.config);
        }
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => texture,
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => {
                // Reconfiguring has to wait until this frame is presented.
                self.reconfigure = true;
                texture
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return None;
            }
            _ => return None,
        };
        let view = texture.texture.create_view(&wgpu::TextureViewDescriptor::default());
        Some(Frame { texture, view })
    }
}
