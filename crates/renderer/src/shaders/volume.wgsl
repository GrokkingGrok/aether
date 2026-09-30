// SPDX-License-Identifier: GPL-2.0-or-later

// Half-resolution march of smoke plumes. Each plume is a tapered ribbon bent
// by curl noise, and the whole figure drifts away from the origin. A miss
// returns the idle field (0.015, 0.016, 0.02).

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
    // smoke center xyz, sway in w
    drift: vec4<f32>,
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

// Curl of a trigonometric vector potential. Bridson's curl noise is built the
// same way: the flow circulates, so a plume bends instead of inflating.
fn curl_flow(p: vec3<f32>, t: f32, freq: f32) -> vec3<f32> {
    let a = p * freq;
    return vec3<f32>(
        -cos(a.z - t * 0.7),
        -cos(a.x + t * 0.4),
        -cos(a.y + t),
    ) * freq;
}

fn plume_length() -> f32 {
    return clamp(max(u.arms.x, 0.0) * 0.38 + 0.22, 0.4, 1.55);
}

fn ribbon(p: vec3<f32>, axis_in: vec3<f32>, span: f32, thick: f32, phase: f32, freq: f32, sway: f32) -> f32 {
    let dir = axis_in / max(length(axis_in), 1e-4);
    let along = dot(p, dir);
    let u_along = along / max(span, 0.25);
    let fade = smoothstep(-0.08, 0.3, u_along) * (1.0 - smoothstep(0.62, 1.02, u_along));
    let spine = dir * along;
    let bow = span * (0.16 + sway * 0.1);
    let bend = curl_flow(spine, phase, freq) * bow
        + curl_flow(spine, phase * 0.37 + 1.7, freq * 1.85) * bow * 0.4;
    let lateral = bend - dir * dot(bend, dir);
    let radial = length(p - spine - lateral);
    let core = exp(-radial * radial / max(thick * thick, 1e-4));
    let grain = 0.72 + 0.28 * sin(along * (2.2 + freq) + phase);
    let haze = exp(-radial * radial / max(thick * thick * 5.0, 1e-4)) * 0.18;
    return (core * grain + haze) * fade;
}

fn density(p_in: vec3<f32>) -> f32 {
    var p = p_in - u.drift.xyz;
    if (u.arms.z > 0.5) {
        p.x = abs(p.x);
    }
    let span = plume_length();
    let scale = max(u.color_scale.w, 0.05);
    let thick = clamp(0.3 + scale * 0.045, 0.3, 0.42);
    let phase = u.arms.y + u.extra.y * 0.35;
    let sway = clamp(u.drift.w, 0.0, 1.2);
    let folds = max(u.shape.y, 0.2);
    let spread = 0.55 + folds * 0.08;
    var smoke = ribbon(p, u.axis_a.xyz, span, thick, phase, max(u.axis_a.w, 0.2) * spread, sway);
    smoke = smoke + ribbon(
        p,
        u.axis_b.xyz,
        span * 0.74,
        thick * 0.85,
        phase + 2.1,
        max(u.axis_b.w, 0.2) * spread,
        sway,
    );
    smoke = smoke + ribbon(
        p,
        u.axis_c.xyz,
        span * 0.55,
        thick * 0.72,
        phase + 4.3,
        max(u.axis_c.w, 0.2) * spread,
        sway,
    );
    let evaporation = clamp(u.shape.x, 0.0, 1.6);
    let flatness = clamp(u.shape.z, 0.0, 1.0);
    smoke = smoke * (1.0 - evaporation * 0.42) * (1.0 - flatness * 0.4);
    return max(smoke, 0.0);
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
    let reach = length(u.drift.xyz) + plume_length() + 1.05;
    return min(max(reach, 1.4), 4.35);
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
