// SPDX-License-Identifier: GPL-2.0-or-later

// Half-resolution nebula wormhole. Each view ray samples a handful of shells.
// On a shell the gas is a web of broken filaments around a dark bore, plus a
// softer haze. The bore flares toward the camera, the web runs off the frame,
// and the pattern scrolls with time. The idle field is (0.015, 0.016, 0.02).

struct Uniforms {
    inv_view_proj: mat4x4<f32>,
    view_proj: mat4x4<f32>,
    eye_time: vec4<f32>,
    color_scale: vec4<f32>,
    shape: vec4<f32>,
    extra: vec4<f32>,
    // pour distance, phase, mirror (1 folds x), hue spread in turns
    arms: vec4<f32>,
    // seed tilt xyz, warp frequency in w
    axis_a: vec4<f32>,
    axis_b: vec4<f32>,
    axis_c: vec4<f32>,
    // mouth xyz, travel drive in w
    drift: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> u: Uniforms;

struct VertOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

struct Polar {
    radius: f32,
    angle: f32,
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

// Canted off the view so the far opening can leave the frame. `tilt` wanders.
fn tunnel_axis(tilt: vec3<f32>) -> vec3<f32> {
    return normalize(vec3<f32>(tilt.x * 0.95, tilt.y * 0.7, -1.0));
}

fn orient(q: vec3<f32>, axis: vec3<f32>, twist: f32) -> Polar {
    var side = cross(axis, vec3<f32>(0.0, 1.0, 0.0));
    if (length(side) < 1e-3) {
        side = cross(axis, vec3<f32>(1.0, 0.0, 0.0));
    }
    side = normalize(side);
    let up = normalize(cross(side, axis));
    let x = dot(q, side);
    let y = dot(q, up);
    let turned = vec2<f32>(cos(twist), sin(twist));
    let xr = x * turned.x - y * turned.y;
    let yr = x * turned.y + y * turned.x;
    var polar: Polar;
    polar.radius = length(vec2<f32>(xr, yr));
    polar.angle = atan2(yr, xr);
    return polar;
}

fn sideways(axis: vec3<f32>, dir: vec3<f32>, distance: f32) -> vec3<f32> {
    let raw = dir - axis * dot(dir, axis);
    let len = length(raw);
    if (len < 1e-3) {
        return normalize(cross(axis, vec3<f32>(0.0, 1.0, 0.0))) * distance;
    }
    return raw / len * distance;
}

// Evaluated on the shell, so a thin crest is a thin line on screen rather than
// a feature the march can skip. Integer multiples of the angle hide the seam.
fn strand(coord: f32) -> f32 {
    let s = sin(coord);
    return exp(-s * s * 16.0);
}

fn broken(coord: f32, gap: f32) -> f32 {
    let keep = smoothstep(0.08, 0.7, 0.5 + 0.5 * sin(gap));
    return strand(coord) * keep;
}

fn web(angle: f32, along_s: f32, fold: f32, phase: f32) -> f32 {
    let wa = sin(angle * 2.0 + along_s * 0.27 + phase) * 0.75
        + sin(angle * 5.0 - along_s * 0.11) * 0.3;
    let wz = sin(angle * 3.0 - phase) * 0.55 + sin(angle + along_s * 0.19) * 0.35;
    let a = angle + wa + u.extra.y * 0.3;
    let z = along_s * (0.16 + fold * 0.045) + wz;
    var lines = broken(a * 3.0 + z * 2.2, z * 1.3 + a * 2.0);
    lines = lines + broken(a * 5.0 - z * 1.6 + phase, z * 0.7 - a * 4.0) * 0.85;
    lines = lines + broken(a * 8.0 + z * 3.4, a * 2.0 + z * 1.8 + phase) * 0.55;
    lines = lines + broken(-a * 2.0 + z * 4.1, z * 1.1 + phase) * 0.45;
    let haze_a = 0.5 + 0.5 * sin(a + z * 0.6);
    let haze_b = 0.5 + 0.5 * sin(z * 0.45 - a * 2.0);
    return lines + haze_a * haze_a * haze_b * haze_b * 0.28;
}

fn veil(r: f32, throat: f32, reach: f32) -> f32 {
    let bore = smoothstep(throat * 0.12, throat * 0.92, r);
    let fade = exp(-pow(r / max(reach, 0.4), 1.45));
    return bore * fade;
}

fn sample_gas(q: vec3<f32>, axis: vec3<f32>, scroll: f32, throat: f32, reach: f32, phase: f32, fold: f32) -> f32 {
    let along = dot(q, axis);
    let along_s = along - scroll;
    let polar = orient(q, axis, along_s * 0.26 + phase);
    // Negative along is the near side. Widen it so the eye stays in the bore
    // and the near filaments fall outside the frame.
    let flare = 1.0 + max(-along, 0.0) * 0.34;
    return web(polar.angle, along_s, fold, phase) * veil(polar.radius, throat * flare, reach * flare);
}

fn tint_at(p: vec3<f32>, base: vec3<f32>) -> vec3<f32> {
    let spread = u.arms.w;
    let ang = sin(dot(p, vec3<f32>(1.7, 0.91, 1.27)) + u.arms.y) * spread * 6.2831853;
    let axis = vec3<f32>(0.57735027, 0.57735027, 0.57735027);
    let tilted = base * cos(ang) + cross(axis, base) * sin(ang);
    return tilted + axis * dot(axis, base) * (1.0 - cos(ang));
}

@fragment
fn fs(input: VertOut) -> @location(0) vec4<f32> {
    let field = vec3<f32>(0.015, 0.016, 0.02);
    let ndc_xy = vec2<f32>(input.uv.x * 2.0 - 1.0, 1.0 - input.uv.y * 2.0);
    let near = unproject(vec3<f32>(ndc_xy, 0.0));
    let far = unproject(vec3<f32>(ndc_xy, 1.0));
    let dir = normalize(far - near);
    let eye = u.eye_time.xyz;
    let axis = tunnel_axis(u.axis_a.xyz);
    let motion = max(u.extra.z, 0.0);
    let scroll = u.eye_time.w * motion * (0.25 + max(u.drift.w, 0.0));
    let scale = max(u.color_scale.w, 0.05);
    let arm = clamp(max(u.arms.x, 0.0), 0.0, 4.2);
    let fold = max(u.shape.y, 0.2);
    let phase = u.arms.y;
    let throat = 0.72 + scale * 0.34;
    let reach = 3.6 + arm * 0.9;
    let mouth = u.drift.xyz;
    let braid = sideways(axis, u.axis_b.xyz, 1.05 + scale * 0.35);
    let evaporation = clamp(u.shape.x, 0.0, 1.6);
    let flatness = clamp(u.shape.z, 0.0, 1.0);
    let thin = (1.0 - evaporation * 0.45) * (1.0 - flatness * 0.35);
    var transmittance = 1.0;
    var radiance = vec3<f32>(0.0);
    let base = max(u.color_scale.rgb, vec3<f32>(0.0));
    let core = max(u.shape.w, 0.0);
    let burst = max(u.extra.x, 0.0);
    let luminous = 1.2 - flatness * 0.55;
    for (var i = 0; i < 14; i = i + 1) {
        if (transmittance < 0.03) {
            break;
        }
        let dist = 0.6 + f32(i) * f32(i) * 0.065;
        let world = eye + dir * dist;
        var q = world - mouth;
        if (u.arms.z > 0.5) {
            q.x = abs(q.x);
        }
        let primary = sample_gas(q, axis, scroll, throat, reach, phase, fold);
        let companion = sample_gas(q - braid, axis, scroll, throat * 0.7, reach * 0.85, phase + 1.7, fold);
        let d = (primary + companion * 0.55) * thin * exp(-dist * dist / 260.0);
        let tint = tint_at(world, base);
        let glow = d * (0.9 + core * 1.7 + burst * 1.45);
        radiance = radiance + tint * glow * luminous * transmittance * 0.38 * 3.4;
        transmittance = transmittance * exp(-d * 0.48);
    }
    // Keep every uniform field live so the block stays 272 bytes.
    let keep = dot(u.view_proj[0], u.axis_c);
    radiance = radiance + vec3<f32>(keep * 0.0);
    if (u.extra.w > 0.5) {
        let lit = radiance / (vec3<f32>(1.0) + radiance);
        return vec4<f32>(field * transmittance + lit, 1.0);
    }
    return vec4<f32>(field * transmittance + radiance, 1.0);
}
