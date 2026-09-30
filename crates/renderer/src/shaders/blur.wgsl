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

struct Blur {
    direction: vec2<f32>,
    texel: vec2<f32>,
}

@group(0) @binding(0)
var src: texture_2d<f32>;

@group(0) @binding(1)
var src_sampler: sampler;

@group(0) @binding(2)
var<uniform> blur: Blur;

@fragment
fn fs(input: FullscreenOut) -> @location(0) vec4<f32> {
    let step = blur.direction * blur.texel;
    let color = textureSample(src, src_sampler, input.uv + step * -2.0).rgb * 0.06136
        + textureSample(src, src_sampler, input.uv + step * -1.0).rgb * 0.24477
        + textureSample(src, src_sampler, input.uv).rgb * 0.38774
        + textureSample(src, src_sampler, input.uv + step * 1.0).rgb * 0.24477
        + textureSample(src, src_sampler, input.uv + step * 2.0).rgb * 0.06136;
    return vec4<f32>(color, 1.0);
}
