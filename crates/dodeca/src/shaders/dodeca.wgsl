// SPDX-License-Identifier: GPL-2.0-or-later

struct Scene {
    screen: vec4<f32>, // clip scale xy, pixel width, lens
    camera: vec4<f32>, // cos/sin travel, cos/sin roll
    phase: vec4<f32>,  // cos/sin τ, flow, glint
    light: vec4<f32>,  // edge pulse, energy, threads, shimmer
    detail: vec4<f32>, // depth, fibers, unused
    steps: vec4<u32>,  // edge, near fiber, far fiber, strands in a near bundle
    cells: array<vec4<f32>, 60>,
    edges: array<array<vec4<f32>, 2>, 10>,
    portal: array<vec4<f32>, 5>,
}

@group(0) @binding(0) var<uniform> u: Scene;

const TAU = 6.283185307;
const EDGE = 0u;
const CORE = 1u;
const THREAD = 2u;
const FINE = 3u;
const GLASS = 4u;

// Unit quaternions, scalar last.
fn product(p: vec4<f32>, q: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(p.w*q.xyz + q.w*p.xyz + cross(p.xyz, q.xyz), p.w*q.w - dot(p.xyz, q.xyz));
}

// Project in the camera's left-invariant frame. The wide-angle lens
// compresses distant images towards the axis before the antipodal focus.
fn project(p: vec4<f32>) -> vec2<f32> {
    let far = max(0.0, 0.87 - p.w);
    let z = max(0.0, p.z) * (1.0 + 1.9 * far * far * far / max(0.05, 1.0 + p.w));
    let distance = length(vec3<f32>(p.xy, z));
    return p.xy * (u.screen.w / max(0.001, z * 0.66 + 0.34 * distance));
}

struct Strip {
    @builtin(position) position: vec4<f32>,
    @location(0) band: vec4<f32>, // transverse distance, longitudinal parameter, depth, visibility
    @location(1) @interpolate(flat) kind: u32,
}

fn clip(xy: vec2<f32>, z: f32) -> vec4<f32> {
    let rotated = vec2<f32>(xy.x*u.camera.z - xy.y*u.camera.w, dot(xy, u.camera.wz));
    return vec4<f32>(rotated * u.screen.xy, z, 1.0);
}

// Wind tracers through the transverse E and cB frame. Even harmonics
// close at s+π with the same tangent. Differentiate the offset as well
// as the fiber so that adjacent pieces share a screen-space normal.
struct Curve {
    point: vec4<f32>,
    tangent: vec4<f32>,
}

fn filament(q: vec4<f32>, t: f32, trace: u32) -> Curve {
    let k = vec4<f32>(0.0, 0.0, 1.0, 0.0);
    if (trace == 0u) {
        return Curve(q, product(q, k));
    }
    let e = u.phase.xy;
    let b = vec2<f32>(e.y, -e.x);
    let fine = trace > 2u;
    let frequency = select(18.0, 32.0, fine);
    let theta = frequency*t + u.phase.z;
    let axis_e = cos(theta)*e + sin(theta)*b;
    let axis_b = cos(theta)*b - sin(theta)*e;
    let axis = select(axis_e, axis_b, trace % 2u == 0u);
    let slope = select(axis_b, -axis_e, trace % 2u == 0u);
    let angle = select(0.012, 0.019, fine);
    let offset = vec4<f32>(axis * sin(angle), 0.0, cos(angle));
    let derivative = vec4<f32>(frequency*slope*sin(angle), 0.0, 0.0);
    return Curve(product(q, offset), product(q, product(k, offset) + derivative));
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Strip {
    let segment = index / 6u;
    let corner = array(0u, 1u, 2u, 2u, 1u, 3u)[index % 6u];
    let end = corner / 2u;
    let side = f32(corner % 2u) * 2.0 - 1.0;
    let inverse_camera = vec4<f32>(0.0, 0.0, -u.camera.y, u.camera.x);
    var p: vec4<f32>;
    var tangent: vec4<f32>;
    var t: f32;
    var kind = EDGE;
    var brightness = 1.0;
    let bevels = 120u * 10u * u.steps.x;
    let fibers = bevels + 120u * 5u * u.steps.x;
    if (segment < bevels) {
        let edge = segment / u.steps.x;
        let cell = edge / 10u;
        let g = u.cells[cell % 60u] * select(1.0, -1.0, cell >= 60u);
        let pose = product(inverse_camera, g);
        let a = u.edges[edge % 10u][0];
        let b = u.edges[edge % 10u][1];
        t = f32(segment % u.steps.x + end) / f32(u.steps.x);
        p = product(pose, normalize(mix(a, b, t)));
        tangent = product(pose, b - a);
    } else if (segment < fibers) {
        // Glaze the family of faces traversed by the camera. This is
        // an inset on the actual spherical pentagon, not a screen decal.
        let edge = (segment - bevels) / u.steps.x;
        let cell = edge / 5u;
        let g = u.cells[cell % 60u] * select(1.0, -1.0, cell >= 60u);
        let pose = product(inverse_camera, g);
        let a = u.portal[edge % 5u];
        let b = u.portal[(edge+1u) % 5u];
        t = f32(segment % u.steps.x + end) / f32(u.steps.x);
        let border = mix(a, b, t);
        let inset = f32(corner % 2u);
        p = product(pose, normalize(vec4<f32>(border.xy * (1.0 - 0.33*inset), border.zw)));
        let axial = 1.0 - smoothstep(0.01, 0.1, dot(g.xy,g.xy));
        let visible = smoothstep(0.0, 0.12, p.z) * smoothstep(-0.97, -0.66, p.w);
        return Strip(clip(project(p), p.z), vec4<f32>(inset, t, 1.0-p.w, visible * (0.25 + axial)), GLASS);
    } else {
        let index_in_fibers = segment - fibers;
        let near_count = 5u * u.steps.y * u.steps.w;
        let close = index_in_fibers < near_count;
        let samples = select(u.steps.z, u.steps.y, close);
        let i = index_in_fibers - select(near_count, 0u, close);
        let strand = i / samples;
        let cell = select(5u + strand, strand / u.steps.w, close);
        let trace = select(0u, strand % u.steps.w, close);
        let pose = product(inverse_camera, u.cells[cell]);
        // A generic lift g exp(βj) exp(sk); ∂s is X₃. Its antipode
        // at s+π represents the same point of the closed Seifert loop.
        let seed = vec4<f32>(0.0, sin(0.175), 0.0, cos(0.175));
        // Only the semicircle in front of the eye has positive z.
        let base = product(pose, seed);
        t = 0.5*TAU * f32(i % samples + end) / f32(samples) - atan2(base.z, base.w);
        let q = product(base, vec4<f32>(0.0, 0.0, sin(t), cos(t)));
        brightness = 0.004 + 2.8 * exp2(-37.0 * dot(q.xy,q.xy));
        let curve = filament(q, t, trace);
        p = curve.point;
        tangent = curve.tangent;
        kind = select(select(THREAD, FINE, trace > 2u), CORE, trace == 0u);
    }
    let center = project(p);
    let delta = project(normalize(p + 0.002 * tangent)) - center;
    let normal = vec2<f32>(-delta.y, delta.x) * inverseSqrt(max(dot(delta, delta), 1e-15));
    let near = smoothstep(0.0, 0.10, p.z);
    let visible = near * smoothstep(-0.59, -0.05, p.w);
    let width = select(0.019, 0.028, kind == EDGE) * (0.45 + 0.55 * max(0.0, p.w));
    let half_width = max(2.0 * u.screen.z, width) * select(0.0, 1.0, visible > 0.0);
    let xy = center + normal * half_width * side;
    return Strip(clip(xy, p.z), vec4<f32>(side * half_width, t, 1.0 - p.w, visible * brightness), kind);
}

fn line(d: f32, radius: f32) -> f32 {
    let width = max(0.78 * u.screen.z, radius);
    let x = d / width;
    return exp2(-x*x) * max(0.18, radius / width);
}

@fragment
fn fs_main(input: Strip) -> @location(0) vec4<f32> {
    // Edge-on triangles can be thinner than rasterizer subpixel precision.
    // Bound interpolants before exponentiation to keep bloom finite.
    let d = saturate(abs(input.band.x));
    let t = select(input.band.y, saturate(input.band.y), input.kind == EDGE || input.kind == GLASS);
    let depth = clamp(input.band.z, 0.0, 2.0);
    let visibility = clamp(input.band.w, 0.0, 2.0);
    let fade = visibility * exp2(-depth * (4.8 - 2.0 * u.detail.x));
    let cyan = vec3<f32>(0.002, 0.69, 1.35);
    let gold = vec3<f32>(1.6, 0.38, 0.01);
    let indigo = vec3<f32>(0.065, 0.024, 0.58);
    var color: vec3<f32>;
    let footprint = fwidth(d);
    if (input.kind == GLASS) {
        let motion = 0.5 + 0.5*cos(TAU*t + u.phase.w);
        let tint = mix(indigo, cyan, 0.08 + 0.92 * motion);
        let border = exp2(-d * 18.0);
        let sharp = 1.0 / max(1.0, 46.0 * footprint);
        let etch = sharp * (exp2(-140.0*sharp*abs(d-0.12)) + 0.4 * exp2(-90.0*sharp*abs(d-0.24)));
        let flutes = sharp * exp2(4.0 * (cos(125.0*d + 2.0*t) - 1.0));
        let flare = exp2(-36.0 * min(t, 1.0-t));
        let glass = tint * (0.92 * border + etch * (0.66 + u.light.w))
            + indigo * (0.01 + 0.055 * flutes) * (1.0-d)
            + gold * sharp * exp2(-160.0*sharp*abs(d-0.4)) * (0.09 + 2.1*flare)
            + cyan * flare * exp2(-6.0*d);
        return vec4<f32>(glass * visibility * (1.5 + 3.0*u.light.x)
            * exp2(-depth * (2.0 - 1.1*u.detail.x)), 1.0);
    } else if (input.kind == EDGE) {
        let junction = exp2(-50.0 * min(t, 1.0 - t));
        let shimmer = 0.5 + 0.5 * cos(TAU * t * 4.0 + u.phase.w);
        let sweep = exp2(7.0 * (cos(TAU*t + u.phase.w) - 1.0));
        let edge = line(d, 0.0013) * (0.76 + 1.8*sweep + 3.0*junction);
        let etch = line(d - 0.006, 0.00055) * (0.13 + u.light.w * shimmer);
        let haze = exp2(-d*220.0) * (0.13 + 2.0 * junction);
        let tint = mix(indigo, cyan, 0.11 + 0.52 * sweep);
        color = (tint * (edge + etch + haze) + gold * junction * line(d, 0.0035))
            * (0.45 + 1.28 * u.light.x);
    } else {
        // Constant phase moves toward decreasing s, along -X₃.
        let wave = cos(6.0*t + u.phase.z);
        let spark = exp2(8.0 * (wave - 1.0));
        let core = input.kind == CORE;
        let tint = select(cyan, gold, core);
        let threads = (0.48 + 1.9 * u.light.z) * select(1.0, 0.28, input.kind == FINE);
        let strength = select(threads, 1.0, core);
        let thread = line(d, select(0.00087, 0.0026, core)) + 0.16 * exp2(-d*310.0);
        color = tint * thread * strength * (0.94 + 8.8 * spark) * (0.95 + 3.0 * u.light.y)
            * u.detail.y;
    }
    return vec4<f32>(color * fade, 1.0);
}
