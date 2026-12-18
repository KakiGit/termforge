//! Pure-Rust software 3D rasterizer with z-buffer and directional shading.

use super::framebuffer::{Framebuffer, Rgb};
use super::math::{Camera, Vec3};
use super::mesh::Mesh;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RenderStats {
    pub triangles: usize,
    pub filled_pixels: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SoftwareRenderer;

impl SoftwareRenderer {
    pub fn render(
        &self,
        mesh: &Mesh,
        camera: &Camera,
        aspect: f32,
        background: Rgb,
        framebuffer: &mut Framebuffer,
    ) -> RenderStats {
        let width = framebuffer.width();
        let height = framebuffer.height();
        framebuffer.clear(background);
        let mut depth = vec![f32::INFINITY; (width * height) as usize];
        let mvp = camera.view_projection(aspect);
        let light = Vec3::new(0.42, 0.78, 0.55).normalize();
        let fill_light = Vec3::new(-0.55, 0.2, -0.6).normalize();
        let mut stats = RenderStats::default();

        let mut screen = Vec::with_capacity(mesh.vertices.len());
        for vertex in &mesh.vertices {
            let p = Vec3::new(vertex.position[0], vertex.position[1], vertex.position[2]);
            let clip = mvp.transform_point(p);
            screen.push((clip, vertex));
        }

        for triangle in mesh.indices.as_chunks::<3>().0 {
            let (c0, v0) = screen[triangle[0] as usize];
            let (c1, v1) = screen[triangle[1] as usize];
            let (c2, v2) = screen[triangle[2] as usize];
            if c0[3] <= 0.01 || c1[3] <= 0.01 || c2[3] <= 0.01 {
                continue;
            }
            let p0 = to_screen(c0, width, height);
            let mut p1 = to_screen(c1, width, height);
            let mut p2 = to_screen(c2, width, height);
            let mut area = edge(p0.0, p0.1, p1.0, p1.1, p2.0, p2.1);
            if area.abs() < 1e-6 {
                continue;
            }
            let (mut c1s, mut c2s, mut v1c, mut v2c) = (p1, p2, v1, v2);
            if area < 0.0 {
                std::mem::swap(&mut p1, &mut p2);
                std::mem::swap(&mut c1s, &mut c2s);
                std::mem::swap(&mut v1c, &mut v2c);
                area = -area;
            }
            let min_x = p0.0.min(c1s.0).min(c2s.0).floor().max(0.0) as i32;
            let max_x = p0.0.max(c1s.0).max(c2s.0).ceil().min(width as f32 - 1.0) as i32;
            let min_y = p0.1.min(c1s.1).min(c2s.1).floor().max(0.0) as i32;
            let max_y = p0.1.max(c1s.1).max(c2s.1).ceil().min(height as f32 - 1.0) as i32;
            if min_x > max_x || min_y > max_y {
                continue;
            }
            stats.triangles += 1;
            let n0 = Vec3::new(v0.normal[0], v0.normal[1], v0.normal[2]);
            let n1 = Vec3::new(v1c.normal[0], v1c.normal[1], v1c.normal[2]);
            let n2 = Vec3::new(v2c.normal[0], v2c.normal[1], v2c.normal[2]);
            let col0 = Vec3::new(v0.color[0], v0.color[1], v0.color[2]);
            let col1 = Vec3::new(v1c.color[0], v1c.color[1], v1c.color[2]);
            let col2 = Vec3::new(v2c.color[0], v2c.color[1], v2c.color[2]);
            for y in min_y..=max_y {
                let py = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let w0 = edge(c1s.0, c1s.1, c2s.0, c2s.1, px, py) / area;
                    let w1 = edge(c2s.0, c2s.1, p0.0, p0.1, px, py) / area;
                    let w2 = edge(p0.0, p0.1, c1s.0, c1s.1, px, py) / area;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let z = w0 * p0.2 + w1 * p1.2 + w2 * p2.2;
                    let index = (y * width + x) as usize;
                    if z >= depth[index] {
                        continue;
                    }
                    depth[index] = z;
                    let normal = (n0 * w0 + n1 * w1 + n2 * w2).normalize();
                    let color = col0 * w0 + col1 * w1 + col2 * w2;
                    let key = normal.dot(light).max(0.0);
                    let fill = normal.dot(fill_light).max(0.0) * 0.22;
                    let shade = 0.38 + 0.68 * key + fill;
                    let rgb = Rgb::new(
                        (color.x.clamp(0.0, 1.0) * shade * 255.0).clamp(0.0, 255.0) as u8,
                        (color.y.clamp(0.0, 1.0) * shade * 255.0).clamp(0.0, 255.0) as u8,
                        (color.z.clamp(0.0, 1.0) * shade * 255.0).clamp(0.0, 255.0) as u8,
                    );
                    framebuffer.set(x, y, rgb);
                    stats.filled_pixels += 1;
                }
            }
        }
        stats
    }
}

fn to_screen(clip: [f32; 4], width: i32, height: i32) -> (f32, f32, f32) {
    let inv_w = 1.0 / clip[3];
    let ndc_x = clip[0] * inv_w;
    let ndc_y = clip[1] * inv_w;
    let ndc_z = clip[2] * inv_w;
    (
        (ndc_x * 0.5 + 0.5) * (width as f32 - 1.0),
        (1.0 - (ndc_y * 0.5 + 0.5)) * (height as f32 - 1.0),
        ndc_z,
    )
}

fn edge(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (px - ax) * (by - ay) - (py - ay) * (bx - ax)
}
