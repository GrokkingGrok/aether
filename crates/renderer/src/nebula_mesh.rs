// SPDX-License-Identifier: GPL-2.0-or-later

//! Camera-facing quads for one frame of nebula gas and ejections.

use aether_nebula::{Puff, Snapshot, Vec3};

/// Upper bound on the puff vertex buffer.
pub(crate) const MAX_VERTICES: usize = 4096;

/// One puff corner.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Vertex {
    position: [f32; 3],
    color: [f32; 3],
    uv: [f32; 2],
}

/// Additive puff triangles.
pub(crate) struct Mesh {
    /// Interleaved triangle list.
    pub vertices: Vec<Vertex>,
}

/// Builds a soft quad for each living puff.
#[must_use]
pub(crate) fn build(snapshot: &Snapshot) -> Mesh {
    let mut vertices = Vec::new();
    for puff in &snapshot.puffs {
        push_puff(&mut vertices, puff, snapshot.eye);
    }
    Mesh { vertices }
}

fn push_puff(out: &mut Vec<Vertex>, puff: &Puff, eye: Vec3) {
    let life = puff.life.clamp(0.0, 1.0);
    let gain = if puff.gas { 0.85 + life * 0.9 } else { 1.5 + life * 1.6 };
    let size = puff.size * (0.55 + 0.45 * life);
    let (right, up) = sprite_axes(puff.position, eye);
    let right = right.scale(size);
    let up = up.scale(size);
    let color = scale_color(puff.color, gain);
    let position = puff.position;
    push_quad(
        out,
        [
            vertex(position.sub(right).sub(up), color, [-1.0, -1.0]),
            vertex(position.add(right).sub(up), color, [1.0, -1.0]),
            vertex(position.sub(right).add(up), color, [-1.0, 1.0]),
            vertex(position.add(right).add(up), color, [1.0, 1.0]),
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

fn scale_color(color: [f32; 3], factor: f32) -> [f32; 3] {
    [color[0] * factor, color[1] * factor, color[2] * factor]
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

#[cfg(test)]
mod tests {
    use super::build;
    use aether_nebula::{Puff, Shape, Snapshot, Vec3};

    fn still(puffs: Vec<Puff>) -> Snapshot {
        Snapshot { shape: Shape::default(), puffs, eye: Vec3::new(0.0, 0.0, 4.2) }
    }

    #[test]
    fn a_puff_is_a_camera_facing_quad() {
        assert!(build(&still(Vec::new())).vertices.is_empty());
        let puff = Puff {
            position: Vec3::new(0.2, 0.0, 0.0),
            life: 1.0,
            gas: true,
            size: 0.1,
            color: [1.0, 1.0, 1.0],
        };
        assert_eq!(build(&still(vec![puff])).vertices.len(), 6);
    }
}
