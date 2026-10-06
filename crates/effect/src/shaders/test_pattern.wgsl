#include <fullscreen>

struct Uniform {
    glow: array<vec4<f32>, 3>,
    phase: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniform;
@group(0) @binding(1) var palette_tex: texture_2d<f32>;
@group(0) @binding(2) var palette_sampler: sampler;

fn band_glow(index: i32) -> f32 {
    return u.glow[index / 4][index % 4];
}

@fragment
fn fs_main(input: FullscreenOut) -> @location(0) vec4<f32> {
    let index = min(i32(input.uv.x * 10.0), 9);
    let row = (u.phase.y + 0.5) / f32(textureDimensions(palette_tex).y);
    let along = f32(index) * 0.1 + u.phase.x + u.glow[2].z * 0.1;
    let color = textureSampleLevel(palette_tex, palette_sampler, vec2<f32>(along, row), 0.0).rgb;
    let lift = 0.15 + band_glow(index) * (1.0 - input.uv.y) * 1.5;
    return vec4<f32>(color * lift, 1.0);
}
