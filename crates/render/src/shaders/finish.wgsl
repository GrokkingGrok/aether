#include <fullscreen>
#include <noise>

struct Finish {
    // Bloom strength, sRGB encode flag, frame counter, unused.
    settings: vec4<f32>,
}

@group(0) @binding(0) var<uniform> finish: Finish;
@group(0) @binding(1) var scene: texture_2d<f32>;
@group(0) @binding(2) var scene_sampler: sampler;
@group(0) @binding(3) var bloom: texture_2d<f32>;
@group(0) @binding(4) var bloom_sampler: sampler;

// AgX by Troy Sobotka, in the fitted form by Benjamin Wrensch.
fn agx_contrast(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
}

fn agx(color: vec3<f32>) -> vec3<f32> {
    let inset = mat3x3<f32>(
        vec3<f32>(0.842479062253094, 0.0423282422610123, 0.0423756549057051),
        vec3<f32>(0.0784335999999992, 0.878468636469772, 0.0784336),
        vec3<f32>(0.0792237451477643, 0.0791661274605434, 0.879142973793104),
    );
    let outset = mat3x3<f32>(
        vec3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
        vec3<f32>(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
        vec3<f32>(-0.0990297440797205, -0.0989611768448433, 1.15107367264116),
    );
    let low = -12.47393;
    let high = 4.026069;
    var v = inset * max(color, vec3<f32>(1e-10));
    v = clamp(log2(v), vec3<f32>(low), vec3<f32>(high));
    v = (v - low) / (high - low);
    v = agx_contrast(v);
    // A little more saturation than the neutral look, as music visuals want.
    let luma = dot(v, vec3<f32>(0.2126, 0.7152, 0.0722));
    v = luma + (v - luma) * 1.2;
    v = outset * v;
    return pow(max(v, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn encode_srgb(linear: vec3<f32>) -> vec3<f32> {
    let low = linear * 12.92;
    let high = 1.055 * pow(linear, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, linear <= vec3<f32>(0.0031308));
}

@fragment
fn fs_main(input: FullscreenOut) -> @location(0) vec4<f32> {
    var hdr = textureSampleLevel(scene, scene_sampler, input.uv, 0.0).rgb;
    if (finish.settings.x > 1e-4) {
        let glow = textureSampleLevel(bloom, bloom_sampler, input.uv, 0.0).rgb;
        hdr = hdr + glow * finish.settings.x;
    }
    var color = clamp(agx(hdr), vec3<f32>(0.0), vec3<f32>(1.0));
    let noise = ign(input.position.xy, finish.settings.z) - 0.5;
    if (finish.settings.y > 0.5) {
        color = encode_srgb(color) + noise / 255.0;
    } else {
        // The output encodes sRGB itself; dither by one step at this brightness.
        let step = max(color * 0.012, vec3<f32>(1.0 / 3300.0));
        color = color + noise * step;
    }
    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
