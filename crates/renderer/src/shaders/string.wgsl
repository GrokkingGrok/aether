// SPDX-License-Identifier: GPL-2.0-or-later

struct Camera {
    view_proj: mat4x4<f32>,
}

@group(0) @binding(0)
var<uniform> camera: Camera;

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
    output.clip = camera.view_proj * vec4<f32>(input.position, 1.0);
    output.color = input.color;
    output.uv = input.uv;
    return output;
}

@fragment
fn fs_ribbon(input: VertexOut) -> @location(0) vec4<f32> {
    let across = abs(input.uv.x * 2.0 - 1.0);
    let core = pow(1.0 - across, 1.6);
    let rgb = input.color * (0.22 + core * 3.2);
    return vec4<f32>(rgb, 1.0);
}

@fragment
fn fs_add(input: VertexOut) -> @location(0) vec4<f32> {
    let across = 1.0 - abs(input.uv.x * 2.0 - 1.0);
    let alpha = clamp(input.uv.y, 0.0, 1.0) * across;
    return vec4<f32>(input.color * alpha, alpha);
}
