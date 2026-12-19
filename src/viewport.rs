//! A reusable 3D viewport that renders with the GPU when available and falls
//! back to the software rasterizer, then blits into terminal cells.

use std::fmt;

use crate::canvas::Canvas;

use super::caps::gpu_disabled_by_env;
use super::display::{self, PixelMode};
use super::framebuffer::{Framebuffer, Rgb};
use super::gpu::GpuRenderer;
use super::math::Camera;
use super::mesh::Mesh;
use super::raster::{RenderStats, SoftwareRenderer};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderBackend {
    Gpu { renderer: String, version: String },
    Software { reason: Option<String> },
}

impl RenderBackend {
    pub fn is_gpu(&self) -> bool {
        matches!(self, Self::Gpu { .. })
    }

    pub fn short_label(&self) -> String {
        match self {
            Self::Gpu { renderer, .. } => format!("GPU · {renderer}"),
            Self::Software { .. } => "CPU · software raster".to_string(),
        }
    }
}

impl fmt::Display for RenderBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gpu { renderer, version } => write!(f, "GPU ({renderer}, {version})"),
            Self::Software {
                reason: Some(reason),
            } => write!(f, "CPU software fallback ({reason})"),
            Self::Software { reason: None } => write!(f, "CPU software rasterizer"),
        }
    }
}

/// Owns a framebuffer sized for a cell rectangle and the active 3D backend.
pub struct Viewport {
    cells_width: i32,
    cells_height: i32,
    mode: PixelMode,
    framebuffer: Framebuffer,
    gpu: Option<GpuRenderer>,
    backend: RenderBackend,
    stats: RenderStats,
}

impl fmt::Debug for Viewport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Viewport")
            .field("cells_width", &self.cells_width)
            .field("cells_height", &self.cells_height)
            .field("mode", &self.mode)
            .field("backend", &self.backend)
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl Viewport {
    /// Create a viewport, enabling the GPU backend automatically unless
    /// `TERMFORGE_GPU=0|off|false|cpu` is set. Any GPU failure falls back to
    /// the software rasterizer.
    pub fn new(cells_width: i32, cells_height: i32, mode: PixelMode) -> Self {
        let (pixel_width, pixel_height) = pixel_size(cells_width.max(1), cells_height.max(1), mode);
        if gpu_disabled_by_env() {
            let reason = Some("disabled by TERMFORGE_GPU".to_string());
            return Self::from_parts(
                cells_width,
                cells_height,
                mode,
                None,
                RenderBackend::Software { reason },
            );
        }
        match GpuRenderer::new(pixel_width, pixel_height) {
            Ok(gpu) => {
                let backend = RenderBackend::Gpu {
                    renderer: gpu.renderer_name().to_string(),
                    version: gpu.gl_version().to_string(),
                };
                Self::from_parts(cells_width, cells_height, mode, Some(gpu), backend)
            }
            Err(reason) => Self::from_parts(
                cells_width,
                cells_height,
                mode,
                None,
                RenderBackend::Software {
                    reason: Some(reason),
                },
            ),
        }
    }

    /// Create a viewport that always uses the software rasterizer.
    pub fn new_software(cells_width: i32, cells_height: i32, mode: PixelMode) -> Self {
        Self::from_parts(
            cells_width,
            cells_height,
            mode,
            None,
            RenderBackend::Software { reason: None },
        )
    }

    fn from_parts(
        cells_width: i32,
        cells_height: i32,
        mode: PixelMode,
        gpu: Option<GpuRenderer>,
        backend: RenderBackend,
    ) -> Self {
        let cells_width = cells_width.max(1);
        let cells_height = cells_height.max(1);
        let (pixel_width, pixel_height) = pixel_size(cells_width, cells_height, mode);
        Self {
            cells_width,
            cells_height,
            mode,
            framebuffer: Framebuffer::new(pixel_width, pixel_height, Rgb::default()),
            gpu,
            backend,
            stats: RenderStats::default(),
        }
    }

    pub fn width(&self) -> i32 {
        self.cells_width
    }

    pub fn height(&self) -> i32 {
        self.cells_height
    }

    pub fn mode(&self) -> PixelMode {
        self.mode
    }

    pub fn backend(&self) -> &RenderBackend {
        &self.backend
    }

    pub fn stats(&self) -> RenderStats {
        self.stats
    }

    pub fn framebuffer(&self) -> &Framebuffer {
        &self.framebuffer
    }

    pub fn resize(&mut self, cells_width: i32, cells_height: i32, mode: PixelMode) {
        let cells_width = cells_width.max(1);
        let cells_height = cells_height.max(1);
        let (pixel_width, pixel_height) = pixel_size(cells_width, cells_height, mode);
        self.set_surface(cells_width, cells_height, mode, pixel_width, pixel_height);
    }

    /// Size the framebuffer to an explicit pixel resolution for the given cell
    /// rectangle, keeping the active resolution mode unchanged.
    pub fn resize_pixels(
        &mut self,
        cells_width: i32,
        cells_height: i32,
        pixel_width: i32,
        pixel_height: i32,
    ) {
        let mode = self.mode;
        self.set_surface(
            cells_width.max(1),
            cells_height.max(1),
            mode,
            pixel_width.max(1),
            pixel_height.max(1),
        );
    }

    fn set_surface(
        &mut self,
        cells_width: i32,
        cells_height: i32,
        mode: PixelMode,
        pixel_width: i32,
        pixel_height: i32,
    ) {
        let same = (cells_width, cells_height, mode)
            == (self.cells_width, self.cells_height, self.mode)
            && (pixel_width, pixel_height) == (self.framebuffer.width(), self.framebuffer.height());
        if same {
            return;
        }
        self.cells_width = cells_width;
        self.cells_height = cells_height;
        self.mode = mode;
        self.framebuffer
            .resize(pixel_width, pixel_height, Rgb::default());
        if let Some(gpu) = self.gpu.as_mut()
            && let Err(reason) = gpu.resize(pixel_width, pixel_height)
        {
            self.disable_gpu(reason);
        }
    }

    /// Render a mesh and return the frame statistics. If a GPU draw fails, the
    /// viewport transparently falls back to the CPU renderer for this and
    /// future frames.
    pub fn render(&mut self, mesh: &Mesh, camera: &Camera, background: Rgb) -> RenderStats {
        let aspect = self.cells_width as f32 / (self.cells_height as f32 * 2.0);
        if let Some(gpu) = self.gpu.as_mut() {
            match gpu.render(mesh, camera, aspect, background, &mut self.framebuffer) {
                Ok(()) => {
                    self.stats = RenderStats {
                        triangles: mesh.triangle_count(),
                        filled_pixels: (self.framebuffer.width() * self.framebuffer.height())
                            as usize,
                    };
                    return self.stats;
                }
                Err(reason) => self.disable_gpu(reason),
            }
        }
        self.stats =
            SoftwareRenderer.render(mesh, camera, aspect, background, &mut self.framebuffer);
        self.stats
    }

    /// Present a top-down RGBA8 surface of the same dimensions as this
    /// viewport's framebuffer. On the GPU backend the surface is uploaded and
    /// composited in the off-screen framebuffer; on CPU it is copied directly.
    pub fn render_2d_rgba(&mut self, rgba: &[u8]) -> RenderStats {
        let width = self.framebuffer.width();
        let height = self.framebuffer.height();
        if let Some(gpu) = self.gpu.as_mut() {
            match gpu.render_texture(width, height, rgba, &mut self.framebuffer) {
                Ok(()) => {
                    self.stats = RenderStats {
                        triangles: 2,
                        filled_pixels: (width * height) as usize,
                    };
                    return self.stats;
                }
                Err(reason) => self.disable_gpu(reason),
            }
        }
        self.framebuffer.write_rgba(rgba);
        self.stats = RenderStats {
            triangles: 0,
            filled_pixels: (width * height) as usize,
        };
        self.stats
    }

    /// Copy the latest frame into terminal cells at `(ox, oy)`.
    pub fn blit(&self, canvas: &mut Canvas, ox: i32, oy: i32) {
        display::blit(&self.framebuffer, canvas, ox, oy, self.mode);
    }

    fn disable_gpu(&mut self, reason: String) {
        self.gpu = None;
        self.backend = RenderBackend::Software {
            reason: Some(reason),
        };
    }
}

fn pixel_size(cells_width: i32, cells_height: i32, mode: PixelMode) -> (i32, i32) {
    match mode {
        PixelMode::HalfBlock => (cells_width, cells_height * 2),
        PixelMode::Quadrant => (cells_width * 2, cells_height * 2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    #[test]
    fn software_viewport_renders_primitive_and_blits_quadrants() {
        let mesh = Mesh::cube(Vec3::ZERO, Vec3::new(0.5, 0.5, 0.5), Rgb::new(255, 128, 64));
        let camera = Camera::default();
        let mut viewport = Viewport::new_software(16, 10, PixelMode::Quadrant);
        let stats = viewport.render(&mesh, &camera, Rgb::new(10, 20, 30));
        assert!(stats.triangles > 0);
        assert!(stats.filled_pixels > 0);
        assert!(!viewport.backend().is_gpu());
        let mut canvas = Canvas::new(16, 10);
        viewport.blit(&mut canvas, 0, 0);
        let painted = canvas.cells().iter().filter(|cell| cell.ch != ' ').count();
        assert!(painted > 0);
    }

    #[test]
    fn auto_viewport_renders_on_gpu_or_software() {
        let mesh = Mesh::sphere(
            Vec3::ZERO,
            Vec3::new(0.6, 0.6, 0.6),
            Rgb::new(120, 200, 255),
            16,
            10,
        );
        let mut viewport = Viewport::new(32, 16, PixelMode::Quadrant);
        let stats = viewport.render(&mesh, &Camera::default(), Rgb::new(12, 10, 24));
        assert!(stats.triangles > 0);
        assert!(stats.filled_pixels > 0);
        assert!(
            viewport
                .framebuffer()
                .pixels()
                .iter()
                .any(|pixel| *pixel != Rgb::new(12, 10, 24))
        );
    }

    #[test]
    fn two_d_surface_preserves_top_row_on_gpu_or_cpu() {
        let mut viewport = Viewport::new(4, 2, PixelMode::Quadrant);
        // 8 x 4 pixels: top-left red, top-right green, bottom-left blue,
        // bottom-right white, with a gradient in the middle.
        let (w, h) = (8, 4);
        let mut rgba = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let (r, g, b) = if y < 2 {
                    if x < 4 { (255, 0, 0) } else { (0, 255, 0) }
                } else if x < 4 {
                    (0, 0, 255)
                } else {
                    (255, 255, 255)
                };
                rgba[i..i + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
        let was_gpu = viewport.backend().is_gpu();
        viewport.render_2d_rgba(&rgba);
        if was_gpu {
            assert!(
                viewport.backend().is_gpu(),
                "GPU 2D path fell back unexpectedly"
            );
        }
        let fb = viewport.framebuffer();
        assert_eq!(fb.get(0, 0), Some(Rgb::new(255, 0, 0)));
        assert_eq!(fb.get(7, 0), Some(Rgb::new(0, 255, 0)));
        assert_eq!(fb.get(0, 3), Some(Rgb::new(0, 0, 255)));
        assert_eq!(fb.get(7, 3), Some(Rgb::new(255, 255, 255)));
    }

    #[test]
    fn halfblock_and_quadrant_sizes_match_pixel_packing() {
        assert_eq!(pixel_size(20, 10, PixelMode::HalfBlock), (20, 20));
        assert_eq!(pixel_size(20, 10, PixelMode::Quadrant), (40, 20));
    }

    #[test]
    fn explicit_pixel_resize_and_mode_resize_restore_dimensions() {
        let mut viewport = Viewport::new_software(10, 5, PixelMode::Quadrant);
        viewport.resize_pixels(10, 5, 30, 17);
        assert_eq!(
            (
                viewport.framebuffer().width(),
                viewport.framebuffer().height()
            ),
            (30, 17)
        );
        viewport.resize(10, 5, PixelMode::Quadrant);
        assert_eq!(
            (
                viewport.framebuffer().width(),
                viewport.framebuffer().height()
            ),
            (20, 10)
        );
    }

    #[test]
    fn resize_updates_framebuffer_dimensions() {
        let mut viewport = Viewport::new_software(10, 8, PixelMode::HalfBlock);
        viewport.resize(12, 6, PixelMode::Quadrant);
        assert_eq!(viewport.framebuffer().width(), 24);
        assert_eq!(viewport.framebuffer().height(), 12);
    }
}
