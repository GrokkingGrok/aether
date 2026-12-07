#include <noise>

struct WedgeUniform {
    // 1 / aspect, screen units per pixel, zoom fraction, time.
    frame: vec4<f32>,
    // Anchor x and y, scale, 1 / scale.
    anchor: vec4<f32>,
    // scale*cos(curl), scale*sin(curl), depth_scale*cos(-curl*zoom), depth_scale*sin(-curl*zoom).
    rot_scale: vec4<f32>,
    // soft, 1/(2*soft), 0.5*soft, 1/(2*pixel).
    fold_params: vec4<f32>,
    // (ESCAPE/scale)^2, 1/ln(scale), 1/(width*1.6), 1/glow_width.
    escape_params: vec4<f32>,
    // Palette phase, palette row v-coord, core glow, sparkle.
    color: vec4<f32>,
    // Halo, ripple phase, ripple amount, ripple flash.
    shine: vec4<f32>,
    // wedge (TAU/M), half_wedge (PI/M), upper_nx (-sin(hw)), upper_ny (cos(hw)).
    wedge_geo: vec4<f32>,
    // uv_scale.x, uv_scale.y, uv_offset.x, uv_offset.y.
    wedge_uv: vec4<f32>,
    // apex.x, apex.y, r_fan, margin (in texels).
    fan: vec4<f32>,
    // max_weighted_step, active_ring_count, unused, unused.
    counts: vec4<u32>,
    // Active shockwave rings packed at the front: radius, strength, inv_width, unused.
    rings: array<vec4<f32>, 4>,
    // Per-step precomputed weights: w, w_line, (i - zoom) * 0.07, inv_growth.
    weights: array<vec4<f32>, 32>,
}

@group(0) @binding(0) var<uniform> k: WedgeUniform;
@group(0) @binding(1) var palette_tex: texture_2d<f32>;
@group(0) @binding(2) var palette_sampler: sampler;

const MAX_STEPS: u32 = 32u;
const INV_ESCAPE: f32 = 1.0 / 6.0;
const RING_TRAP: f32 = 0.45;
const FAN_SEGMENTS: f32 = 4.0;

struct WedgeOut {
    @builtin(position) position: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> WedgeOut {
    let tri = index / 3u;
    let corner = index % 3u;
    let apex = k.fan.xy;
    let r_fan = k.fan.z;
    let da = k.wedge_geo.y / FAN_SEGMENTS;
    var wp = apex;
    if (corner == 1u) {
        let a = f32(tri) * da;
        wp = apex + vec2<f32>(cos(a), sin(a)) * r_fan;
    } else if (corner == 2u) {
        let a = f32(tri + 1u) * da;
        wp = apex + vec2<f32>(cos(a), sin(a)) * r_fan;
    }
    let uv = wp * k.wedge_uv.xy + k.wedge_uv.zw;
    var out: WedgeOut;
    out.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    return out;
}

// |x|, rounded within `soft` of zero so the crease can go liquid.
fn soft_abs(x: f32, soft: f32, inv_2soft: f32, half_soft: f32) -> f32 {
    let a = abs(x);
    return select(x * x * inv_2soft + half_soft, a, a >= soft);
}

// Mirrors the plane into the wedge 0 <= y <= x.
fn fold(q: vec2<f32>, soft: f32, inv_2soft: f32, half_soft: f32) -> vec2<f32> {
    let m = vec2<f32>(
        soft_abs(q.x, soft, inv_2soft, half_soft),
        soft_abs(q.y, soft, inv_2soft, half_soft),
    );
    let along = (m.x + m.y) * 0.5;
    let across = soft_abs((m.x - m.y) * 0.5, soft, inv_2soft, half_soft);
    return vec2<f32>(along + across, along - across);
}

fn palette(t: f32) -> vec3<f32> {
    return textureSampleLevel(palette_tex, palette_sampler, vec2<f32>(t, k.color.y), 0.0).rgb;
}

// Reflects border texels outside [0, half_wedge] across both mirror creases so
// bilinear sampling along the wedge seams is seamless.
fn fold_border(p: vec2<f32>) -> vec2<f32> {
    if (p.y >= 0.0 && p.x >= 0.0 && (p.x * k.wedge_geo.z + p.y * k.wedge_geo.w) <= 0.0) {
        return p;
    }
    let r = length(p);
    if (r <= 0.0) {
        return vec2<f32>(0.0, 0.0);
    }
    let wedge = k.wedge_geo.x;
    let angle = abs(atan2(p.y, p.x) - wedge * floor(atan2(p.y, p.x) / wedge + 0.5));
    return r * vec2<f32>(cos(angle), sin(angle));
}

// Shades a point already folded into the fundamental wedge.
fn shade(folded_screen: vec2<f32>) -> vec3<f32> {
    let zoom = k.frame.z;
    let time = k.frame.w;
    let anchor = k.anchor.xy;
    let scale = k.anchor.z;
    let soft = k.fold_params.x;
    let inv_2soft = k.fold_params.y;
    let half_soft = k.fold_params.z;

    var p = folded_screen;
    let radius = length(p);

    // Shockwaves bulge the picture as they pass and light it up.
    var wave = 0.0;
    let ring_count = k.counts.y;
    for (var i = 0u; i < ring_count; i = i + 1u) {
        let ring = k.rings[i];
        let x = (radius - ring.x) * ring.z;
        wave = wave + ring.y * exp(-x * x);
    }
    let wave_clamped = min(wave, 2.0);
    let wave_scale = 1.0 - 0.03 * wave_clamped;
    p = p * wave_scale;

    // Ripple: a fine radial shimmer.
    var crest = 0.0;
    if (k.shine.z > 1e-4 || k.shine.w > 1e-4) {
        crest = sin(radius * wave_scale * 48.0 - k.shine.y);
        p = p * (1.0 + 0.004 * min(k.shine.z, 2.0) * crest);
    }

    // Into the fractal, a fraction of one step deep.
    var q = anchor + vec2<f32>(
        k.rot_scale.z * p.x - k.rot_scale.w * p.y,
        k.rot_scale.w * p.x + k.rot_scale.z * p.y,
    );

    let rsc = k.rot_scale.x;
    let rss = k.rot_scale.y;
    let escape_div_scale_sq = k.escape_params.x;
    let inv_log_scale = k.escape_params.y;
    let inv_width_1_6 = k.escape_params.z;
    let inv_glow_width = k.escape_params.w;

    var line = 0.0;
    var glow = 0.0;
    var mirror_light = 0.0;
    var ring_light = 0.0;
    var total = 0.0;
    var line_hue = 0.0;
    var escaped = false;
    var depth = f32(MAX_STEPS);
    var last = q - anchor;

    // Phase 1: steps with non-zero detail weight.
    let max_w = k.counts.x;
    for (var i = 0u; i < max_w; i = i + 1u) {
        let folded = fold(q, soft, inv_2soft, half_soft);
        let wt = k.weights[i];
        let w = wt.x;
        let w_line = wt.y;
        let d = folded - anchor;
        let dist_sq = dot(d, d);
        let r_folded = sqrt(dist_sq);
        let to_mirror = min(folded.y, (folded.x - folded.y) * 0.70710678);
        let to_ring = abs(r_folded - RING_TRAP);
        if (w_line > 0.0) {
            let near = min(to_mirror, to_ring) * wt.w;
            let t = clamp(near * inv_width_1_6, 0.0, 1.0);
            let hit = w_line * (1.0 - t * t * (3.0 - 2.0 * t));
            if (hit > line) {
                line = hit;
                line_hue = wt.z;
            }
            glow = max(glow, w_line * exp(-near * inv_glow_width));
        }
        if (w > 0.0) {
            mirror_light = mirror_light + w * exp(-to_mirror * 14.0);
            ring_light = ring_light + w * exp(-to_ring * 10.0);
            total = total + w;
        }
        let next_d = vec2<f32>(rsc * d.x - rss * d.y, rss * d.x + rsc * d.y);
        q = anchor + next_d;
        if (dist_sq > escape_div_scale_sq) {
            let reach = r_folded * scale;
            escaped = true;
            depth = f32(i + 1u) - log(reach * INV_ESCAPE) * inv_log_scale - zoom;
            last = next_d;
            break;
        }
    }

    // Phase 2: pure escape tracking once feature weights have faded to zero.
    if (!escaped) {
        for (var i = max_w; i < MAX_STEPS; i = i + 1u) {
            let folded = fold(q, soft, inv_2soft, half_soft);
            let d = folded - anchor;
            let dist_sq = dot(d, d);
            let next_d = vec2<f32>(rsc * d.x - rss * d.y, rss * d.x + rsc * d.y);
            q = anchor + next_d;
            if (dist_sq > escape_div_scale_sq) {
                let reach = sqrt(dist_sq) * scale;
                escaped = true;
                depth = f32(i + 1u) - log(reach * INV_ESCAPE) * inv_log_scale - zoom;
                last = next_d;
                break;
            }
        }
    }

    let inv_total = 1.0 / max(total, 1e-3);
    let mirrors_seen = mirror_light * inv_total;
    let rings_seen = ring_light * inv_total;
    let petal = atan2(last.y, last.x);
    let sheen = k.shine.x * 0.12 * sin(petal * 3.0 + time * 0.7);
    var hue = k.color.x + 0.45 * mirrors_seen + 0.25 * rings_seen + sheen;
    if (escaped) {
        let cap = f32(MAX_STEPS) - 1.0;
        hue = hue + depth * 0.04 * (1.0 - smoothstep(cap - 6.0, cap - 1.0, depth));
    }

    let fade = smoothstep(-1.0, 1.0, total);
    var color = palette(hue) * (0.004 + 0.32 * mirrors_seen * mirrors_seen + 0.22 * rings_seen * rings_seen) * fade;

    let fil_col = palette(hue + 0.33 + line_hue);
    color = color + fil_col * (line * 1.8 + glow * (0.1 + 0.5 * k.shine.x));

    let sparkle = min(k.color.w, 2.0);
    if (sparkle > 1e-4) {
        let cell = floor(p * k.fold_params.w);
        let twinkle = hash21(cell + vec2<f32>(floor(time * 14.0), 0.0));
        let glint = step(0.997 - 0.02 * min(sparkle, 1.5), twinkle) * sparkle;
        color = color + vec3<f32>(1.0, 0.97, 0.92) * glint * smoothstep(0.3, 0.8, line) * 5.0;
        color = color + fil_col * (line + glow) * sparkle * twinkle * 0.5;
    }

    if (wave_clamped > 1e-4) {
        color = color + palette(hue + 0.5) * wave_clamped * 0.25;
    }
    if (k.shine.w > 1e-4 && crest > 0.0) {
        color = color + palette(hue + 0.15) * pow(crest, 12.0) * min(k.shine.w, 2.0) * 0.12;
    }
    if (k.color.z > 1e-4) {
        color = color + palette(k.color.x + 0.6) * k.color.z * exp(-radius * radius * 5.0) * 0.6;
    }
    return color * (0.85 + 0.15 * cos(min(radius * k.frame.x, 1.0) * 1.5));
}

@fragment
fn fs_main(input: WedgeOut) -> @location(0) vec4<f32> {
    let pixel = k.frame.y;
    let margin = k.fan.w;
    let base = input.position.xy - vec2<f32>(margin, margin);
    let a = shade(fold_border((base + vec2<f32>(0.25, 0.25)) * pixel));
    let b = shade(fold_border((base + vec2<f32>(-0.25, -0.25)) * pixel));
    return vec4<f32>((a + b) * 0.5, 1.0);
}
