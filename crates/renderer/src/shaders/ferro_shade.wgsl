// SPDX-License-Identifier: GPL-2.0-or-later

// Thresholds the droplet mask into a wet surface. Color is the weighted mix of
// the droplets under the pixel, so joined globs take on the blended hue. A miss
// of the fluid returns the idle field (0.015, 0.016, 0.02).

struct Uniforms {
    // x is 1 when this pass must tonemap
    flags: vec4<f32>,
}

@group(0) @binding(0)
var mask_tex: texture_2d<f32>;

@group(0) @binding(1)
var mask_sampler: sampler;

@group(0) @binding(2)
var<uniform> u: Uniforms;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vertex_index: u32) -> VertexOut {
    let id = i32(vertex_index);
    let x = f32(id & 1) * 4.0 - 1.0;
    let y = f32((id & 2) >> 1) * 4.0 - 1.0;
    var output: VertexOut;
    output.clip = vec4<f32>(x, y, 0.0, 1.0);
    output.uv = vec2<f32>(x * 0.5 + 0.5, 1.0 - (y * 0.5 + 0.5));
    return output;
}

@fragment
fn fs(input: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(mask_tex, mask_sampler, input.uv);
    let weight = texel.a;
    let dx = dpdx(weight);
    let dy = dpdy(weight);
    let tone = texel.rgb / max(weight, 1e-3);
    let normal = normalize(vec3<f32>(-dx * 8.0, -dy * 8.0, 0.12));
    let light = normalize(vec3<f32>(-0.32, 0.62, 0.72));
    let half_vector = normalize(light + vec3<f32>(0.0, 0.0, 1.0));
    let spec = pow(max(dot(normal, half_vector), 0.0), 28.0);
    let rim = pow(1.0 - max(normal.z, 0.0), 2.0);
    let cover = smoothstep(0.12, 0.36, weight);
    let body = vec3<f32>(0.018, 0.02, 0.024) + tone * 0.72;
    let shine = vec3<f32>(spec * 0.12) + tone * spec * 0.35;
    var color = body + shine + tone * rim * 0.2;
    color = mix(vec3<f32>(0.015, 0.016, 0.02), color, cover);
    if (u.flags.x > 0.5) {
        color = color / (vec3<f32>(1.0) + color);
    }
    return vec4<f32>(color, 1.0);
}
