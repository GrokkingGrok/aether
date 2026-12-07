#include <fullscreen>

struct ResolveUniform {
    // aspect, screen units per pixel, cos(spin), sin(spin).
    screen: vec4<f32>,
    // wedge (TAU/M), 1/wedge, half_wedge (PI/M), unused.
    fold: vec4<f32>,
    // uv_scale.x, uv_scale.y, uv_offset.x, uv_offset.y.
    uv: vec4<f32>,
}

@group(0) @binding(0) var<uniform> r: ResolveUniform;
@group(0) @binding(1) var wedge_tex: texture_2d<f32>;
@group(0) @binding(2) var wedge_sampler: sampler;

@fragment
fn fs_main(input: FullscreenOut) -> @location(0) vec4<f32> {
    let pixel = r.screen.y;
    let height = 2.0 / pixel;
    let size = vec2<f32>(height * r.screen.x, height);
    let screen = vec2<f32>(input.position.x - size.x * 0.5, size.y * 0.5 - input.position.y) * pixel;
    let p = vec2<f32>(
        r.screen.z * screen.x - r.screen.w * screen.y,
        r.screen.w * screen.x + r.screen.z * screen.y,
    );
    let radius = length(p);
    var angle = select(0.0, atan2(p.y, p.x), radius > 0.0);
    angle = angle - r.fold.x * floor(angle * r.fold.y);
    angle = abs(angle - r.fold.z);
    let wedge_p = radius * vec2<f32>(cos(angle), sin(angle));
    let uv = wedge_p * r.uv.xy + r.uv.zw;
    return vec4<f32>(textureSampleLevel(wedge_tex, wedge_sampler, uv, 0.0).rgb, 1.0);
}
