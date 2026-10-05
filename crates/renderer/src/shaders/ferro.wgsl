// SPDX-License-Identifier: GPL-2.0-or-later

// Full-resolution march of the ferrofluid. The surface is a smooth union of
// drops. Spikes stand up along the field, taller where a pole pulls. Each glob
// is tinted like a relief map: hue, lightness, and terraces follow the
// distance from that glob's center of mass, in units of its own reach.
// A miss draws the idle field (0.015, 0.016, 0.02) with a faint vignette.

struct Uniforms {
    inv_view_proj: mat4x4<f32>,
    // xyz is the eye. w is fluid time in seconds.
    eye: vec4<f32>,
    // drop count, tonemap, viewport height in pixels, smooth-union width
    look: vec4<f32>,
    // spike height (share of reach), density, shimmer, lattice phase
    spikes: vec4<f32>,
    // hue turn per unit of relief (radians), terraces per unit, contour strength, sparkle
    relief: vec4<f32>,
    // xyz pole, w strength. The fourth entry is the field axis and its stretch.
    poles: array<vec4<f32>, 4>,
    // per drop: (xyz, radius), (OKLab, unused), (glob center, glob reach)
    drops: array<vec4<f32>, 168>,
}

@group(0) @binding(0)
var<uniform> u: Uniforms;

struct VertOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

const FIELD: vec3<f32> = vec3<f32>(0.015, 0.016, 0.02);
const MAX_DROPS: i32 = 56;
const MAX_HITS: i32 = 40;
const KEY: vec3<f32> = vec3<f32>(-0.42, 0.78, 0.46);

// Drops whose bounds the current ray passes through.
var<private> hits: array<i32, 40>;
var<private> hit_count: i32 = 0;
// The field axis, the lengthening along it, and its square root, set once per pixel.
var<private> axis: vec3<f32>;
var<private> long: f32 = 1.0;
var<private> root_long: f32 = 1.0;
// How far the last field sample was from the foot of any spike, or 0 on one.
var<private> spike_gap: f32 = 0.0;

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

fn drop_count() -> i32 {
    return clamp(i32(u.look.x + 0.5), 0, MAX_DROPS);
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

// The tallest a spike can stand on a glob of `reach`.
fn spike_room(reach: f32) -> f32 {
    return u.spikes.x * reach;
}

// Every glob is drawn out along the field axis about its own center of mass,
// keeping its volume. This maps a world offset from that center back to the
// glob at rest.
fn at_rest(offset: vec3<f32>) -> vec3<f32> {
    let along = dot(offset, axis);
    return axis * (along / long) + (offset - axis * along) * root_long;
}

// Distance from `p` to drop `i`, drawn out with its glob: xyz is the
// gradient and w the distance. The rest map stretches
// distances by at most the square root of the lengthening, so dividing by it
// keeps the march from overshooting.
fn drop_dist(p: vec3<f32>, i: i32) -> vec4<f32> {
    let body = u.drops[i * 3];
    let center = u.drops[i * 3 + 2].xyz;
    let rest = center + at_rest(p - center) - body.xyz;
    let span = max(length(rest), 1e-5);
    // The rest map is symmetric, so it carries the gradient back as well.
    return vec4<f32>(at_rest(rest / span) / root_long, (span - body.w) / root_long);
}

// Keeps the drops this ray can touch and returns where the ray enters and
// leaves their bounds. A miss returns an empty span.
fn gather(eye: vec3<f32>, dir: vec3<f32>) -> vec2<f32> {
    let k = u.look.w;
    var enter = 1e9;
    var leave = -1e9;
    hit_count = 0;
    for (var i = 0; i < MAX_DROPS; i = i + 1) {
        if (i >= drop_count() || hit_count >= MAX_HITS) {
            break;
        }
        let body = u.drops[i * 3];
        let glob = u.drops[i * 3 + 2];
        // Test the ray against the drop at rest. A world distance grows by at
        // most the square root of the lengthening there.
        let bound = body.w + (k + spike_room(glob.w) + 0.02) * root_long;
        let offset = glob.xyz + at_rest(eye - glob.xyz) - body.xyz;
        let ray = at_rest(dir);
        let a = dot(ray, ray);
        let b = dot(offset, ray) / a;
        let c = (dot(offset, offset) - bound * bound) / a;
        let disc = b * b - c;
        if (disc <= 0.0) {
            continue;
        }
        let root = sqrt(disc);
        let far = -b + root;
        if (far <= 0.0) {
            continue;
        }
        hits[hit_count] = i;
        hit_count = hit_count + 1;
        enter = min(enter, max(-b - root, 0.02));
        leave = max(leave, far);
    }
    return vec2<f32>(enter, leave);
}

struct Glob {
    dist: f32,
    // Gradient of the plain union. Its length is near 1 close to the skin.
    slope: vec3<f32>,
    center: vec3<f32>,
    reach: f32,
}

// The plain union, and the glob center and reach blended across the drops near `p`.
fn melt(p: vec3<f32>) -> Glob {
    let k = u.look.w;
    var dist = 1e4;
    var slope = vec3<f32>(0.0);
    var glob = vec4<f32>(0.0, 0.0, 0.0, 0.3);
    for (var s = 0; s < MAX_HITS; s = s + 1) {
        if (s >= hit_count) {
            break;
        }
        let i = hits[s];
        let sample = drop_dist(p, i);
        let here = sample.w;
        // The smooth union's gradient is the same blend of the two gradients.
        // The glob center and reach ride along on that blend too.
        let h = clamp(0.5 + 0.5 * (here - dist) / k, 0.0, 1.0);
        slope = mix(sample.xyz, slope, h);
        glob = mix(u.drops[i * 3 + 2], glob, h);
        dist = mix(here, dist, h) - k * h * (1.0 - h);
    }
    var out: Glob;
    out.dist = dist;
    out.slope = slope;
    out.center = glob.xyz;
    out.reach = max(glob.w, 0.02);
    return out;
}

fn turn_y(v: vec3<f32>, angle: f32) -> vec3<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec3<f32>(c * v.x + s * v.z, v.y, -s * v.x + c * v.z);
}

fn turn_x(v: vec3<f32>, angle: f32) -> vec3<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec3<f32>(v.x, c * v.y - s * v.z, s * v.y + c * v.z);
}

// How much the field raises the surface at `p`, from 0 to 1.
// The lattice of four tetrahedral waves puts spike tips in a near-even
// pattern on any sphere around the glob center.
fn spike_at(p: vec3<f32>, center: vec3<f32>, reach: f32) -> f32 {
    let rel = p - center;
    let dir = rel / max(length(rel), 1e-4);
    // The lattice is sampled by position in units of the glob's reach. On a
    // round glob that is one shell of the lattice. Along an arm the spikes
    // keep the same spacing instead of smearing into ridges.
    let clear = smoothstep(0.12, 0.4, length(rel) / max(reach, 1e-3));
    let density = u.spikes.y * sqrt(clamp(reach / 0.6, 0.15, 3.0));
    let phase = u.spikes.w;
    var q = turn_x(turn_y(rel / max(reach, 1e-3), phase), phase * 0.61) * density;
    let tremble = u.spikes.z * 0.28;
    q = q + tremble * sin(q.yzx * 1.7 + vec3<f32>(u.eye.w * 11.0, u.eye.w * 13.0, u.eye.w * 9.0));
    let lattice = (cos(dot(q, vec3<f32>(0.577, 0.577, 0.577)))
        + cos(dot(q, vec3<f32>(0.577, -0.577, -0.577)))
        + cos(dot(q, vec3<f32>(-0.577, 0.577, -0.577)))
        + cos(dot(q, vec3<f32>(-0.577, -0.577, 0.577)))) * 0.25;
    // Near a lattice peak `s` falls with the square of the angle, so the
    // square root turns it into a straight-sided cone with a fine tip.
    let s = clamp((lattice - 0.3) / 0.7, 0.0, 1.0);
    // The lattice changes by at most `density / reach` per unit of world
    // distance, more where the tremble bends it and the skin curves.
    spike_gap = max(0.3 - lattice, 0.0) * reach / (density * (1.0 + tremble * 1.7)) * 0.5;
    let cone = 1.0 - sqrt(1.0 - s * 0.985);
    let profile = pow(cone / 0.877, 1.25) * smoothstep(0.0, 0.18, s);
    var pull = 0.0;
    var total = 0.0;
    for (var k = 0; k < 3; k = k + 1) {
        let pole = u.poles[k];
        let toward = normalize(pole.xyz - center + vec3<f32>(1e-4, 0.0, 0.0));
        let facing = max(dot(dir, toward), 0.0);
        pull = pull + pole.w * facing * facing;
        total = total + pole.w;
    }
    let poled = pull / max(total, 1e-3) * clamp(total * 1.5, 0.0, 1.0);
    let axial = abs(dot(dir, axis));
    let drawn = axial * axial * clamp((long - 1.0) * 2.0, 0.0, 1.0);
    return profile * clear * (0.5 + 0.28 * poled + 0.22 * drawn);
}

fn field(p: vec3<f32>) -> f32 {
    let glob = melt(p);
    let room = spike_room(glob.reach);
    if (glob.dist > room + 0.04) {
        spike_gap = 0.0;
        return glob.dist - room;
    }
    // The lattice is read on the plain skin under `p`, so a spike is the skin
    // pushed out along its normal and never an island in the air.
    let skin = p - normalize(glob.slope + vec3<f32>(0.0, 1e-6, 0.0)) * glob.dist;
    return glob.dist - u.spikes.x * glob.reach * spike_at(skin, glob.center, glob.reach);
}

fn normal_at(p: vec3<f32>, e: f32) -> vec3<f32> {
    let a = vec3<f32>(1.0, -1.0, -1.0);
    let b = vec3<f32>(-1.0, -1.0, 1.0);
    let c = vec3<f32>(-1.0, 1.0, -1.0);
    let d = vec3<f32>(1.0, 1.0, 1.0);
    let n = a * field(p + a * e) + b * field(p + b * e) + c * field(p + c * e) + d * field(p + d * e);
    return normalize(n);
}

fn occlusion(p: vec3<f32>, n: vec3<f32>, reach: f32) -> f32 {
    var shade = 0.0;
    var weight = 1.0;
    for (var i = 1; i <= 3; i = i + 1) {
        let lift = reach * 0.1 * f32(i);
        shade = shade + (lift - field(p + n * lift)) * weight;
        weight = weight * 0.7;
    }
    return clamp(1.0 - shade * 2.2 / max(reach, 0.05), 0.0, 1.0);
}

// A dark studio: an overhead softbox, a cool strip on the left, a warm kicker
// on the right, and a faint floor.
fn studio(r: vec3<f32>) -> vec3<f32> {
    let up = r.y * 0.5 + 0.5;
    var light = mix(vec3<f32>(0.003, 0.004, 0.006), vec3<f32>(0.05, 0.056, 0.072), up * up);
    // A horizon band wraps a thin bright line around every glob.
    light = light + vec3<f32>(0.22, 0.24, 0.3) * exp(-pow((r.y - 0.04) * 9.0, 2.0));
    let box = r - normalize(vec3<f32>(-0.32, 0.9, 0.3));
    let soft = exp(-dot(box * vec3<f32>(1.0, 1.6, 1.3), box) * 5.0);
    light = light + vec3<f32>(4.0, 3.9, 3.7) * smoothstep(0.25, 0.75, soft);
    let strip = exp(-pow((r.x + 0.8) * 4.0, 2.0)) * smoothstep(-0.4, 0.2, r.y) * smoothstep(0.95, 0.3, r.y);
    light = light + vec3<f32>(0.6, 0.85, 1.5) * strip;
    let kick = exp(-pow((r.x - 0.8) * 5.0, 2.0)) * smoothstep(-0.2, 0.3, r.y) * smoothstep(0.8, 0.3, r.y)
        * smoothstep(0.3, -0.4, r.z);
    light = light + vec3<f32>(2.2, 1.2, 0.6) * kick;
    let floor = smoothstep(-0.05, -0.6, r.y);
    return light + vec3<f32>(0.025, 0.02, 0.018) * floor;
}

fn oklab_to_linear(lab: vec3<f32>) -> vec3<f32> {
    let l_ = lab.x + 0.3963377774 * lab.y + 0.2158037573 * lab.z;
    let m_ = lab.x - 0.1055613458 * lab.y - 0.0638541728 * lab.z;
    let s_ = lab.x - 0.0894841775 * lab.y - 1.2914855480 * lab.z;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    return vec3<f32>(
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    );
}

// Drop color at `p`, blended across neighbors, with the glob's center and reach.
fn tint_at(p: vec3<f32>) -> vec3<f32> {
    var lab = vec3<f32>(0.0);
    var total = 0.0;
    for (var s = 0; s < MAX_HITS; s = s + 1) {
        if (s >= hit_count) {
            break;
        }
        let i = hits[s];
        let body = u.drops[i * 3];
        let here = drop_dist(p, i).w;
        let weight = exp2(-max(here, 0.0) * 9.0 / max(body.w, 0.02)) + 1e-6;
        lab = lab + u.drops[i * 3 + 1].xyz * weight;
        total = total + weight;
    }
    return lab / total;
}

struct Relief {
    albedo: vec3<f32>,
    // 0 on the glob's nominal skin, positive up the spikes and out along the arms.
    height: f32,
}

// Hypsometric tint: the farther a point sits from its glob's center of mass,
// the further its hue turns and the lighter it gets. Soft terraces and thin
// contour lines make the steps read like a relief map.
fn relief(p: vec3<f32>, glob: Glob, pixel: f32, facing: f32) -> Relief {
    let lab = tint_at(p);
    let height = length(p - glob.center) / glob.reach - 1.0;
    let terraces = max(u.relief.y, 0.5);
    let x = height * terraces;
    let stepped = (floor(x) + smoothstep(0.2, 0.8, fract(x))) / terraces;
    let level = min(mix(height, stepped, 0.7), 2.4);
    let chroma = max(length(lab.yz), 0.06);
    let hue = atan2(lab.z, lab.y) + level * u.relief.x;
    let lightness = clamp(lab.x + level * 0.16, 0.4, 0.95);
    let saturation = chroma * clamp(1.0 + level * 0.35, 0.6, 1.4);
    var albedo = max(oklab_to_linear(vec3<f32>(lightness, saturation * cos(hue), saturation * sin(hue))), vec3<f32>(0.0));
    let width = pixel / glob.reach * terraces / max(facing, 0.25) * 1.2;
    let edge = abs(fract(x + 0.5) - 0.5);
    let line = 1.0 - smoothstep(width * 0.5, width * 1.5, edge);
    albedo = albedo * (1.0 - line * u.relief.z);
    var out: Relief;
    out.albedo = albedo;
    out.height = height;
    return out;
}

fn ggx(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, rough: f32) -> f32 {
    let h = normalize(v + l);
    let nh = max(dot(n, h), 0.0);
    let nl = max(dot(n, l), 0.0);
    let nv = max(dot(n, v), 1e-3);
    let a = rough * rough;
    let a2 = a * a;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    let distribution = a2 / (3.14159 * d * d);
    let k = a * 0.5;
    let visibility = 1.0 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k));
    return distribution * visibility * nl * 0.25;
}

fn shade(p: vec3<f32>, dir: vec3<f32>, pixel: f32) -> vec3<f32> {
    let n = normal_at(p, max(pixel * 0.6, 0.0012));
    let v = -dir;
    let glob = melt(p);
    let facing = max(dot(n, v), 0.0);
    let tint = relief(p, glob, pixel, facing);
    let albedo = tint.albedo;
    let key = normalize(KEY);
    let ao = occlusion(p, n, glob.reach);
    let wrap = clamp((dot(n, key) + 0.3) / 1.3, 0.0, 1.0);
    let fill = clamp(dot(n, normalize(vec3<f32>(0.7, 0.1, 0.7))) * 0.5 + 0.5, 0.0, 1.0);
    // Ferrofluid is a dark mirror. Here it is a tinted one: the body color
    // carries the relief, and the reflections are tinted by it too.
    let diffuse = albedo * (0.04 + wrap * 0.95 + fill * 0.16) * ao;
    let f0 = vec3<f32>(0.05) + albedo * 0.55;
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - facing, 5.0);
    let mirror = studio(reflect(dir, n));
    let coat = mirror * fresnel * mix(0.3, 1.0, ao);
    let spec = ggx(n, v, key, 0.1) * vec3<f32>(3.4, 3.3, 3.1) * fresnel * mix(0.4, 1.0, ao);
    let rim = albedo * pow(1.0 - facing, 3.0) * 0.35;
    let tips = smoothstep(0.05, 0.3, tint.height) * u.relief.w;
    let glow = albedo * tips * 1.4;
    return diffuse + coat + spec + rim + glow;
}

fn tonemap(color: vec3<f32>) -> vec3<f32> {
    if (u.look.y > 0.5) {
        return color / (vec3<f32>(1.0) + color);
    }
    return color;
}

fn backdrop(uv: vec2<f32>) -> vec3<f32> {
    let off = uv - vec2<f32>(0.5, 0.55);
    let fall = clamp(1.0 - dot(off, off) * 1.6, 0.0, 1.0);
    return FIELD * (0.75 + 0.6 * fall);
}

fn pixel_world(t: f32) -> f32 {
    // 50 degree vertical field of view: 2 * tan(25 deg) is about 0.932.
    return t * 0.932 / max(u.look.z, 1.0);
}

@fragment
fn fs(input: VertOut) -> @location(0) vec4<f32> {
    let background = backdrop(input.uv);
    if (drop_count() < 1) {
        return vec4<f32>(tonemap(background), 1.0);
    }
    let ndc_xy = vec2<f32>(input.uv.x * 2.0 - 1.0, 1.0 - input.uv.y * 2.0);
    let near = unproject(vec3<f32>(ndc_xy, 0.0));
    let far = unproject(vec3<f32>(ndc_xy, 1.0));
    let dir = normalize(far - near);
    let eye = u.eye.xyz;
    axis = u.poles[3].xyz;
    long = 1.0 + max(u.poles[3].w, 0.0);
    root_long = sqrt(long);
    let span = gather(eye, dir);
    if (hit_count == 0) {
        return vec4<f32>(tonemap(background), 1.0);
    }
    var t = span.x;
    for (var step = 0; step < 280; step = step + 1) {
        if (t > span.y) {
            break;
        }
        let p = eye + dir * t;
        let dist = field(p);
        let pixel = pixel_world(t);
        if (dist < pixel * 0.6) {
            var refined = t;
            for (var sit = 0; sit < 4; sit = sit + 1) {
                refined = refined + field(eye + dir * refined) * 0.5;
            }
            let seated = eye + dir * refined;
            let gap = field(seated);
            let cover = clamp(0.55 - gap / max(pixel, 1e-4), 0.0, 1.0);
            let color = mix(background, shade(seated, dir, pixel), cover);
            return vec4<f32>(tonemap(color), 1.0);
        }
        // Spike flanks are steeper than a true distance, so the march slows
        // in the shell they can reach, by about how steep they can get.
        let steep = 1.0 + u.spikes.x * u.spikes.y * 0.15;
        let stride = select(0.9, 0.9 / steep, dist < u.spikes.x + 0.05);
        // Off the spikes the surface is the plain skin, true to distance.
        let step = max(dist * stride, min(dist * 0.9, spike_gap));
        t = t + max(step, pixel * 0.4);
    }
    return vec4<f32>(tonemap(background), 1.0);
}
