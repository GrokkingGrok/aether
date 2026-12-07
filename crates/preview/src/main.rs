// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Renders an effect offline, through the real GPU path, to PNG files.
//!
//! ```text
//! aether-preview [--wav song.wav] [--effect kaleido] [--seconds 30] [--start 0]
//!                [--fps 30] [--size 960x540] [--sheet out.png] [--count 12]
//!                [--frames dir] [--look mirrors=8] [--feel speed=1.5]
//!                [--weights 1,1,1,1,1,1,1,1,1,1]
//! ```
//!
//! Without `--wav` it plays a built-in song that works every band.

mod song;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use aether_bands::{Analyzer, BAND_COUNT, BandFrame};
use aether_drive::{Driver, Feel, Weights};
use aether_effect::{Gpu, Look, Update};
use aether_render::{Layers, Renderer};

const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

struct Options {
    wav: Option<PathBuf>,
    effect: String,
    seconds: f32,
    start: f32,
    fps: u32,
    width: u32,
    height: u32,
    sheet: Option<PathBuf>,
    count: usize,
    frames: Option<PathBuf>,
    look: BTreeMap<String, f32>,
    feel: Feel,
    weights: Weights,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("aether-preview: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let options = parse(std::env::args().skip(1))?;
    let (rate, samples) = match &options.wav {
        Some(path) => read_wav(path)?,
        None => (song::RATE, song::render(options.start + options.seconds + 0.1)),
    };
    let entry = aether_registry::find(&options.effect)
        .ok_or_else(|| format!("no effect called {}", options.effect))?;

    let (device, queue) = open_gpu()?;

    let mut effect = (entry.make)();
    effect.prepare(&Gpu { device: &device, queue: &queue });
    let look = Look::resolve(effect.info().controls, &options.look);
    let mut renderer = Renderer::new(&device, OUTPUT_FORMAT, options.width, options.height);
    let output = output_texture(&device, options.width, options.height);
    let output_view = output.create_view(&wgpu::TextureViewDescriptor::default());
    let readback = Readback::new(&device, options.width, options.height);

    let fps = frames_f32_u32(options.fps);
    let total = to_usize((options.seconds * fps).round()).max(1);
    let skipped = to_usize((options.start * fps).round());
    let wanted: Vec<usize> = if options.sheet.is_some() {
        (0..options.count)
            .map(|i| skipped + (i * total + total / 2) / options.count.max(1))
            .collect()
    } else {
        Vec::new()
    };
    if let Some(dir) = &options.frames {
        std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    }

    let mut listening = Listening::new(rate, options.fps);
    let mut driver = Driver::new();
    let dt = 1.0 / fps;
    let mut sheet = Vec::new();
    let mut gpu_time = 0.0_f64;
    for frame_index in 0..skipped + total {
        let frame = listening.advance(&samples, frame_index);
        let drives = driver.step(&frame, &options.weights, &options.feel, dt);
        effect.update(&Update {
            drives: &drives,
            feel: &options.feel,
            look: &look,
            dt,
            aspect: frames_f32_u32(options.width) / frames_f32_u32(options.height),
        });

        if frame_index < skipped {
            continue;
        }
        let began = Instant::now();
        let mut encoder = device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("preview") });
        renderer.render(
            &device,
            &queue,
            &mut encoder,
            &output_view,
            Layers { effect: effect.as_mut(), fading: None, glow: options.feel.glow },
        );
        let keep = options.frames.is_some() || wanted.contains(&frame_index);
        if keep {
            readback.copy(&mut encoder, &output);
        }
        queue.submit([encoder.finish()]);
        if keep {
            let pixels = readback.read(&device)?;
            gpu_time += began.elapsed().as_secs_f64();
            if let Some(dir) = &options.frames {
                write_png(
                    &dir.join(format!("frame{frame_index:05}.png")),
                    options.width,
                    options.height,
                    &pixels,
                )?;
            }
            if wanted.contains(&frame_index) {
                sheet.push(pixels);
            }
        } else {
            device.poll(wgpu::PollType::wait_indefinitely()).map_err(|error| error.to_string())?;
            gpu_time += began.elapsed().as_secs_f64();
        }
    }
    eprintln!(
        "{total} frames at {}x{}, {:.2} ms each on average",
        options.width,
        options.height,
        gpu_time * 1000.0 / f64::from(u32::try_from(total).unwrap_or(u32::MAX))
    );

    if let Some(path) = &options.sheet {
        write_sheet(path, options.width, options.height, &sheet)?;
        eprintln!("wrote {}", path.display());
    }
    Ok(())
}

fn open_gpu() -> Result<(wgpu::Device, wgpu::Queue), String> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|error| format!("no GPU: {error}"))?;
    eprintln!("rendering on {}", adapter.get_info().name);
    let required_features = adapter.features() & wgpu::Features::RG11B10UFLOAT_RENDERABLE;
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("preview"),
        required_features,
        ..Default::default()
    }))
    .map_err(|error| format!("no GPU device: {error}"))
}

fn output_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("preview-output"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OUTPUT_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// The analyzer, fed one video frame of audio at a time.
struct Listening {
    analyzer: Analyzer,
    samples_per_frame: f64,
    cursor: usize,
    latest: BandFrame,
}

impl Listening {
    fn new(rate: u32, fps: u32) -> Self {
        Self {
            analyzer: Analyzer::new(rate),
            samples_per_frame: f64::from(rate) / f64::from(fps),
            cursor: 0,
            latest: BandFrame::default(),
        }
    }

    /// Bands at the end of video frame `index`, with every hit since the last.
    fn advance(&mut self, samples: &[f32], index: usize) -> BandFrame {
        let frames = f64::from(u32::try_from(index + 1).unwrap_or(u32::MAX));
        let end = to_usize_f64(self.samples_per_frame * frames).min(samples.len() / 2);
        let mut hits = [0.0_f32; BAND_COUNT];
        if self.cursor < end {
            let latest = &mut self.latest;
            self.analyzer.push_stereo(&samples[self.cursor * 2..end * 2], |frame| {
                for (held, hit) in hits.iter_mut().zip(frame.hit) {
                    *held = held.max(hit);
                }
                *latest = frame;
            });
            self.cursor = end;
        }
        BandFrame { level: self.latest.level, hit: hits }
    }
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        wav: None,
        effect: aether_registry::EFFECTS[0].info().id.to_owned(),
        seconds: 32.0,
        start: 0.0,
        fps: 30,
        width: 960,
        height: 540,
        sheet: None,
        count: 12,
        frames: None,
        look: BTreeMap::new(),
        feel: Feel::default(),
        weights: Weights::default(),
    };
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--wav" => options.wav = Some(PathBuf::from(value()?)),
            "--effect" => options.effect = value()?,
            "--seconds" => options.seconds = number(&value()?)?,
            "--start" => options.start = number(&value()?)?,
            "--fps" => options.fps = value()?.parse().map_err(|_| "--fps needs a whole number")?,
            "--size" => {
                let size = value()?;
                let (w, h) = size.split_once('x').ok_or("--size looks like 960x540")?;
                options.width = w.parse().map_err(|_| "bad width")?;
                options.height = h.parse().map_err(|_| "bad height")?;
            }
            "--sheet" => options.sheet = Some(PathBuf::from(value()?)),
            "--count" => {
                options.count = value()?.parse().map_err(|_| "--count needs a whole number")?;
            }
            "--frames" => options.frames = Some(PathBuf::from(value()?)),
            "--look" => {
                let pair = value()?;
                let (key, amount) = pair.split_once('=').ok_or("--look looks like mirrors=8")?;
                options.look.insert(key.to_owned(), number(amount)?);
            }
            "--feel" => {
                let pair = value()?;
                let (key, amount) = pair.split_once('=').ok_or("--feel looks like speed=1.5")?;
                let amount = number(amount)?;
                match key {
                    "punch" => options.feel.punch = amount,
                    "smoothness" => options.feel.smoothness = amount,
                    "speed" => options.feel.speed = amount,
                    "glow" => options.feel.glow = amount,
                    _ => return Err(format!("no feel called {key}")),
                }
            }
            "--weights" => {
                let list = value()?;
                let parsed: Result<Vec<f32>, String> = list.split(',').map(number).collect();
                let parsed = parsed?;
                if parsed.len() != BAND_COUNT {
                    return Err(format!("--weights needs {BAND_COUNT} numbers"));
                }
                options.weights.0.copy_from_slice(&parsed);
            }
            "--help" | "-h" => {
                println!(
                    "{}",
                    include_str!("main.rs")
                        .lines()
                        .skip(6)
                        .take(6)
                        .map(|l| l.trim_start_matches("//! "))
                        .collect::<Vec<_>>()
                        .join("\n")
                );
                std::process::exit(0);
            }
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    if options.sheet.is_none() && options.frames.is_none() {
        options.sheet = Some(PathBuf::from("preview.png"));
    }
    if options.width == 0 || options.height == 0 || options.fps == 0 {
        return Err("size and fps must be above zero".to_owned());
    }
    options.feel = options.feel.clamped();
    options.weights = options.weights.clamped();
    Ok(options)
}

fn number(text: &str) -> Result<f32, String> {
    text.trim().parse().map_err(|_| format!("{text} is not a number"))
}

fn read_wav(path: &Path) -> Result<(u32, Vec<f32>), String> {
    let mut reader =
        hound::WavReader::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let spec = reader.spec();
    let channels = usize::from(spec.channels.max(1));
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>(),
        hound::SampleFormat::Int => {
            let full = 2_f32.powi(i32::from(spec.bits_per_sample) - 1);
            reader
                .samples::<i32>()
                .map(|s| s.map(|s| int_to_f32(s) / full))
                .collect::<Result<_, _>>()
        }
    }
    .map_err(|error| format!("{}: {error}", path.display()))?;
    let mut stereo = Vec::with_capacity(raw.len() / channels * 2);
    for frame in raw.chunks_exact(channels) {
        let left = frame[0];
        let right = if channels > 1 { frame[1] } else { left };
        stereo.push(left);
        stereo.push(right);
    }
    Ok((spec.sample_rate, stereo))
}

struct Readback {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    row: u32,
}

impl Readback {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("preview-readback"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self { buffer, width, height, row }
    }

    fn copy(&self, encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture) {
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
        );
    }

    fn read(&self, device: &wgpu::Device) -> Result<Vec<u8>, String> {
        let slice = self.buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).map_err(|error| error.to_string())?;
        let mut pixels = Vec::with_capacity((self.width * self.height * 4) as usize);
        {
            let mapped = slice.get_mapped_range().map_err(|error| error.to_string())?;
            for row in mapped.chunks(self.row as usize).take(self.height as usize) {
                pixels.extend_from_slice(&row[..(self.width * 4) as usize]);
            }
        }
        self.buffer.unmap();
        Ok(pixels)
    }
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let file =
        std::fs::File::create(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer.write_image_data(rgba).map_err(|error| error.to_string())
}

/// Frames in a grid three wide, each at half size.
fn write_sheet(path: &Path, width: u32, height: u32, frames: &[Vec<u8>]) -> Result<(), String> {
    let columns = 3_u32.min(u32::try_from(frames.len()).unwrap_or(3)).max(1);
    let rows = u32::try_from(frames.len()).unwrap_or(1).div_ceil(columns).max(1);
    let (tw, th) = (width / 2, height / 2);
    let gap = 4;
    let sheet_w = columns * tw + (columns + 1) * gap;
    let sheet_h = rows * th + (rows + 1) * gap;
    let mut sheet = vec![0_u8; (sheet_w * sheet_h * 4) as usize];
    for (index, frame) in frames.iter().enumerate() {
        let index = u32::try_from(index).unwrap_or(0);
        let (cx, cy) = (gap + (index % columns) * (tw + gap), gap + (index / columns) * (th + gap));
        for y in 0..th {
            for x in 0..tw {
                let mut sum = [0_u32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let at = (((y * 2 + dy) * width + x * 2 + dx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += u32::from(frame[at + c]);
                    }
                }
                let at = (((cy + y) * sheet_w + cx + x) * 4) as usize;
                for c in 0..4 {
                    sheet[at + c] = u8::try_from(sum[c] / 4).unwrap_or(255);
                }
            }
        }
    }
    for pixel in sheet.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    write_png(path, sheet_w, sheet_h, &sheet)
}

#[allow(clippy::cast_precision_loss)]
fn frames_f32_u32(value: u32) -> f32 {
    value as f32
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_usize(value: f32) -> usize {
    value.max(0.0) as usize
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_usize_f64(value: f64) -> usize {
    value.max(0.0) as usize
}

#[allow(clippy::cast_precision_loss)]
fn int_to_f32(value: i32) -> f32 {
    value as f32
}
