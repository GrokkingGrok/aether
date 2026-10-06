// SPDX-License-Identifier: GPL-2.0-or-later

//! `OKLab` color and the shared palettes.
//!
//! Palettes are loops of `OKLCh` stops, so a palette can flow forever without a
//! seam. [`PaletteTexture`] bakes all of them into one lookup texture: one row
//! per palette, linear light, sampled with `x` as the position around the loop.

/// One palette: a name for the panel and a loop of `OKLCh` stops.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Name shown when hovering the swatch.
    pub name: &'static str,
    /// Stops as `[lightness 0..1, chroma, hue in degrees]`, evenly spaced and looping.
    pub stops: &'static [[f32; 3]],
}

/// The palettes every effect can offer, in swatch order.
pub const PALETTES: &[Palette] = &[
    Palette {
        name: "Aurora",
        stops: &[
            [0.32, 0.09, 230.0],
            [0.62, 0.15, 200.0],
            [0.86, 0.19, 140.0],
            [0.66, 0.24, 345.0],
            [0.45, 0.2, 300.0],
        ],
    },
    Palette {
        name: "Ember",
        stops: &[
            [0.22, 0.09, 25.0],
            [0.5, 0.2, 28.0],
            [0.7, 0.19, 50.0],
            [0.88, 0.16, 85.0],
            [0.96, 0.05, 90.0],
            [0.6, 0.2, 35.0],
        ],
    },
    Palette {
        name: "Opal",
        stops: &[
            [0.82, 0.08, 300.0],
            [0.84, 0.1, 350.0],
            [0.88, 0.09, 60.0],
            [0.9, 0.1, 160.0],
            [0.84, 0.09, 230.0],
        ],
    },
    Palette {
        name: "Abyss",
        stops: &[
            [0.18, 0.08, 265.0],
            [0.4, 0.2, 268.0],
            [0.62, 0.2, 250.0],
            [0.85, 0.13, 210.0],
            [0.98, 0.02, 220.0],
            [0.5, 0.2, 260.0],
        ],
    },
    Palette {
        name: "Jewel",
        stops: &[
            [0.6, 0.17, 160.0],
            [0.5, 0.19, 260.0],
            [0.52, 0.22, 310.0],
            [0.55, 0.22, 15.0],
            [0.8, 0.16, 75.0],
        ],
    },
    Palette {
        name: "Solar",
        stops: &[
            [0.3, 0.16, 285.0],
            [0.58, 0.26, 345.0],
            [0.72, 0.2, 40.0],
            [0.9, 0.18, 95.0],
            [0.98, 0.03, 100.0],
            [0.55, 0.24, 320.0],
        ],
    },
];

/// Converts `OKLCh` (lightness, chroma, hue in degrees) to `OKLab`.
#[must_use]
pub fn oklch_to_oklab(lch: [f32; 3]) -> [f32; 3] {
    let angle = lch[2].to_radians();
    [lch[0], lch[1] * angle.cos(), lch[1] * angle.sin()]
}

/// Converts `OKLab` to linear sRGB. Out-of-gamut values are clamped to `0..`.
#[must_use]
pub fn oklab_to_linear(lab: [f32; 3]) -> [f32; 3] {
    let l = lab[0] + 0.396_337_78 * lab[1] + 0.215_803_76 * lab[2];
    let m = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
    let s = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        (4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s).max(0.0),
        (-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s).max(0.0),
        (-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s).max(0.0),
    ]
}

/// Color at `position` around the loop of `palette`, in linear sRGB.
///
/// Neighboring stops are mixed in `OKLab`, so the blend between two hues stays
/// as bright and as saturated as its ends.
#[must_use]
pub fn sample(palette: &Palette, position: f32) -> [f32; 3] {
    let count = palette.stops.len().max(1);
    let scaled = position.rem_euclid(1.0) * len_f32(count);
    let index = floor_index(scaled) % count;
    let next = (index + 1) % count;
    let t = scaled.fract();
    let t = t * t * (3.0 - 2.0 * t);
    let a = oklch_to_oklab(palette.stops[index]);
    let b = oklch_to_oklab(palette.stops[next]);
    oklab_to_linear([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t])
}

/// Width of each palette row in the lookup texture.
pub const PALETTE_WIDTH: u32 = 256;

/// All palettes baked into one lookup texture.
#[derive(Debug)]
pub struct PaletteTexture {
    /// View for sampling. Row `i` is palette `i`; sample at row centers.
    /// Samples come back in linear light.
    pub view: wgpu::TextureView,
    /// A linear, repeating sampler that suits it.
    pub sampler: wgpu::Sampler,
}

impl PaletteTexture {
    /// Uploads every palette in [`PALETTES`].
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let rows = u32::try_from(PALETTES.len()).unwrap_or(1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("palettes"),
            size: wgpu::Extent3d { width: PALETTE_WIDTH, height: rows, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut texels: Vec<u8> = Vec::new();
        for palette in PALETTES {
            for x in 0..PALETTE_WIDTH {
                let rgb =
                    sample(palette, (len_f32(x as usize) + 0.5) / len_f32(PALETTE_WIDTH as usize));
                texels.extend_from_slice(&[
                    srgb_byte(rgb[0]),
                    srgb_byte(rgb[1]),
                    srgb_byte(rgb[2]),
                    255,
                ]);
            }
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &texels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(PALETTE_WIDTH * 4),
                rows_per_image: Some(rows),
            },
            wgpu::Extent3d { width: PALETTE_WIDTH, height: rows, depth_or_array_layers: 1 },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("palettes"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { view, sampler }
    }
}

/// Encodes linear light as an sRGB byte.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn srgb_byte(linear: f32) -> u8 {
    let linear = linear.clamp(0.0, 1.0);
    let encoded =
        if linear <= 0.003_130_8 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 };
    (encoded * 255.0).round() as u8
}

/// Counts here are small.
#[allow(clippy::cast_precision_loss)]
const fn len_f32(count: usize) -> f32 {
    count as f32
}

/// `value` is non-negative and small.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn floor_index(value: f32) -> usize {
    value.floor().max(0.0) as usize
}

#[cfg(test)]
mod tests {
    use super::{PALETTES, oklab_to_linear, oklch_to_oklab, sample};

    #[test]
    fn white_is_white() {
        let rgb = oklab_to_linear([1.0, 0.0, 0.0]);
        assert!(rgb.iter().all(|channel| (channel - 1.0).abs() < 1e-3), "{rgb:?}");
    }

    #[test]
    fn palettes_loop_without_a_seam() {
        for palette in PALETTES {
            let start = sample(palette, 0.0);
            let end = sample(palette, 0.999_9);
            let gap: f32 = start.iter().zip(end).map(|(a, b)| (a - b).abs()).sum();
            assert!(gap < 0.01, "{} seam {gap}", palette.name);
        }
    }

    #[test]
    fn hue_turns_chroma() {
        let lab = oklch_to_oklab([0.7, 0.1, 90.0]);
        assert!(lab[1].abs() < 1e-6 && (lab[2] - 0.1).abs() < 1e-6);
    }
}
