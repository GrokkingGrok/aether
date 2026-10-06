#include <fullscreen>

struct Mix {
    amount: vec4<f32>,
}

@group(0) @binding(0) var<uniform> mix_by: Mix;
@group(0) @binding(1) var fading: texture_2d<f32>;
@group(0) @binding(2) var fading_sampler: sampler;

// Draws the fading effect over the current one. Alpha is how much is left.
@fragment
fn fs_main(input: FullscreenOut) -> @location(0) vec4<f32> {
    let color = textureSampleLevel(fading, fading_sampler, input.uv, 0.0).rgb;
    let left = mix_by.amount.x;
    return vec4<f32>(color, left * left * (3.0 - 2.0 * left));
}
