#include <fullscreen>
#include <color>

struct Step {
    texel: vec4<f32>,
}

@group(0) @binding(0) var<uniform> step: Step;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var source_sampler: sampler;

fn tap(uv: vec2<f32>, dx: f32, dy: f32) -> vec3<f32> {
    return textureSampleLevel(source, source_sampler, uv + step.texel.xy * vec2<f32>(dx, dy), 0.0).rgb;
}

// Weighting by inverse brightness keeps one hot pixel from flickering.
fn karis(color: vec3<f32>) -> f32 {
    return 1.0 / (1.0 + luminance(color));
}

fn group(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>, d: vec3<f32>, first: bool) -> vec4<f32> {
    let mean = (a + b + c + d) * 0.25;
    if (first) {
        let w = karis(mean);
        return vec4<f32>(mean * w, w);
    }
    return vec4<f32>(mean, 1.0);
}

@fragment
fn fs_main(input: FullscreenOut) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let first = step.texel.z > 0.5;
    let a = tap(uv, -2.0, -2.0);
    let b = tap(uv, 0.0, -2.0);
    let c = tap(uv, 2.0, -2.0);
    let d = tap(uv, -2.0, 0.0);
    let e = tap(uv, 0.0, 0.0);
    let f = tap(uv, 2.0, 0.0);
    let g = tap(uv, -2.0, 2.0);
    let h = tap(uv, 0.0, 2.0);
    let i = tap(uv, 2.0, 2.0);
    let j = tap(uv, -1.0, -1.0);
    let k = tap(uv, 1.0, -1.0);
    let l = tap(uv, -1.0, 1.0);
    let m = tap(uv, 1.0, 1.0);
    var sum = group(j, k, l, m, first) * 0.5;
    sum = sum + group(a, b, d, e, first) * 0.125;
    sum = sum + group(b, c, e, f, first) * 0.125;
    sum = sum + group(d, e, g, h, first) * 0.125;
    sum = sum + group(e, f, h, i, first) * 0.125;
    return vec4<f32>(sum.rgb / max(sum.a, 1e-4), 1.0);
}
