// SPDX-License-Identifier: GPL-2.0-or-later

struct Uniforms {
    inv_view_proj: mat4x4<f32>,
    view_proj: mat4x4<f32>,
    eye_time: vec4<f32>,
    color_scale: vec4<f32>,
    shape: vec4<f32>,
    extra: vec4<f32>,
    arms: vec4<f32>,
    axis_a: vec4<f32>,
    axis_b: vec4<f32>,
    axis_c: vec4<f32>,
    drift: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> u: Uniforms;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) uv: vec2<f32>,
}

@vertex
fn vs(input: VertexIn) -> VertexOut {
    var output: VertexOut;
    output.clip = u.view_proj * vec4<f32>(input.position, 1.0);
    // Keep the tail of the uniform live so it matches the volume shader.
    let tail = dot(u.arms, u.axis_c) + dot(u.axis_a, u.axis_b) + dot(u.drift, vec4<f32>(1.0));
    output.clip.x = output.clip.x + tail * 0.0;
    output.color = input.color;
    output.uv = input.uv;
    return output;
}

@fragment
fn fs(input: VertexOut) -> @location(0) vec4<f32> {
    let falloff = clamp(1.0 - length(input.uv), 0.0, 1.0);
    let alpha = falloff * falloff;
    return vec4<f32>(input.color * alpha, alpha);
}
