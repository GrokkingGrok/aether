// SPDX-License-Identifier: GPL-2.0-or-later

// Full-resolution march of one body. The body is a smooth union of kernels.
// A miss stays the idle field, so the creature keeps empty space around it.
// The idle field is (0.015, 0.016, 0.02).
// light_dir.w is the viewport height in pixels, used to seat the silhouette.

struct Uniforms {
    inv_view_proj: mat4x4<f32>,
    // xyz is the eye. w is the main-body radius, used to scale crease shading.
    eye_time: vec4<f32>,
    // merge, mirror (1 folds x), tonemap, kernel count
    shape: vec4<f32>,
    light_dir: vec4<f32>,
    // pairs of (xyz, radius) and (rgb, unused), 48 kernels
    kernels: array<vec4<f32>, 96>,
}

@group(0) @binding(0)
var<uniform> u: Uniforms;

struct VertOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

const FIELD: vec3<f32> = vec3<f32>(0.015, 0.016, 0.02);
const MAX_KERNELS: i32 = 48;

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

fn kernel_count() -> i32 {
    return clamp(i32(u.shape.w + 0.5), 0, MAX_KERNELS);
}

fn folded(p: vec3<f32>) -> vec3<f32> {
    if (u.shape.y > 0.5) {
        return vec3<f32>(abs(p.x), p.y, p.z);
    }
    return p;
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

fn field(p: vec3<f32>) -> f32 {
    let q = folded(p);
    let k = max(u.shape.x, 0.012);
    let count = kernel_count();
    var dist = 8.0;
    for (var i = 0; i < MAX_KERNELS; i = i + 1) {
        if (i >= count) {
            break;
        }
        let packed = u.kernels[i * 2];
        let here = length(q - packed.xyz) - max(packed.w, 0.0);
        dist = smin(dist, here, k);
    }
    return dist;
}

fn surface_color(p: vec3<f32>) -> vec3<f32> {
    let q = folded(p);
    let count = kernel_count();
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var i = 0; i < MAX_KERNELS; i = i + 1) {
        if (i >= count) {
            break;
        }
        let packed = u.kernels[i * 2];
        let tint = u.kernels[i * 2 + 1].rgb;
        let influence = packed.w / (length(q - packed.xyz) + 0.04);
        sum = sum + tint * influence;
        weight = weight + influence;
    }
    return sum / max(weight, 1e-3);
}

fn pixel_world(t: f32) -> f32 {
    // 50 degree vertical field of view: 2 * tan(25 deg) is about 0.932.
    let height = max(u.light_dir.w, 1.0);
    return t * 0.932 / height;
}

fn normal_at(p: vec3<f32>) -> vec3<f32> {
    let e = 0.0035;
    let dx = field(p + vec3<f32>(e, 0.0, 0.0)) - field(p - vec3<f32>(e, 0.0, 0.0));
    let dy = field(p + vec3<f32>(0.0, e, 0.0)) - field(p - vec3<f32>(0.0, e, 0.0));
    let dz = field(p + vec3<f32>(0.0, 0.0, e)) - field(p - vec3<f32>(0.0, 0.0, e));
    return normalize(vec3<f32>(dx, dy, dz));
}

fn shade(p: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let n = normal_at(p);
    let view = normalize(-dir);
    let light = normalize(u.light_dir.xyz);
    let ndotl = dot(n, light);
    let wrap = clamp((ndotl + 0.2) / 1.2, 0.0, 1.0);
    let fres = pow(clamp(1.0 - dot(n, view), 0.0, 1.0), 2.4);
    let halfway = normalize(light + view);
    let spec = pow(clamp(dot(n, halfway), 0.0, 1.0), 42.0);
    let albedo = surface_color(p);
    let scale = clamp(u.eye_time.w, 0.12, 1.4);
    let crease = max(0.02, 0.13 * scale);
    let cavity = clamp(field(p + n * crease) / crease, 0.0, 1.0);
    let thick_d = max(0.025, 0.18 * scale);
    let thick = clamp(-field(p - n * thick_d) / thick_d, 0.0, 1.0);
    var body = albedo * (0.16 + wrap * 0.9) * (0.42 + 0.58 * cavity);
    let crest = albedo * cavity * 0.25;
    body = body + crest;
    let shadow = albedo * vec3<f32>(0.42, 0.18, 0.22);
    body = body + shadow * thick * (1.0 - wrap) * 0.45;
    let rim = albedo * fres * 0.7;
    let shine = albedo * spec * 0.85 + vec3<f32>(spec * 0.15);
    return body + rim + shine;
}

fn tonemap(color: vec3<f32>) -> vec3<f32> {
    if (u.shape.z > 0.5) {
        return color / (vec3<f32>(1.0) + color);
    }
    return color;
}

@fragment
fn fs(input: VertOut) -> @location(0) vec4<f32> {
    let count = kernel_count();
    if (count < 1) {
        return vec4<f32>(tonemap(FIELD), 1.0);
    }
    let ndc_xy = vec2<f32>(input.uv.x * 2.0 - 1.0, 1.0 - input.uv.y * 2.0);
    let near = unproject(vec3<f32>(ndc_xy, 0.0));
    let far = unproject(vec3<f32>(ndc_xy, 1.0));
    let dir = normalize(far - near);
    let eye = u.eye_time.xyz;
    let radius = 2.15;
    let toward = dot(eye, dir);
    let disc = toward * toward - (dot(eye, eye) - radius * radius);
    if (disc < 0.0) {
        return vec4<f32>(tonemap(FIELD), 1.0);
    }
    let root = sqrt(disc);
    let enter = max(-toward - root, 0.02);
    let leave = -toward + root;
    var t = enter;
    for (var step = 0; step < 128; step = step + 1) {
        if (t > leave) {
            break;
        }
        let p = eye + dir * t;
        let dist = field(p);
        let pixel = pixel_world(t);
        if (dist < pixel * 0.85) {
            var refined = t;
            for (var sit = 0; sit < 5; sit = sit + 1) {
                refined = refined + field(eye + dir * refined) * 0.85;
            }
            let seated = eye + dir * refined;
            let gap = field(seated);
            let cover = clamp(0.55 - gap / max(pixel, 1e-4), 0.0, 1.0);
            let color = mix(FIELD, shade(seated, dir), cover);
            return vec4<f32>(tonemap(color), 1.0);
        }
        t = t + max(dist * 0.82, pixel * 0.45);
    }
    return vec4<f32>(tonemap(FIELD), 1.0);
}
