// SPDX-License-Identifier: GPL-2.0-or-later

//! Screen-space quads for the ferrofluid droplets.
//!
//! Each droplet is one quad. The fragment shader turns the quad into a metaball,
//! and overlapping quads add together into a single surface.

use aether_ferro::Snapshot;

/// Droplets the simulation is allowed to emit. Six vertices each.
pub const MAX_DROPS: usize = 1024;
/// Vertex capacity of the ferrofluid buffer.
pub const MAX_VERTICES: usize = MAX_DROPS * 6;

/// One corner of a droplet quad.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// Clip-space position. Y is up.
    pub clip: [f32; 2],
    /// Quad coordinate. The center is `(0.5, 0.5)`.
    pub uv: [f32; 2],
}

/// The quads for one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// Quad corners. Empty when there is no fluid.
    pub vertices: Vec<Vertex>,
}

/// Builds one quad per droplet. Droplets past [`MAX_DROPS`] are left out.
#[must_use]
pub fn build(snapshot: &Snapshot) -> Mesh {
    let aspect = snapshot.aspect.max(0.2);
    let mut vertices = Vec::with_capacity(snapshot.beads.len().saturating_mul(6).min(MAX_VERTICES));
    for bead in snapshot.beads.iter().take(MAX_DROPS) {
        push_quad(
            &mut vertices,
            bead.position.x / aspect,
            bead.position.y,
            bead.radius / aspect,
            bead.radius,
        );
    }
    Mesh { vertices }
}

fn push_quad(vertices: &mut Vec<Vertex>, x: f32, y: f32, half_x: f32, half_y: f32) {
    let corner = |dx: f32, dy: f32, u: f32, v: f32| Vertex {
        clip: [x + dx * half_x, y + dy * half_y],
        uv: [u, v],
    };
    let left_bottom = corner(-1.0, -1.0, 0.0, 0.0);
    let right_bottom = corner(1.0, -1.0, 1.0, 0.0);
    let right_top = corner(1.0, 1.0, 1.0, 1.0);
    let left_top = corner(-1.0, 1.0, 0.0, 1.0);
    vertices.extend([left_bottom, right_bottom, right_top, left_bottom, right_top, left_top]);
}

#[cfg(test)]
mod tests {
    use super::build;
    use aether_ferro::{Bead, Pole, Snapshot, Vec2};

    #[test]
    fn a_droplet_is_a_screen_quad() {
        let shot = Snapshot {
            beads: vec![Bead { position: Vec2::new(0.0, 1.0), radius: 0.05 }],
            highlight: [1.0, 1.0, 1.0],
            aspect: 16.0 / 9.0,
            pole: Pole::Center,
        };
        let mesh = build(&shot);
        assert_eq!(mesh.vertices.len(), 6);
        let top = mesh.vertices.iter().map(|vertex| vertex.clip[1]).fold(0.0_f32, f32::max);
        assert!((top - 1.05).abs() < 1.0e-4, "{top}");
    }
}
