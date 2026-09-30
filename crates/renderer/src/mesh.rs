// SPDX-License-Identifier: GPL-2.0-or-later

//! Triangle lists for one frame of the quantum string.

use aether_string::{Sample, Snapshot, Vec3};

/// Upper bound on the vertex buffer, shared with the draw pass.
pub(crate) const MAX_VERTICES: usize = 16_384;

/// A gap wider than this opens a hole. Below it, the lips only crack apart.
const HOLE_GAP: f32 = 0.02;

const RIBBON_HALF: f32 = 0.03;
const RING_SEGMENTS: usize = 48;

/// One ribbon, bridge, ring, or sprite corner.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Vertex {
    position: [f32; 3],
    color: [f32; 3],
    uv: [f32; 2],
}

/// Opaque vertices come first. The rest are additive.
pub(crate) struct Mesh {
    /// Interleaved triangle list.
    pub vertices: Vec<Vertex>,
    /// How many leading vertices are the opaque ribbon.
    pub opaque_count: u32,
}

/// What the GPU pass needs besides the panel.
pub(crate) struct Scene<'a> {
    /// Built from the current snapshot.
    pub mesh: &'a Mesh,
    /// Camera eye. The lens looks at the origin.
    pub eye: Vec3,
    /// Bloom multiplier. `1` is nominal.
    pub glow: f32,
}

/// Builds the ribbon, then bridges, shockwaves, and particles.
#[must_use]
pub(crate) fn build(snapshot: &Snapshot) -> Mesh {
    let mut vertices = Vec::new();
    push_ribbon(&mut vertices, snapshot);
    let opaque_count = u32::try_from(vertices.len()).unwrap_or(0);
    push_bridges(&mut vertices, snapshot);
    push_waves(&mut vertices, snapshot);
    push_particles(&mut vertices, snapshot);
    Mesh { vertices, opaque_count }
}

fn push_ribbon(out: &mut Vec<Vertex>, snapshot: &Snapshot) {
    let count = snapshot.samples.len();
    if count < 2 {
        return;
    }
    let hole = snapshot.gap > HOLE_GAP;
    let broken = broken_segment(snapshot.break_at, count);
    for index in 0..count {
        if hole && index == broken {
            continue;
        }
        let next = (index + 1) % count;
        let along = len_f32(count);
        push_span(
            out,
            &Span {
                from: &snapshot.samples[index],
                to: &snapshot.samples[next],
                color_from: sample_color(snapshot, index),
                color_to: sample_color(snapshot, next),
                half: RIBBON_HALF,
                along_from: len_f32(index) / along,
                along_to: len_f32(next) / along,
            },
        );
    }
}

struct Span<'a> {
    from: &'a Sample,
    to: &'a Sample,
    color_from: [f32; 3],
    color_to: [f32; 3],
    half: f32,
    along_from: f32,
    along_to: f32,
}

fn push_span(out: &mut Vec<Vertex>, span: &Span<'_>) {
    let (left_from, right_from) = edges(span.from, span.half);
    let (left_to, right_to) = edges(span.to, span.half);
    push_quad(
        out,
        [
            vertex(left_from, span.color_from, [0.0, span.along_from]),
            vertex(right_from, span.color_from, [1.0, span.along_from]),
            vertex(left_to, span.color_to, [0.0, span.along_to]),
            vertex(right_to, span.color_to, [1.0, span.along_to]),
        ],
    );
}

fn push_bridges(out: &mut Vec<Vertex>, snapshot: &Snapshot) {
    for bridge in &snapshot.bridges {
        let Some(from) = snapshot.samples.get(usize::try_from(bridge.a).unwrap_or(0)) else {
            continue;
        };
        let Some(to) = snapshot.samples.get(usize::try_from(bridge.b).unwrap_or(0)) else {
            continue;
        };
        let alpha = bridge.strength.clamp(0.0, 1.0);
        let color = scale_color(snapshot.color, 1.4);
        push_span(
            out,
            &Span {
                from,
                to,
                color_from: color,
                color_to: color,
                half: 0.012 * alpha.max(0.15),
                along_from: alpha,
                along_to: alpha,
            },
        );
    }
}

fn push_waves(out: &mut Vec<Vertex>, snapshot: &Snapshot) {
    for wave in &snapshot.waves {
        let tint = if wave.high { [0.75, 0.95, 1.0] } else { [1.0, 0.72, 0.35] };
        push_ring(out, wave.radius, wave.width, scale_color(tint, wave.brightness.max(0.0)));
    }
}

fn push_ring(out: &mut Vec<Vertex>, radius: f32, width: f32, color: [f32; 3]) {
    let inner = (radius - width).max(0.0);
    let outer = radius + width;
    for index in 0..RING_SEGMENTS {
        let start = arc(index);
        let end = arc(index + 1);
        push_quad(
            out,
            [
                vertex(ring_point(inner, start), color, [0.0, 1.0]),
                vertex(ring_point(outer, start), color, [1.0, 1.0]),
                vertex(ring_point(inner, end), color, [0.0, 1.0]),
                vertex(ring_point(outer, end), color, [1.0, 1.0]),
            ],
        );
    }
}

fn push_particles(out: &mut Vec<Vertex>, snapshot: &Snapshot) {
    for particle in &snapshot.particles {
        let (size, color) =
            if particle.spark { (0.012, [1.5, 1.65, 1.8]) } else { (0.032, [1.15, 0.48, 0.12]) };
        push_sprite(out, particle.position, snapshot.eye, size, color, particle.life);
    }
}

fn push_sprite(
    out: &mut Vec<Vertex>,
    position: Vec3,
    eye: Vec3,
    size: f32,
    color: [f32; 3],
    life: f32,
) {
    let (right, up) = sprite_axes(position, eye);
    let right = right.scale(size);
    let up = up.scale(size);
    let alpha = life.clamp(0.0, 1.0);
    push_quad(
        out,
        [
            vertex(position.sub(right).sub(up), color, [0.0, alpha]),
            vertex(position.add(right).sub(up), color, [1.0, alpha]),
            vertex(position.sub(right).add(up), color, [0.0, alpha]),
            vertex(position.add(right).add(up), color, [1.0, alpha]),
        ],
    );
}

fn sprite_axes(position: Vec3, eye: Vec3) -> (Vec3, Vec3) {
    let to_eye = eye.sub(position);
    let mut right = Vec3::new(0.0, 1.0, 0.0).cross(to_eye).normalize_or_zero();
    if right.length() < 1.0e-4 {
        right = Vec3::new(1.0, 0.0, 0.0);
    }
    let up = to_eye.normalize_or_zero().cross(right);
    let up = if up.length() < 1.0e-4 { Vec3::new(0.0, 1.0, 0.0) } else { up.normalize_or_zero() };
    (right, up)
}

fn edges(sample: &Sample, half: f32) -> (Vec3, Vec3) {
    let wide = sample.binormal.rotate_around(sample.tangent, sample.twist).scale(half);
    (sample.position.add(wide), sample.position.sub(wide))
}

fn sample_color(snapshot: &Snapshot, index: usize) -> [f32; 3] {
    let count = snapshot.samples.len().max(1);
    let along = len_f32(index) / len_f32(count);
    let falloff = 1.0 - (loop_distance(along, snapshot.pulse_at) / 0.045).min(1.0);
    let boost = snapshot.pulse * falloff * falloff;
    [snapshot.color[0] + boost, snapshot.color[1] + boost, snapshot.color[2] + boost]
}

fn broken_segment(break_at: f32, count: usize) -> usize {
    floor_index(break_at.clamp(0.0, 0.999_999) * len_f32(count)).min(count.saturating_sub(1))
}

fn arc(index: usize) -> f32 {
    len_f32(index) / len_f32(RING_SEGMENTS) * std::f32::consts::TAU
}

fn ring_point(radius: f32, angle: f32) -> Vec3 {
    Vec3::new(angle.cos() * radius, 0.0, angle.sin() * radius)
}

fn scale_color(color: [f32; 3], factor: f32) -> [f32; 3] {
    [color[0] * factor, color[1] * factor, color[2] * factor]
}

fn loop_distance(from: f32, to: f32) -> f32 {
    let delta = (from - to).abs();
    delta.min(1.0 - delta)
}

fn vertex(position: Vec3, color: [f32; 3], uv: [f32; 2]) -> Vertex {
    Vertex { position: [position.x, position.y, position.z], color, uv }
}

fn push_quad(out: &mut Vec<Vertex>, corners: [Vertex; 4]) {
    push_tri(out, corners[0], corners[1], corners[2]);
    push_tri(out, corners[1], corners[3], corners[2]);
}

fn push_tri(out: &mut Vec<Vertex>, a: Vertex, b: Vertex, c: Vertex) {
    if out.len() + 3 <= MAX_VERTICES {
        out.extend([a, b, c]);
    }
}

/// `value` is a vertex or sample count below `2^24`, so it is an exact `f32`.
#[allow(clippy::cast_precision_loss)]
fn len_f32(value: usize) -> f32 {
    value as f32
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn floor_index(value: f32) -> usize {
    if value.is_finite() && value > 0.0 { value as usize } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::build;
    use aether_analysis::FeatureFrame;
    use aether_string::{Look, StringSim};

    #[test]
    fn a_wide_gap_omits_the_broken_segment() {
        let sim = StringSim::new();
        let closed = build(&sim.snapshot()).opaque_count;
        let mut opened_sim = StringSim::new();
        let mut hit = FeatureFrame::default();
        hit.onset.bass = 1.0;
        opened_sim.step(&hit, Look::default(), 1.0 / 60.0);
        let opened = opened_sim.snapshot();
        assert!(opened.gap > 0.02, "{}", opened.gap);
        assert!(build(&opened).opaque_count < closed);
    }
}
