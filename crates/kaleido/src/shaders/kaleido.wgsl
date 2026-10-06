#include <fullscreen>
#include <noise>

struct Kaleido {
    // Aspect, screen units per pixel, zoom fraction, time.
    frame: vec4<f32>,
    // Anchor x and y, scale, world units per screen unit.
    anchor: vec4<f32>,
    // Curl, fold softness, mirror count, spin.
    fold: vec4<f32>,
    // Palette phase, palette row, core glow, sparkle.
    color: vec4<f32>,
    // Halo, ripple phase, ripple amount, ripple flash.
    shine: vec4<f32>,
    // Shockwave rings: radius, strength.
    rings: array<vec4<f32>, 4>,
}

@group(0) @binding(0) var<uniform> k: Kaleido;
@group(0) @binding(1) var palette_tex: texture_2d<f32>;
@group(0) @binding(2) var palette_sampler: sampler;

const TAU: f32 = 6.28318530718;
const MAX_STEPS: i32 = 32;
const DEPTH_FADE: f32 = 0.12;
// Typical size of the fractal's features in world units, for detail fading.
const FEATURE: f32 = 0.08;
const ESCAPE: f32 = 6.0;
const RING_TRAP: f32 = 0.45;

fn rotate(v: vec2<f32>, angle: f32) -> vec2<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec2<f32>(c * v.x - s * v.y, s * v.x + c * v.y);
}

// |x|, rounded within `soft` of zero so the crease can go liquid. It is
// exactly |x| beyond that, which keeps the anchor a fixed point.
fn soft_abs(x: f32, soft: f32) -> f32 {
    let a = abs(x);
    return select(x * x / (2.0 * soft) + soft * 0.5, a, a >= soft);
}

// Mirrors the plane into the wedge 0 <= y <= x.
fn fold(q: vec2<f32>, soft: f32) -> vec2<f32> {
    let m = vec2<f32>(soft_abs(q.x, soft), soft_abs(q.y, soft));
    let along = (m.x + m.y) * 0.5;
    let across = soft_abs((m.x - m.y) * 0.5, soft);
    return vec2<f32>(along + across, along - across);
}

fn palette(t: f32) -> vec3<f32> {
    let row = (k.color.y + 0.5) / f32(textureDimensions(palette_tex).y);
    return textureSampleLevel(palette_tex, palette_sampler, vec2<f32>(t, row), 0.0).rgb;
}

// The color at screen point `screen`, where the screen is 2 units tall.
fn shade(screen: vec2<f32>) -> vec3<f32> {
    let aspect = k.frame.x;
    let pixel = k.frame.y;
    let zoom = k.frame.z;
    let time = k.frame.w;
    let anchor = k.anchor.xy;
    let scale = k.anchor.z;
    let curl = k.fold.x;
    let soft = k.fold.y;
    let mirrors = k.fold.z;

    var p = screen;
    let radius = length(p);

    // Shockwaves bulge the picture as they pass and light it up.
    var wave = 0.0;
    for (var i = 0; i < 4; i = i + 1) {
        let ring = k.rings[i];
        let x = (radius - ring.x) / (0.04 + 0.06 * ring.x);
        wave = wave + ring.y * exp(-x * x);
    }
    p = p * (1.0 - 0.03 * min(wave, 2.0));

    // Ripple: a fine radial shimmer.
    let crest = sin(length(p) * 48.0 - k.shine.y);
    p = p * (1.0 + 0.004 * min(k.shine.z, 2.0) * crest);

    // The screen kaleidoscope.
    p = rotate(p, k.fold.w);
    let wedge = TAU / mirrors;
    var angle = atan2(p.y, p.x);
    angle = angle - wedge * floor(angle / wedge);
    angle = abs(angle - wedge * 0.5);
    p = length(p) * vec2<f32>(cos(angle), sin(angle));

    // Into the fractal, a fraction of one step deep.
    let depth_scale = k.anchor.w * pow(scale, -zoom);
    var q = anchor + rotate(p, -curl * zoom) * depth_scale;

    // Every quantity below weighs step i by depth(i - zoom). One more step
    // and one whole zoom level then cancel exactly, so the loop is seamless.
    let width = pixel * (1.0 + 0.5 * k.shine.x);
    let glow_width = pixel * (4.0 + 10.0 * k.shine.x);
    var growth = depth_scale;
    var line = 0.0;
    var glow = 0.0;
    var mirror_light = 0.0;
    var ring_light = 0.0;
    var total = 0.0;
    var line_hue = 0.0;
    var escaped = false;
    var depth = f32(MAX_STEPS);
    var last = q - anchor;
    for (var i = 0; i < MAX_STEPS; i = i + 1) {
        let folded = fold(q, soft);
        let x = f32(i) - zoom;
        // Detail finer than a few pixels only turns to gray mush; fade it.
        let feature = FEATURE / (growth * pixel);
        let w = smoothstep(-1.0, 0.0, x) * exp(-DEPTH_FADE * max(x, 0.0)) * smoothstep(1.5, 6.0, feature);
        let w_line = w * smoothstep(5.0, 18.0, feature);
        let to_mirror = min(folded.y, (folded.x - folded.y) * 0.70710678);
        let to_ring = abs(length(folded - anchor) - RING_TRAP);
        // Distances in screen units: one pixel wide at every depth.
        let near = min(to_mirror, to_ring) / growth;
        let hit = w_line * (1.0 - smoothstep(0.0, width * 1.6, near));
        if (hit > line) {
            line = hit;
            line_hue = x * 0.07;
        }
        glow = max(glow, w_line * exp(-near / glow_width));
        mirror_light = mirror_light + w * exp(-to_mirror * 14.0);
        ring_light = ring_light + w * exp(-to_ring * 10.0);
        total = total + w;
        q = anchor + scale * rotate(folded - anchor, curl);
        growth = growth * scale;
        let reach = length(q - anchor);
        if (reach > ESCAPE) {
            escaped = true;
            depth = f32(i + 1) - log(reach / ESCAPE) / log(scale) - zoom;
            last = q - anchor;
            break;
        }
    }

    let mirrors_seen = mirror_light / max(total, 1e-3);
    let rings_seen = ring_light / max(total, 1e-3);
    let petal = atan2(last.y, last.x);
    let sheen = k.shine.x * 0.12 * sin(petal * 3.0 + time * 0.7);
    var hue = k.color.x + 0.45 * mirrors_seen + 0.25 * rings_seen + sheen;
    if (escaped) {
        // Fades out before the step cap so escaping one step later is seamless.
        let cap = f32(MAX_STEPS) - 1.0;
        hue = hue + depth * 0.04 * (1.0 - smoothstep(cap - 6.0, cap - 1.0, depth));
    }

    // The ground: soft color pooled where the orbit lingered near the folds.
    let fade = smoothstep(-1.0, 1.0, total);
    var color = palette(hue) * (0.004 + 0.32 * mirrors_seen * mirrors_seen + 0.22 * rings_seen * rings_seen) * fade;

    // Filaments: every fold mirror and ring, fading with depth.
    color = color + palette(hue + 0.33 + line_hue) * (line * 1.8 + glow * (0.1 + 0.5 * k.shine.x));

    // Sparkle: glints that ride the filaments.
    let cell = floor(p / (pixel * 2.0));
    let twinkle = hash21(cell + vec2<f32>(floor(time * 14.0), 0.0));
    let sparkle = min(k.color.w, 2.0);
    let glint = step(0.997 - 0.02 * min(sparkle, 1.5), twinkle) * sparkle;
    color = color + vec3<f32>(1.0, 0.97, 0.92) * glint * smoothstep(0.3, 0.8, line) * 5.0;
    // Between glints, the filaments shimmer.
    color = color + palette(hue + 0.33 + line_hue) * (line + glow) * sparkle * twinkle * 0.5;

    // Light from the music.
    color = color + palette(hue + 0.5) * min(wave, 2.0) * 0.25;
    color = color + palette(hue + 0.15) * pow(max(crest, 0.0), 12.0) * min(k.shine.w, 2.0) * 0.12;
    color = color + palette(k.color.x + 0.6) * k.color.z * exp(-radius * radius * 5.0) * 0.6;
    return color * (0.85 + 0.15 * cos(min(radius / aspect, 1.0) * 1.5));
}

@fragment
fn fs_main(input: FullscreenOut) -> @location(0) vec4<f32> {
    let pixel = k.frame.y;
    let height = 2.0 / pixel;
    let size = vec2<f32>(height * k.frame.x, height);
    let centered = vec2<f32>(input.position.x - size.x * 0.5, size.y * 0.5 - input.position.y);
    // A rotated grid: four samples that never line up with the folds.
    var color = shade((centered + vec2<f32>(0.125, 0.375)) * pixel);
    color = color + shade((centered + vec2<f32>(-0.375, 0.125)) * pixel);
    color = color + shade((centered + vec2<f32>(-0.125, -0.375)) * pixel);
    color = color + shade((centered + vec2<f32>(0.375, -0.125)) * pixel);
    return vec4<f32>(color * 0.25, 1.0);
}
