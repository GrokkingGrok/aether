// SPDX-License-Identifier: GPL-2.0-or-later

//! `AETHER_SCREENSHOT=/path/to.png` saves one finished frame, panel included,
//! two seconds after the window opens. It is for reviewing the look.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const AFTER: Duration = Duration::from_secs(2);

/// A pending screenshot.
pub struct Screenshot {
    path: PathBuf,
    due: Instant,
}

impl Screenshot {
    /// The screenshot asked for in the environment, if any.
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("AETHER_SCREENSHOT")?;
        Some(Self { path: PathBuf::from(path), due: Instant::now() + AFTER })
    }

    /// Whether this frame should be saved.
    pub fn due(&self) -> bool {
        Instant::now() >= self.due
    }

    /// Copies `texture` out and writes it as a PNG.
    pub fn save(&self, device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) {
        if !texture.usage().contains(wgpu::TextureUsages::COPY_SRC) {
            eprintln!("aether: this display cannot copy frames out");
            return;
        }
        match capture(device, queue, texture)
            .and_then(|pixels| write(&self.path, texture.width(), texture.height(), &pixels))
        {
            Ok(()) => eprintln!("aether: saved {}", self.path.display()),
            Err(error) => eprintln!("aether: screenshot: {error}"),
        }
    }
}

fn capture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
) -> Result<Vec<u8>, String> {
    let (width, height) = (texture.width(), texture.height());
    let row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("screenshot"),
        size: u64::from(row) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("screenshot") });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely()).map_err(|error| error.to_string())?;
    let bgra = matches!(
        texture.format(),
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    );
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    {
        let mapped = slice.get_mapped_range().map_err(|error| error.to_string())?;
        for line in mapped.chunks(row as usize).take(height as usize) {
            for pixel in line[..(width * 4) as usize].as_chunks::<4>().0 {
                if bgra {
                    pixels.extend([pixel[2], pixel[1], pixel[0], 255]);
                } else {
                    pixels.extend([pixel[0], pixel[1], pixel[2], 255]);
                }
            }
        }
    }
    buffer.unmap();
    Ok(pixels)
}

fn write(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let file =
        std::fs::File::create(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer.write_image_data(rgba).map_err(|error| error.to_string())
}
