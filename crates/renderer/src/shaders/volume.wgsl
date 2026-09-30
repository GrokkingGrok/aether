// SPDX-License-Identifier: GPL-2.0-or-later

// Half-resolution march of smoke. Density is warped sheets gathered into a few
// masses that drift apart with the low end. A miss returns the idle field
// (0.015, 0.016, 0.02).

struct Uniforms {
    inv_view_proj: mat4x4<f32>,
    view_proj: mat4x4<f32>,
    eye_time: vec4<f32>,
    color_scale: vec4<f32>,
    shape: vec4<f32>,
    extra: vec4<f32>,
    // pour distance, phase, mirror (1 folds x), hue spread in turns
    arms: vec4<f32>,
    // drift direction xyz, warp frequency in w
    axis_a: vec4<f32>,
    axis_b: vec4<f32>,
    axis_c: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> u: Uniforms;

struct VertOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vertex_index: u32) -> VertOut {
    let id = i32(vertex_index);
    let x = f32(id & 1) * 4.0 - 1.0;
    let y = f32((id & 2) >> 1) * 4.0 - 1.0;
    var output: VertOut;
    output.clip = vec4<f32>(x, y, 0.0, 1.0);
    output.uv = vec2<f32>(x * 0.5 + 0.5, 1.0 - (y * 0.5 + 0.5));
    return output;
}

fn unproject(ndc: vec3<f32>) -> vec3<f32> {
    let world = u.inv_view_proj * vec4<f32>(ndc, 1.0);
    return world.xyz / max(world.w, 1e-6);
}

fn gyroid(p: vec3<f32>) -> f32 {
    return dot(sin(p), cos(p.zxy));
}

fn warp(q: vec3<f32>, freq: f32, phase: f32, amount: f32) -> vec3<f32> {
    return vec3<f32>(
        sin(q.y * freq + phase),
        sin(q.z * freq * 1.17 - phase * 0.7),
        sin(q.x * freq * 0.86 + phase * 0.4),
    ) * amount;
}

fn wisp(p: vec3<f32>, center: vec3<f32>, radius: f32, freq: f32, phase: f32) -> f32 {
    var q = p - center;
    let amount = radius * 0.62;
    q = q + warp(q, freq, phase, amount);
    q = q + warp(q.yzx, freq * 2.05, phase + 1.7, amount * 0.45);
    let sheet = max(0.48 - abs(gyroid(q * (2.2 + freq * 0.35) + vec3<f32>(phase, 0.4, -phase))), 0.0);
    let thread = max(0.26 - abs(gyroid(q.zxy * (3.8 + freq * 0.2) - vec3<f32>(0.2, phase, 1.1))), 0.0);
    let fade = 1.0 - smoothstep(radius * 0.28, radius, length(q));
    return (sheet * 1.25 + thread * 0.75) * fade;
}

fn cover(p: vec3<f32>, center: vec3<f32>, radius: f32) -> f32 {
    return 1.0 - smoothstep(radius * 0.15, radius * 2.4, length(p - center));
}

fn density(p_in: vec3<f32>) -> f32 {
    var p = p_in;
    if (u.arms.z > 0.5) {
        p.x = abs(p.x);
    }
    let scale = max(u.color_scale.w, 0.05);
    let pour = clamp(max(u.arms.x, 0.0) * 0.55, 0.12, 2.05);
    let phase = u.arms.y;
    let warp_time = u.eye_time.w * max(u.extra.z, 0.0);
    let folds = max(u.shape.y, 0.2);
    let evaporation = u.shape.x;
    let flatness = clamp(u.shape.z, 0.0, 1.0);
    let width = u.extra.y;
    let f0 = max(u.axis_a.w, 0.2);
    let f1 = max(u.axis_b.w, 0.2);
    let f2 = max(u.axis_c.w, 0.2);
    // Off the origin, so folding x has a seam to show.
    let origin = u.axis_a.xyz * 0.36 + u.axis_c.xyz * 0.18;
    let radius = clamp(0.88 + scale * 0.08 - pour * 0.18, 0.55, 1.05);
    let c0 = origin + u.axis_a.xyz * pour;
    let c1 = origin * 0.25 + u.axis_b.xyz * pour * 0.8;
    let c2 = u.axis_c.xyz * pour * 0.66 - origin * 0.4;
    let drift = phase + warp_time * 0.35 + width;
    var smoke = wisp(p, c0, radius * 1.05, f0 * (1.15 + folds * 0.08), drift);
    smoke = smoke + wisp(p, c1, radius * 0.78, f1 * (1.4 + folds * 0.05), drift + 2.1);
    smoke = smoke + wisp(p, c2, radius * 0.62, f2 * (0.95 + folds * 0.12), drift + 4.3);
    let mask = max(cover(p, c0, radius), max(cover(p, c1, radius), cover(p, c2, radius)));
    let ribbons = max(
        0.16 - abs(gyroid(p * (1.55 + folds * 0.12) + vec3<f32>(phase, warp_time * 0.18, width))),
        0.0,
    );
    smoke = smoke + ribbons * mask * 2.4;
    smoke = smoke - evaporation * 0.5;
    return max(smoke, 0.0) * (1.0 - flatness * 0.45);
}

fn tint_at(p: vec3<f32>, base: vec3<f32>) -> vec3<f32> {
    let spread = u.arms.w;
    let ang = sin(dot(p, vec3<f32>(1.7, 0.91, 1.27)) + u.arms.y) * spread * 6.2831853;
    let axis = vec3<f32>(0.57735027, 0.57735027, 0.57735027);
    let tilted = base * cos(ang) + cross(axis, base) * sin(ang);
    return tilted + axis * dot(axis, base) * (1.0 - cos(ang));
}

fn ray_sphere(origin: vec3<f32>, dir: vec3<f32>, radius: f32) -> vec2<f32> {
    let b = dot(origin, dir);
    let c = dot(origin, origin) - radius * radius;
    let h = b * b - c;
    if (h < 0.0) {
        return vec2<f32>(-1.0, -1.0);
    }
    let s = sqrt(h);
    return vec2<f32>(-b - s, -b + s);
}

fn march_radius() -> f32 {
    let scale = max(u.color_scale.w, 0.05);
    let pour = clamp(max(u.arms.x, 0.0) * 0.55, 0.12, 2.05);
    return min(pour + scale + 1.7, 4.4);
}

@fragment
fn fs(input: VertOut) -> @location(0) vec4<f32> {
    let field = vec3<f32>(0.015, 0.016, 0.02);
    let ndc_xy = vec2<f32>(input.uv.x * 2.0 - 1.0, 1.0 - input.uv.y * 2.0);
    let near = unproject(vec3<f32>(ndc_xy, 0.0));
    let far = unproject(vec3<f32>(ndc_xy, 1.0));
    let dir = normalize(far - near);
    let radius = march_radius();
    let span = ray_sphere(near, dir, radius);
    if (span.y < 0.0) {
        return vec4<f32>(field, 1.0);
    }
    let t0 = max(span.x, 0.0);
    let step = max((span.y - t0) / 48.0, 1e-4);
    var transmittance = 1.0;
    var radiance = vec3<f32>(0.0);
    let base = max(u.color_scale.rgb, vec3<f32>(0.0));
    let core = max(u.shape.w, 0.0);
    let burst = max(u.extra.x, 0.0);
    let flatness = clamp(u.shape.z, 0.0, 1.0);
    let luminous = 1.2 - flatness * 0.55;
    for (var i = 0; i < 48; i = i + 1) {
        if (transmittance < 0.03) {
            break;
        }
        let t = t0 + (f32(i) + 0.5) * step;
        let p = near + dir * t;
        let d = density(p);
        let tint = tint_at(p, base);
        let absorb = d * step * (1.15 + u.shape.x * 0.3);
        let glow = d * (0.9 + core * 1.7 + burst * 1.45);
        radiance = radiance + tint * glow * luminous * transmittance * step * 3.4;
        transmittance = transmittance * exp(-absorb);
    }
    if (u.extra.w > 0.5) {
        let lit = radiance / (vec3<f32>(1.0) + radiance);
        return vec4<f32>(field * transmittance + lit, 1.0);
    }
    return vec4<f32>(field * transmittance + radiance, 1.0);
}
