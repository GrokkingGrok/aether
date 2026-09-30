// SPDX-License-Identifier: GPL-2.0-or-later

struct FullscreenOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vertex_index: u32) -> FullscreenOut {
    let id = i32(vertex_index);
    let x = f32(id & 1) * 4.0 - 1.0;
    let y = f32((id & 2) >> 1) * 4.0 - 1.0;
    var output: FullscreenOut;
    output.clip = vec4<f32>(x, y, 0.0, 1.0);
    output.uv = vec2<f32>(x * 0.5 + 0.5, 1.0 - (y * 0.5 + 0.5));
    return output;
}

struct Tone {
    glow: vec4<f32>,
}

@group(0) @binding(0)
var hdr_tex: texture_2d<f32>;

@group(0) @binding(1)
var hdr_sampler: sampler;

@group(0) @binding(2)
var bloom_tex: texture_2d<f32>;

@group(0) @binding(3)
var bloom_sampler: sampler;

@group(0) @binding(4)
var<uniform> tone: Tone;

@fragment
fn fs(input: FullscreenOut) -> @location(0) vec4<f32> {
    let hdr = textureSample(hdr_tex, hdr_sampler, input.uv).rgb;
    let bloom = textureSample(bloom_tex, bloom_sampler, input.uv).rgb;
    let color = hdr + bloom * tone.glow.x;
    let mapped = color / (vec3<f32>(1.0) + color);
    return vec4<f32>(mapped, 1.0);
}
