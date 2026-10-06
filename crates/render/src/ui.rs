// SPDX-License-Identifier: GPL-2.0-or-later

//! Paints egui output over the finished frame.

/// egui's triangles for one frame, ready to paint.
pub struct UiPaint<'a> {
    /// Tessellated meshes.
    pub jobs: &'a [egui::ClippedPrimitive],
    /// Font and image atlas changes not yet applied. Painting drains them.
    pub textures: &'a mut egui::TexturesDelta,
    /// Physical pixels per egui point.
    pub pixels_per_point: f32,
}

/// The panel layer.
pub struct UiLayer {
    renderer: egui_wgpu::Renderer,
}

impl UiLayer {
    /// A layer that paints into `format`.
    #[must_use]
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        Self {
            renderer: egui_wgpu::Renderer::new(
                device,
                format,
                egui_wgpu::RendererOptions::default(),
            ),
        }
    }

    /// Paints `paint` over `output`, which is `size` pixels.
    pub fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        size: [u32; 2],
        paint: &mut UiPaint<'_>,
    ) -> Vec<wgpu::CommandBuffer> {
        for (id, images) in paint.textures.set.drain() {
            for image in &images {
                self.renderer.update_texture(device, queue, id, image);
            }
        }
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: paint.pixels_per_point,
        };
        let extra = self.renderer.update_buffers(device, queue, encoder, paint.jobs, &screen);
        if !paint.jobs.is_empty() {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("panel"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: output,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            self.renderer.render(&mut pass, paint.jobs, &screen);
        }
        for id in paint.textures.free.drain() {
            self.renderer.free_texture(&id);
        }
        extra
    }
}
