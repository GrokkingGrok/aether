#include <fullscreen>

struct Step {
    texel: vec4<f32>,
}

@group(0) @binding(0) var<uniform> step: Step;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var source_sampler: sampler;

fn tap(uv: vec2<f32>, dx: f32, dy: f32) -> vec3<f32> {
    return textureSampleLevel(source, source_sampler, uv + step.texel.xy * vec2<f32>(dx, dy), 0.0).rgb;
}

@fragment
fn fs_main(input: FullscreenOut) -> @location(0) vec4<f32> {
    let uv = input.uv;
    var sum = tap(uv, 0.0, 0.0) * 4.0;
    sum = sum + (tap(uv, -1.0, 0.0) + tap(uv, 1.0, 0.0) + tap(uv, 0.0, -1.0) + tap(uv, 0.0, 1.0)) * 2.0;
    sum = sum + tap(uv, -1.0, -1.0) + tap(uv, 1.0, -1.0) + tap(uv, -1.0, 1.0) + tap(uv, 1.0, 1.0);
    return vec4<f32>(sum / 16.0, 1.0);
}
