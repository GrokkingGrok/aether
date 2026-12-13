// SPDX-License-Identifier: GPL-2.0-or-later
#include <fullscreen>

struct Resolve {
    screen: vec4<f32>, // center in pixels, chart units/pixel, unused
    axes: mat3x3<f32>,
}

@group(0) @binding(0) var<uniform> u: Resolve;
@group(0) @binding(1) var field: texture_2d<f32>;
@group(0) @binding(2) var linear: sampler;

// Choose the closest of the 12 vertices (0, ±a, ±b) and cyclic
// permutations. The third sign keeps the determinant positive.
fn sector(h: vec3<f32>) -> vec2<f32> {
    let a = 0.5257311121;
    let b = 0.8506508084;
    let score = a * abs(h.yzx) + b * abs(h.zxy);
    var p = select(h, h.yzx, score.y > score.x);
    p = select(p, h.zxy, score.z > max(score.x, score.y));
    let s = select(vec2<f32>(1.0), vec2<f32>(-1.0), p.yz < vec2<f32>(0.0));
    p *= vec3<f32>(s.x * s.y, s);

    // Stereographic coordinate about that vertex. Of its five rotations
    // take the one with largest real part (argument between ±π/5).
    let z = vec2<f32>(a * p.z - b * p.y, p.x) / (1.0 + a * p.y + b * p.z);
    let side = select(1.0, -1.0, z.y < 0.0);
    let r1 = vec2<f32>(0.3090169944, side * 0.9510565163);
    let r2 = vec2<f32>(-0.8090169944, side * 0.5877852523);
    let r = select(r1, r2, dot(z, r2) > dot(z, r1));
    return select(z, vec2<f32>(dot(z, r), dot(z, vec2<f32>(-r.y, r.x))), dot(z, r) > z.x);
}

@fragment
fn fs_main(input: FullscreenOut) -> @location(0) vec4<f32> {
    let p = (input.position.xy - u.screen.xy) * vec2<f32>(u.screen.z, -u.screen.z);
    let r2 = dot(p, p);
    if (r2 > 6.25) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    // Orthographic front hemisphere, with the back continuing outside
    // the limb by circle inversion. Round the grazing singularity.
    let inside = 1.0 - r2;
    let depth = inside * inverseSqrt(abs(inside) * max(1.0, r2) + 0.015);
    let z = p * select(1.0 - depth, 1.0 / (1.0 + depth), inside > 0.0);
    // λ ∝ (1,z); the common phase and √(2E) cancel in λ†σλ / (2E).
    let norm = dot(z, z);
    let h = u.axes * (vec3<f32>(2.0 * z, 1.0 - norm) / (1.0 + norm));
    let uv = (sector(h) + vec2<f32>(0.01, 0.21)) / vec2<f32>(0.30, 0.42);
    let color = textureSampleLevel(field, linear, uv, 0.0).rgb;
    let falloff = 1.0 - smoothstep(1.05, 6.25, r2);
    let front = smoothstep(0.0, 0.65, depth);
    let back = 0.12 * smoothstep(0.01, 0.55, -depth) * falloff * falloff;
    let rim = vec3<f32>(0.06, 0.31, 0.8) * (exp2(-abs(inside)*280.0)
        + 0.055 * exp2(-abs(inside)*24.0));
    return vec4<f32>(color * (front + back) + rim, 1.0);
}
