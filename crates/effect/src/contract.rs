// SPDX-License-Identifier: GPL-2.0-or-later

//! Checks every registered effect must pass.
//!
//! [`check`] renders an effect offscreen through a short scripted song and
//! verifies the promises the panel makes:
//!
//! - its shaders build and draw without GPU validation errors,
//! - it draws something rather than a black frame,
//! - loud music moves it more than silence does,
//! - every band slider changes the picture,
//! - a band set to 0% changes nothing, even when only that band is playing.

use std::collections::BTreeMap;
use std::sync::mpsc;

use aether_bands::BandFrame;
use aether_drive::{Driver, Feel, Weights};

use crate::{BAND_COUNT, Effect, EffectFrame, Gpu, HDR_FORMAT, Look, Update};

const WIDTH: u32 = 96;
const HEIGHT: u32 = 54;
const FPS: f32 = 30.0;
const SECONDS: f32 = 3.0;

/// A small offscreen device and target for checking effects.
pub struct Harness {
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
}

impl Harness {
    /// Opens the best available adapter, or `None` when there is no GPU at all.
    #[must_use]
    pub fn new() -> Option<Self> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .ok()?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("contract"),
            ..Default::default()
        }))
        .ok()?;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("contract-target"),
            size: wgpu::Extent3d { width: WIDTH, height: HEIGHT, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("contract-readback"),
            size: u64::from(WIDTH * HEIGHT * 8),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Some(Self { device, queue, target, view, readback })
    }

    /// Prepares `effect`, catching validation errors.
    ///
    /// # Errors
    /// Building the effect's resources raised a GPU validation error.
    pub fn prepare(&self, effect: &mut dyn Effect) -> Result<(), String> {
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        effect.prepare(&Gpu { device: &self.device, queue: &self.queue });
        match pollster::block_on(scope.pop()) {
            Some(error) => Err(format!("prepare: {error}")),
            None => Ok(()),
        }
    }

    /// Renders `effect` and returns linear RGB per pixel, row by row.
    ///
    /// # Errors
    /// Drawing raised a GPU validation error, or the readback failed.
    pub fn render(&self, effect: &mut dyn Effect) -> Result<Vec<[f32; 3]>, String> {
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("contract") });
        {
            let mut frame = EffectFrame {
                device: &self.device,
                queue: &self.queue,
                encoder: &mut encoder,
                target: &self.view,
                width: WIDTH,
                height: HEIGHT,
            };
            effect.render(&mut frame);
        }
        encoder.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(WIDTH * 8),
                    rows_per_image: Some(HEIGHT),
                },
            },
            wgpu::Extent3d { width: WIDTH, height: HEIGHT, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(format!("render: {error}"));
        }
        let slice = self.readback.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
            .map_err(|error| format!("poll: {error}"))?;
        receiver
            .recv()
            .map_err(|error| format!("map: {error}"))?
            .map_err(|error| format!("map: {error}"))?;
        let pixels = {
            let bytes = slice.get_mapped_range().map_err(|error| format!("map: {error}"))?;
            bytes
                .as_chunks::<8>()
                .0
                .iter()
                .map(|texel| {
                    let channel =
                        |at: usize| half_to_f32(u16::from_le_bytes([texel[at], texel[at + 1]]));
                    [channel(0), channel(2), channel(4)]
                })
                .collect()
        };
        self.readback.unmap();
        Ok(pixels)
    }
}

/// A scripted song, as band frames at the analysis rate.
#[derive(Debug, Clone, Copy)]
enum Song {
    Silence,
    Loud,
    Only(usize),
}

impl Song {
    fn frame(self, t: f32) -> BandFrame {
        let beat = (t * 2.0).fract();
        let hit = if beat < 0.08 { 1.0 } else { 0.0 };
        let mut frame = BandFrame::default();
        for band in 0..BAND_COUNT {
            let on = match self {
                Song::Silence => false,
                Song::Loud => true,
                Song::Only(only) => only == band,
            };
            if on {
                let wobble = 0.15 * (t * (1.3 + band_f32(band) * 0.4)).sin();
                frame.level[band] = 0.75 + wobble;
                frame.hit[band] = hit;
            }
        }
        frame
    }
}

struct Run {
    before: Vec<[f32; 3]>,
    after: Vec<[f32; 3]>,
}

fn play(
    harness: &Harness,
    effect: &mut dyn Effect,
    song: Song,
    weights: &Weights,
) -> Result<Run, String> {
    let info = effect.info();
    let look = Look::resolve(info.controls, &BTreeMap::new());
    let feel = Feel::default();
    let mut driver = Driver::new();
    let dt = 1.0 / FPS;
    let steps = frame_count(SECONDS * FPS);
    let mut before = Vec::new();
    for step in 0..steps {
        let t = count_f32(step) * dt;
        let drives = driver.step(&song.frame(t), weights, &feel, dt);
        effect.update(&Update {
            drives: &drives,
            feel: &feel,
            look: &look,
            dt,
            aspect: count_f32(WIDTH) / count_f32(HEIGHT),
        });
        if step + 4 == steps {
            before = harness.render(effect)?;
        }
    }
    Ok(Run { before, after: harness.render(effect)? })
}

fn difference(a: &[[f32; 3]], b: &[[f32; 3]]) -> f32 {
    let total: f32 = a
        .iter()
        .zip(b)
        .map(|(x, y)| (0..3).map(|c| (tone(x[c]) - tone(y[c])).abs()).sum::<f32>())
        .sum();
    total / count_f32(u32::try_from(a.len().max(1)).unwrap_or(1))
}

/// Compresses HDR values the way a display would, so bright pixels do not dominate.
fn tone(value: f32) -> f32 {
    let value = value.max(0.0);
    value / (1.0 + value)
}

fn brightness(pixels: &[[f32; 3]]) -> f32 {
    let total: f32 =
        pixels.iter().map(|p| tone(0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])).sum();
    total / count_f32(u32::try_from(pixels.len().max(1)).unwrap_or(1))
}

/// Runs every check on effects made by `make`.
///
/// # Errors
/// Lists each broken promise, one per line.
pub fn check(harness: &Harness, make: &dyn Fn() -> Box<dyn Effect>) -> Result<(), String> {
    let fresh = || -> Result<Box<dyn Effect>, String> {
        let mut effect = make();
        harness.prepare(effect.as_mut())?;
        Ok(effect)
    };
    let name = make().info().name;
    let mut problems = Vec::new();
    let all = Weights::default();
    let loud = play(harness, fresh()?.as_mut(), Song::Loud, &all)?;
    let silent = play(harness, fresh()?.as_mut(), Song::Silence, &all)?;
    if brightness(&loud.after) < 0.004 {
        problems.push("draws an almost black frame".to_owned());
    }
    let moving = difference(&loud.before, &loud.after);
    let calm = difference(&silent.before, &silent.after);
    if moving <= calm * 1.2 + 1e-4 {
        problems.push(format!(
            "loud music does not move it more than silence ({moving:.5} vs {calm:.5})"
        ));
    }
    for band in 0..BAND_COUNT {
        let mut muted = all;
        muted.0[band] = 0.0;
        let without = play(harness, fresh()?.as_mut(), Song::Loud, &muted)?;
        if difference(&loud.after, &without.after) < 1e-4 {
            problems.push(format!("band {band}'s slider changes nothing"));
        }
        let alone = play(harness, fresh()?.as_mut(), Song::Only(band), &muted)?;
        let quiet = play(harness, fresh()?.as_mut(), Song::Silence, &muted)?;
        let leak = difference(&alone.after, &quiet.after);
        if leak > 1e-6 {
            problems.push(format!("band {band} at 0% still moves it ({leak:.6})"));
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(format!("{name}:\n  {}", problems.join("\n  "))) }
}

/// IEEE half precision to single precision.
fn half_to_f32(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let mantissa = f32::from(bits & 0x3ff);
    match exponent {
        0 => sign * mantissa * 2.0_f32.powi(-24),
        31 => {
            if mantissa == 0.0 {
                sign * f32::INFINITY
            } else {
                f32::NAN
            }
        }
        _ => sign * (1.0 + mantissa / 1024.0) * 2.0_f32.powi(exponent - 15),
    }
}

/// Frame counts and sizes here are small.
#[allow(clippy::cast_precision_loss)]
const fn count_f32(count: u32) -> f32 {
    count as f32
}

#[allow(clippy::cast_precision_loss)]
const fn band_f32(band: usize) -> f32 {
    band as f32
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn frame_count(frames: f32) -> u32 {
    frames.round().max(1.0) as u32
}

#[cfg(test)]
mod tests {
    use super::{Harness, check, half_to_f32};
    use crate::TestPattern;

    #[test]
    fn halves_decode() {
        assert!((half_to_f32(0x3c00) - 1.0).abs() < f32::EPSILON);
        assert!((half_to_f32(0xc000) + 2.0).abs() < f32::EPSILON);
        assert!((half_to_f32(0x3555) - 0.333_25).abs() < 1e-4);
    }

    #[test]
    fn the_test_pattern_keeps_the_contract() {
        let Some(harness) = Harness::new() else {
            eprintln!("no GPU adapter; skipping the effect contract");
            return;
        };
        if let Err(problems) = check(&harness, &|| Box::new(TestPattern::new())) {
            panic!("{problems}");
        }
    }
}
