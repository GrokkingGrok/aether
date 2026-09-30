// SPDX-License-Identifier: GPL-2.0-or-later

// One droplet of the ferrofluid. Overlapping droplets add color and weight.
// The shade pass divides color by weight, so a join takes the mixed color.

struct VertexIn {
    @location(0) clip: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec3<f32>,
}

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
}

@vertex
fn vs(input: VertexIn) -> VertexOut {
    var output: VertexOut;
    output.clip = vec4<f32>(input.clip, 0.0, 1.0);
    output.uv = input.uv;
    output.color = input.color;
    return output;
}

@fragment
fn fs(input: VertexOut) -> @location(0) vec4<f32> {
    let point = input.uv * 2.0 - vec2<f32>(1.0);
    let falloff = max(1.0 - dot(point, point), 0.0);
    let mask = falloff * falloff;
    return vec4<f32>(input.color * mask, mask);
}
