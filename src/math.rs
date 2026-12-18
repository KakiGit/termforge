//! Minimal 3D math for shell games: vectors, matrices, and an orbit camera.

use std::ops::{Add, Mul, Sub};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub const UP: Self = Self {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Self) -> Self {
        Self {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalize(self) -> Self {
        let length = self.length();
        if length > 1e-6 {
            self * (1.0 / length)
        } else {
            Self::ZERO
        }
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

/// Column-major 4x4 matrix matching OpenGL / GLES conventions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4(pub [f32; 16]);

impl Mat4 {
    pub const fn identity() -> Self {
        Self([
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ])
    }

    pub fn translation(x: f32, y: f32, z: f32) -> Self {
        let mut m = Self::identity();
        m.0[12] = x;
        m.0[13] = y;
        m.0[14] = z;
        m
    }

    pub fn scale(x: f32, y: f32, z: f32) -> Self {
        let mut m = Self::identity();
        m.0[0] = x;
        m.0[5] = y;
        m.0[10] = z;
        m
    }

    pub fn rotation_x(angle: f32) -> Self {
        let (s, c) = angle.sin_cos();
        Self([
            1.0, 0.0, 0.0, 0.0, 0.0, c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0,
        ])
    }

    pub fn rotation_y(angle: f32) -> Self {
        let (s, c) = angle.sin_cos();
        Self([
            c, 0.0, -s, 0.0, 0.0, 1.0, 0.0, 0.0, s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0,
        ])
    }

    pub fn rotation_z(angle: f32) -> Self {
        let (s, c) = angle.sin_cos();
        Self([
            c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ])
    }

    /// OpenGL-style perspective projection.
    pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / (fov_y * 0.5).tan();
        let mut m = Self([0.0; 16]);
        m.0[0] = f / aspect.max(1e-4);
        m.0[5] = f;
        m.0[10] = (far + near) / (near - far);
        m.0[11] = -1.0;
        m.0[14] = (2.0 * far * near) / (near - far);
        m
    }

    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let forward = (target - eye).normalize();
        let right = forward.cross(up).normalize();
        let true_up = right.cross(forward);
        Self([
            right.x,
            true_up.x,
            -forward.x,
            0.0,
            right.y,
            true_up.y,
            -forward.y,
            0.0,
            right.z,
            true_up.z,
            -forward.z,
            0.0,
            -right.dot(eye),
            -true_up.dot(eye),
            forward.dot(eye),
            1.0,
        ])
    }

    pub fn transform_direction(self, v: Vec3) -> Vec3 {
        Vec3::new(
            self.0[0] * v.x + self.0[4] * v.y + self.0[8] * v.z,
            self.0[1] * v.x + self.0[5] * v.y + self.0[9] * v.z,
            self.0[2] * v.x + self.0[6] * v.y + self.0[10] * v.z,
        )
    }

    pub fn transform_point(self, point: Vec3) -> [f32; 4] {
        let x = self.0[0] * point.x + self.0[4] * point.y + self.0[8] * point.z + self.0[12];
        let y = self.0[1] * point.x + self.0[5] * point.y + self.0[9] * point.z + self.0[13];
        let z = self.0[2] * point.x + self.0[6] * point.y + self.0[10] * point.z + self.0[14];
        let w = self.0[3] * point.x + self.0[7] * point.y + self.0[11] * point.z + self.0[15];
        [x, y, z, w]
    }
}

impl Mul for Mat4 {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        let mut out = [0.0f32; 16];
        for col in 0..4 {
            for row in 0..4 {
                let mut sum = 0.0;
                for k in 0..4 {
                    sum += self.0[k * 4 + row] * rhs.0[col * 4 + k];
                }
                out[col * 4 + row] = sum;
            }
        }
        Self(out)
    }
}

impl Mul<Vec3> for Mat4 {
    type Output = Vec3;
    fn mul(self, v: Vec3) -> Vec3 {
        let p = self.transform_point(v);
        Vec3::new(p[0], p[1], p[2])
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
    pub fov_y: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.38,
            pitch: 0.17,
            distance: 5.6,
            target: Vec3::new(0.0, 0.95, 0.0),
            fov_y: 0.72,
        }
    }
}

impl Camera {
    pub fn eye(&self) -> Vec3 {
        let cp = self.pitch.cos();
        let direction = Vec3::new(self.yaw.sin() * cp, self.pitch.sin(), self.yaw.cos() * cp);
        self.target + direction * self.distance
    }

    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let view = Mat4::look_at(self.eye(), self.target, Vec3::UP);
        let projection = Mat4::perspective(self.fov_y, aspect, 0.1, 80.0);
        projection * view
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_multiplication_keeps_matrices() {
        let m = Mat4::translation(1.0, 2.0, 3.0) * Mat4::scale(2.0, 2.0, 2.0);
        assert_eq!(m * Mat4::identity(), m);
        let p = m.transform_point(Vec3::new(1.0, 0.0, 0.0));
        assert_eq!((p[0], p[1], p[2]), (3.0, 2.0, 3.0));
    }

    #[test]
    fn camera_orbits_at_requested_distance() {
        let mut camera = Camera::default();
        let start = camera.eye();
        camera.yaw += std::f32::consts::PI;
        let opposite = camera.eye();
        let d0 = (start - camera.target).length();
        let d1 = (opposite - camera.target).length();
        assert!((d0 - camera.distance).abs() < 1e-4);
        assert!((d1 - camera.distance).abs() < 1e-4);
        assert!(start.z > camera.target.z && opposite.z < camera.target.z);
    }

    #[test]
    fn perspective_projects_origin_to_center() {
        let projection = Mat4::perspective(1.0, 1.0, 0.1, 100.0);
        let clip = projection.transform_point(Vec3::new(0.0, 0.0, -1.0));
        assert_eq!(clip[0], 0.0);
        assert_eq!(clip[1], 0.0);
        assert!(clip[3] > 0.0);
    }
}
