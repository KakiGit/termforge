//! Low-poly procedural mesh primitives with vertex colors.

use std::f32::consts::{PI, TAU};

use super::framebuffer::Rgb;
use super::math::{Mat4, Vec3};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

impl Vertex {
    pub fn new(position: Vec3, normal: Vec3, color: Rgb) -> Self {
        Self {
            position: [position.x, position.y, position.z],
            normal: [normal.x, normal.y, normal.z],
            color: [
                f32::from(color.r) / 255.0,
                f32::from(color.g) / 255.0,
                f32::from(color.b) / 255.0,
                1.0,
            ],
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn merge(&mut self, other: &Mesh) {
        let offset = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices
            .extend(other.indices.iter().map(|index| index + offset));
    }

    pub fn with(mut self, other: Mesh) -> Self {
        self.merge(&other);
        self
    }

    /// Transform positions and normals by a matrix (rotation/scale/translation).
    pub fn transform(&mut self, matrix: &Mat4) {
        for vertex in &mut self.vertices {
            let p = Vec3::new(vertex.position[0], vertex.position[1], vertex.position[2]);
            let transformed = *matrix * p;
            vertex.position = [transformed.x, transformed.y, transformed.z];
            let n = Vec3::new(vertex.normal[0], vertex.normal[1], vertex.normal[2]);
            let transformed_normal = matrix.transform_direction(n).normalize();
            vertex.normal = [
                transformed_normal.x,
                transformed_normal.y,
                transformed_normal.z,
            ];
        }
    }

    pub fn translated(mut self, x: f32, y: f32, z: f32) -> Self {
        self.transform(&Mat4::translation(x, y, z));
        self
    }

    pub fn rotated(mut self, matrix: Mat4) -> Self {
        self.transform(&matrix);
        self
    }

    pub fn sphere(center: Vec3, radii: Vec3, color: Rgb, segments: u32, rings: u32) -> Self {
        let segments = segments.max(3);
        let rings = rings.max(2);
        let mut mesh = Self::new();
        for ring in 0..=rings {
            let v = ring as f32 / rings as f32;
            let phi = -PI / 2.0 + v * PI;
            let y = phi.sin();
            let r = phi.cos();
            for segment in 0..=segments {
                let u = segment as f32 / segments as f32;
                let theta = u * TAU;
                let unit = Vec3::new(r * theta.cos(), y, r * theta.sin());
                let position =
                    center + Vec3::new(unit.x * radii.x, unit.y * radii.y, unit.z * radii.z);
                let normal = Vec3::new(
                    unit.x / radii.x.max(1e-4),
                    unit.y / radii.y.max(1e-4),
                    unit.z / radii.z.max(1e-4),
                )
                .normalize();
                mesh.vertices.push(Vertex::new(position, normal, color));
            }
        }
        let stride = segments + 1;
        for ring in 0..rings {
            for segment in 0..segments {
                let a = ring * stride + segment;
                let b = a + stride;
                mesh.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
        }
        mesh
    }

    pub fn cube(center: Vec3, half: Vec3, color: Rgb) -> Self {
        let mut mesh = Self::new();
        let faces: [([f32; 3], [Vec3; 4]); 6] = [
            (
                [0.0, 0.0, 1.0],
                [
                    Vec3::new(-1.0, -1.0, 1.0),
                    Vec3::new(1.0, -1.0, 1.0),
                    Vec3::new(1.0, 1.0, 1.0),
                    Vec3::new(-1.0, 1.0, 1.0),
                ],
            ),
            (
                [0.0, 0.0, -1.0],
                [
                    Vec3::new(1.0, -1.0, -1.0),
                    Vec3::new(-1.0, -1.0, -1.0),
                    Vec3::new(-1.0, 1.0, -1.0),
                    Vec3::new(1.0, 1.0, -1.0),
                ],
            ),
            (
                [1.0, 0.0, 0.0],
                [
                    Vec3::new(1.0, -1.0, 1.0),
                    Vec3::new(1.0, -1.0, -1.0),
                    Vec3::new(1.0, 1.0, -1.0),
                    Vec3::new(1.0, 1.0, 1.0),
                ],
            ),
            (
                [-1.0, 0.0, 0.0],
                [
                    Vec3::new(-1.0, -1.0, -1.0),
                    Vec3::new(-1.0, -1.0, 1.0),
                    Vec3::new(-1.0, 1.0, 1.0),
                    Vec3::new(-1.0, 1.0, -1.0),
                ],
            ),
            (
                [0.0, 1.0, 0.0],
                [
                    Vec3::new(-1.0, 1.0, 1.0),
                    Vec3::new(1.0, 1.0, 1.0),
                    Vec3::new(1.0, 1.0, -1.0),
                    Vec3::new(-1.0, 1.0, -1.0),
                ],
            ),
            (
                [0.0, -1.0, 0.0],
                [
                    Vec3::new(-1.0, -1.0, -1.0),
                    Vec3::new(1.0, -1.0, -1.0),
                    Vec3::new(1.0, -1.0, 1.0),
                    Vec3::new(-1.0, -1.0, 1.0),
                ],
            ),
        ];
        for (normal, corners) in faces {
            let base = mesh.vertices.len() as u32;
            let normal = Vec3::new(normal[0], normal[1], normal[2]);
            for corner in corners {
                let position =
                    center + Vec3::new(corner.x * half.x, corner.y * half.y, corner.z * half.z);
                mesh.vertices.push(Vertex::new(position, normal, color));
            }
            mesh.indices
                .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        mesh
    }

    pub fn cylinder(center: Vec3, radius: f32, height: f32, color: Rgb, segments: u32) -> Self {
        let segments = segments.max(3);
        let mut mesh = Self::new();
        let top_y = center.y + height / 2.0;
        let bottom_y = center.y - height / 2.0;
        for segment in 0..=segments {
            let theta = segment as f32 / segments as f32 * TAU;
            let n = Vec3::new(theta.cos(), 0.0, theta.sin());
            let x = center.x + n.x * radius;
            let z = center.z + n.z * radius;
            mesh.vertices
                .push(Vertex::new(Vec3::new(x, top_y, z), n, color));
            mesh.vertices
                .push(Vertex::new(Vec3::new(x, bottom_y, z), n, color));
        }
        for segment in 0..segments {
            let base = segment * 2;
            let next = base + 2;
            mesh.indices
                .extend([base, next, base + 1, base + 1, next, next + 1]);
        }
        for (y, normal) in [(top_y, Vec3::UP), (bottom_y, Vec3::new(0.0, -1.0, 0.0))] {
            let center_index = mesh.vertices.len() as u32;
            mesh.vertices
                .push(Vertex::new(Vec3::new(center.x, y, center.z), normal, color));
            let ring_start = mesh.vertices.len() as u32;
            for segment in 0..segments {
                let theta = segment as f32 / segments as f32 * TAU;
                let pos = Vec3::new(
                    center.x + theta.cos() * radius,
                    y,
                    center.z + theta.sin() * radius,
                );
                mesh.vertices.push(Vertex::new(pos, normal, color));
            }
            for segment in 0..segments {
                let a = ring_start + segment;
                let b = ring_start + (segment + 1) % segments;
                if normal.y > 0.0 {
                    mesh.indices.extend([center_index, a, b]);
                } else {
                    mesh.indices.extend([center_index, b, a]);
                }
            }
        }
        mesh
    }

    pub fn cone(base_center: Vec3, radius: f32, height: f32, color: Rgb, segments: u32) -> Self {
        let segments = segments.max(3);
        let mut mesh = Self::new();
        let apex = Vec3::new(base_center.x, base_center.y + height, base_center.z);
        let ring_start = 0u32;
        for segment in 0..segments {
            let theta = segment as f32 / segments as f32 * TAU;
            let n = Vec3::new(theta.cos(), radius / height.max(0.01), theta.sin()).normalize();
            let position = Vec3::new(
                base_center.x + theta.cos() * radius,
                base_center.y,
                base_center.z + theta.sin() * radius,
            );
            mesh.vertices.push(Vertex::new(position, n, color));
        }
        let apex_index = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex::new(apex, Vec3::UP, color));
        for segment in 0..segments {
            let a = ring_start + segment;
            let b = ring_start + (segment + 1) % segments;
            mesh.indices.extend([a, apex_index, b]);
        }
        let base_index = mesh.vertices.len() as u32;
        mesh.vertices
            .push(Vertex::new(base_center, Vec3::new(0.0, -1.0, 0.0), color));
        for segment in 0..segments {
            let theta = segment as f32 / segments as f32 * TAU;
            let position = Vec3::new(
                base_center.x + theta.cos() * radius,
                base_center.y,
                base_center.z + theta.sin() * radius,
            );
            mesh.vertices
                .push(Vertex::new(position, Vec3::new(0.0, -1.0, 0.0), color));
        }
        let cap_start = base_index + 1;
        for segment in 0..segments {
            let a = cap_start + segment;
            let b = cap_start + (segment + 1) % segments;
            mesh.indices.extend([base_index, b, a]);
        }
        mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitives_produce_valid_triangle_meshes() {
        let color = Rgb::new(255, 128, 64);
        for mesh in [
            Mesh::sphere(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), color, 12, 8),
            Mesh::cube(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), color),
            Mesh::cylinder(Vec3::ZERO, 0.5, 1.0, color, 12),
            Mesh::cone(Vec3::ZERO, 0.5, 1.0, color, 12),
        ] {
            assert!(!mesh.is_empty());
            assert_eq!(mesh.indices.len() % 3, 0);
            assert!(
                mesh.indices
                    .iter()
                    .all(|index| (*index as usize) < mesh.vertices.len())
            );
        }
    }

    #[test]
    fn translate_transforms_positions_and_normals_stay_unit() {
        let mut mesh = Mesh::cube(
            Vec3::ZERO,
            Vec3::new(1.0, 1.0, 1.0),
            Rgb::new(255, 255, 255),
        );
        mesh.transform(&Mat4::translation(2.0, 3.0, 4.0));
        assert!(
            mesh.vertices
                .iter()
                .any(|v| (v.position[1] - 4.0).abs() < 1e-5)
        );
        for vertex in &mesh.vertices {
            let n = Vec3::new(vertex.normal[0], vertex.normal[1], vertex.normal[2]);
            assert!((n.length() - 1.0).abs() < 1e-4);
        }
    }
}
