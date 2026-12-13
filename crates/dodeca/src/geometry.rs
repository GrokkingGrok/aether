// SPDX-License-Identifier: GPL-2.0-or-later

//! The spherical 120-cell, represented by one copy of each edge on S³/I*.

use std::f32::consts::{PI, TAU};

use glam::{Quat, Vec3};

/// Distance between adjacent cell centers on the unit three-sphere.
pub(crate) const STEP: f32 = PI / 5.0;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Geometry {
    // Only 60 representatives: the shader supplies their antipodes.
    pub cells: [[f32; 4]; 60],
    pub edges: [[[f32; 4]; 2]; 10],
    pub portal: [[f32; 4]; 5],
}

fn normals() -> [Vec3; 12] {
    let mut faces = [Vec3::Z; 12];
    for i in 0..5_u8 {
        let (s, c) = (f32::from(i) * TAU / 5.0).sin_cos();
        faces[usize::from(i) + 1] = Vec3::new(2.0 * c, 2.0 * s, 1.0).normalize();
    }
    for i in 0..6 {
        faces[i + 6] = -faces[i];
    }
    faces
}

// Left multiplication by cos(π/5) + n sin(π/5) translates along n
// and twists the perpendicular plane by π/5. Quat takes the SO(3)
// angle, twice the S³ distance. Close the generators modulo ±1.
fn representatives(faces: &[Vec3; 12]) -> Vec<Quat> {
    let generators = faces.map(|n| Quat::from_axis_angle(n, 2.0 * STEP));
    let mut cells = vec![Quat::IDENTITY];
    let mut i = 0;
    while i < cells.len() {
        for g in generators {
            let next = (cells[i] * g).normalize();
            if !cells.iter().any(|q| q.dot(next).abs() > 0.99999) {
                cells.push(next);
            }
        }
        i += 1;
    }
    cells
}

fn corners(faces: &[Vec3; 12]) -> Vec<Quat> {
    // In the chart p = xyz/w the bisector of 1 and its neighbor is
    // n·p = tan(π/10). Intersect the three planes at each vertex.
    let mut vertices = Vec::with_capacity(20);
    for (i, &a) in faces.iter().enumerate() {
        for (j, &b) in faces.iter().enumerate().skip(i + 1) {
            for &c in &faces[j + 1..] {
                if a.dot(b) > 0.0 && a.dot(c) > 0.0 && b.dot(c) > 0.0 {
                    let axis = a + b + c;
                    let p = axis * ((STEP * 0.5).tan() / a.dot(axis));
                    vertices.push(Quat::from_xyzw(p.x, p.y, p.z, 1.0).normalize());
                }
            }
        }
    }
    vertices
}

impl Geometry {
    pub(crate) fn new() -> Self {
        let faces = normals();
        let mut cells = representatives(&faces);
        // The five images on the flight axis carry the close-up E/B
        // strands. This subset is preserved by a one-cell camera step.
        cells.sort_by_key(|q| q.x * q.x + q.y * q.y > 0.01);
        let vertices = corners(&faces);
        let nearest = vertices[1..].iter().map(|&b| vertices[0].dot(b)).fold(-1.0, f32::max);
        let mut edges = Vec::new();
        let mut centers: Vec<Quat> = Vec::new();
        for (i, &a) in vertices.iter().enumerate() {
            for &b in &vertices[i + 1..] {
                if a.dot(b) < nearest - 1e-5 {
                    continue;
                }
                // Three cells share each edge. Keep just one lift so its
                // brightness and moving highlights don't get tripled.
                let mid = (a + b).normalize();
                if centers.iter().any(|m| {
                    let delta = mid * m.conjugate();
                    cells.iter().any(|q| q.dot(delta).abs() > 0.99999)
                }) {
                    continue;
                }
                centers.push(mid);
                edges.push([a.to_array(), b.to_array()]);
            }
        }
        let mut portal: Vec<_> = vertices
            .into_iter()
            .filter(|v| (v.z - v.w * (STEP * 0.5).tan()).abs() < 1e-5)
            .collect();
        portal.sort_by(|a, b| a.y.atan2(a.x).total_cmp(&b.y.atan2(b.x)));
        let cells: [Quat; 60] = cells.try_into().expect("60 rotations");
        let portal: [Quat; 5] = portal.try_into().expect("pentagonal face");
        Self {
            cells: cells.map(|q| q.to_array()),
            edges: edges.try_into().expect("10 edge orbits"),
            portal: portal.map(|q| q.to_array()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_each_face_pairs_its_five_corners_with_a_36_degree_twist() {
        let faces = normals();
        let vertices = corners(&faces);
        assert_eq!(vertices.len(), 20);
        for n in faces {
            let mut count = 0;
            let crossing = Quat::from_axis_angle(n, -2.0 * STEP);
            for &p in &vertices {
                let v = p.xyz();
                if (n.dot(v) - p.w * (STEP * 0.5).tan()).abs() > 1e-5 {
                    continue;
                }
                count += 1;
                let other = crossing * p;
                assert!(vertices.iter().any(|q| q.dot(other) > 0.99999));
                assert!((n.dot(other.xyz()) + n.dot(v)).abs() < 1e-5);
                let transverse = v - n * n.dot(v);
                let twisted = other.xyz() - n * n.dot(other.xyz());
                assert!((transverse.angle_between(twisted) - STEP).abs() < 1e-5);
            }
            assert_eq!(count, 5);
        }
    }

    #[test]
    fn the_lift_has_1200_distinct_edges_and_four_meet_at_each_vertex() {
        let mesh = Geometry::new();
        let mut midpoints: Vec<Quat> = Vec::new();
        let mut vertices: Vec<(Quat, usize)> = Vec::new();
        for cell in mesh.cells.map(Quat::from_array) {
            for g in [cell, -cell] {
                for edge in mesh.edges {
                    let [a, b] = edge.map(|p| g * Quat::from_array(p));
                    let mid = (a + b).normalize();
                    assert!(midpoints.iter().all(|q| q.dot(mid) < 0.99999));
                    midpoints.push(mid);
                    for v in [a, b] {
                        if let Some((_, count)) =
                            vertices.iter_mut().find(|(q, _)| q.dot(v) > 0.99999)
                        {
                            *count += 1;
                        } else {
                            vertices.push((v, 1));
                        }
                    }
                }
            }
        }
        assert_eq!(midpoints.len(), 1200);
        assert_eq!(vertices.len(), 600);
        assert!(vertices.iter().all(|(_, count)| *count == 4));
    }
}
