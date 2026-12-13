// SPDX-License-Identifier: GPL-2.0-or-later

struct Field {
    phase: vec4<f32>,  // cos τ, sin τ, fiber phase, glint phase
    light: vec4<f32>,  // energy, swell, focus, shimmer
    detail: vec4<f32>, // E, B, harmonic count, unused
}

@group(0) @binding(0) var<uniform> u: Field;

struct Sector {
    @builtin(position) position: vec4<f32>,
    @location(0) z: vec2<f32>,
}

// Enclose |arg z| ≤ π/5 with a little room for the resolve's bilinear
// footprint. The rest of the rectangular target is never sampled.
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Sector {
    let z = array(vec2<f32>(-0.02, 0.0), vec2<f32>(0.29, -0.23), vec2<f32>(0.29, 0.23))[index];
    let uv = (z + vec2<f32>(0.01, 0.21)) / vec2<f32>(0.30, 0.42);
    return Sector(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), z);
}

fn mul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(a.x*b.x - a.y*b.y, a.x*b.y + a.y*b.x);
}

fn fifth(z: vec2<f32>) -> vec2<f32> {
    let s = mul(z, z);
    return mul(mul(s, s), z);
}

// Phase of a/b, without division at a branch point.
fn relative(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let q = mul(a, vec2<f32>(b.x, -b.y));
    return q * inverseSqrt(max(dot(q, q), 1e-24));
}

// Band-limit the narrow ridges as they wind into the core.
fn thread(phase: f32) -> f32 {
    let width = fwidth(phase);
    let d = 1.0 - cos(phase);
    let sharp = 35.0 + 85.0 * u.light.z;
    let blur = 1.0 + 0.05 * sharp * width * width;
    return exp2(-sharp * d / blur) * inverseSqrt(blur);
}

fn vortex(q: vec2<f32>, r: f32, turns: f32, tint: vec3<f32>) -> vec3<f32> {
    let flow = u.phase.z;
    let twist = turns * log(1.0 + 3.0 * r) + flow + u.light.y * 3.8 * r;
    let wave = mul(q, vec2<f32>(cos(twist), sin(twist)));

    // Components in the transverse frame E/A=(cos τ,sin τ),
    // cB/A=(sin τ,-cos τ). Their cross product points along -X3.
    let e = dot(wave, u.phase.xy);
    let b = dot(wave, vec2<f32>(u.phase.y, -u.phase.x));
    let arm = 1.0 - e;
    let ribbon = exp2(-3.6 * arm);
    let filament = thread(b * 2.7) * ribbon;
    let harmonic = u.detail.z * (4.2 * b + 5.0 * r);
    let silk = thread(harmonic + flow);
    let weave = thread(u.detail.z * (3.8 * e - 5.0 * r) - flow);
    let glint = 0.5 + 0.5 * cos(23.0 * r - u.phase.w);
    let light = 0.075 * ribbon + 3.75 * filament
        + (0.025 + 1.0 * ribbon) * (0.5 + 1.6 * u.detail.x) * silk
        + (0.006 + 0.28 * ribbon) * (0.4 + 2.0 * u.detail.y) * weave
        + (1.0 + 6.0 * u.light.w * glint) * silk * weave;
    let envelope = (1.0 - smoothstep(0.44, 1.0, r)) * smoothstep(0.01, 0.09, r);
    return tint * (light * envelope + 8.0 * exp2(-2900.0 * r * r));
}

@fragment
fn fs_main(input: Sector) -> @location(0) vec4<f32> {
    let z = input.z;
    let one = vec2<f32>(1.0, 0.0);
    let x = fifth(z);
    let x2 = mul(x, x);
    let x4 = mul(x2, x2);

    // Klein's binary icosahedral forms in the north-vertex chart.
    // The simple zeros are the 12 vertices, 20 faces and 30 edge centers.
    let f = mul(z, x2 + 11.0*x - one);
    let h = x4 + one + 228.0*mul(x, one - x2) + 494.0*x2;
    let t = mul(x4, x2) + one + 522.0*mul(x, x4 - one) - 10005.0*(x4 + x2);

    // a + b = c. These all have degree 60, so the common spinor phase
    // drops out of their ratios. The local phases wind 5, 3 and 2 times.
    let a = 1728.0 * fifth(f);
    let b = mul(mul(h, h), h);
    let c = mul(t, t);
    let k = 1.0 / (1.0 + dot(z, z));
    let k3 = k*k*k;
    let k5 = k3*k*k;
    let d5 = length(f) * k3*k3;
    let d3 = length(h) * k5*k5;
    let d2 = length(t) * k5*k5*k5;

    let cyan = vec3<f32>(0.002, 0.72, 1.4);
    let violet = vec3<f32>(0.32, 0.015, 1.25);
    let gold = vec3<f32>(1.6, 0.41, 0.012);
    let v5 = vortex(relative(a, b+c), d5 * 5.6, 7.2, mix(cyan, violet, smoothstep(0.08, 0.155, d5)));
    let v3 = vortex(relative(b, c+a), d3 * 1.46, 4.6, mix(violet, cyan, smoothstep(0.2, 0.56, d3)));
    let v2 = vortex(relative(c, b-a), d2 * 1.75, 3.0, gold);
    let swell = 17.0 * d5*d5 - 0.46 * d3*d3 + 0.21 * cos(u.phase.z) * d2*d2;
    let contour = 6.2831853 * swell + u.phase.z + u.light.y * 2.0;
    let band = exp2(5.0 * (cos(contour) - 1.0));
    let lines = thread(contour * u.detail.z + u.phase.w);
    let web = mix(violet, cyan, band) * (0.012 + 0.72 * lines) * band;
    let color = (v5 + v3 + v2 * 0.72 + web) * (0.77 + 2.0 * u.light.x);
    return vec4<f32>(color, 1.0);
}
