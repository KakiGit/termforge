//! Engine-owned graphics context: one resolution mode and one backend
//! (GPU with automatic CPU fallback) shared by every scene in the game.

use std::fmt;

use crate::canvas::Canvas;

use super::caps::gpu_disabled_by_env;
use super::display::PixelMode;
use super::framebuffer::Rgb;
use super::kitty::{self, SceneImage};
use super::math::Camera;
use super::mesh::Mesh;
use super::raster::RenderStats;
use super::viewport::{RenderBackend, Viewport};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineConfig {
    /// Resolution mode for the entire game (all 2D scenes and 3D Studio).
    pub mode: PixelMode,
    /// Allow the engine to use the GPU backend when available.
    pub gpu: bool,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self::from_env()
    }
}

impl EngineConfig {
    pub fn from_env() -> Self {
        Self {
            mode: PixelMode::from_env(),
            gpu: !gpu_disabled_by_env(),
        }
    }
}

/// Shared render context created once by the engine at startup.
pub struct EngineGraphics {
    viewport: Viewport,
    mode: PixelMode,
    image_presentation: bool,
    pending_image: Option<SceneImage>,
}

impl fmt::Debug for EngineGraphics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EngineGraphics")
            .field("mode", &self.mode)
            .field("backend", self.backend())
            .finish()
    }
}

impl EngineGraphics {
    /// Create the render context for the whole game. GPU initialisation
    /// happens here, before the game starts; a failure selects the CPU
    /// fallback for the entire session.
    pub fn new(config: EngineConfig) -> Self {
        let viewport = if config.gpu {
            Viewport::new(1, 1, config.mode)
        } else {
            Viewport::new_software(1, 1, config.mode)
        };
        Self {
            viewport,
            mode: config.mode,
            image_presentation: kitty::available_from_env(),
            pending_image: None,
        }
    }

    /// Software render context used by deterministic previews and tests.
    pub fn headless(mode: PixelMode) -> Self {
        Self {
            viewport: Viewport::new_software(1, 1, mode),
            mode,
            image_presentation: false,
            pending_image: None,
        }
    }

    #[cfg(test)]
    fn headless_image(mode: PixelMode) -> Self {
        let mut graphics = Self::headless(mode);
        graphics.image_presentation = true;
        graphics
    }

    pub fn mode(&self) -> PixelMode {
        self.mode
    }

    pub fn backend(&self) -> &RenderBackend {
        self.viewport.backend()
    }

    pub fn is_gpu(&self) -> bool {
        self.viewport.backend().is_gpu()
    }

    pub fn stats(&self) -> RenderStats {
        self.viewport.stats()
    }

    pub fn pixel_size(&self, cells_width: i32, cells_height: i32) -> (i32, i32) {
        self.mode.pixel_size(cells_width, cells_height)
    }

    /// Render a 2D pixel surface (RGBA8, top row first) for a cell rectangle.
    pub fn render_2d(&mut self, cells_width: i32, cells_height: i32, rgba: &[u8]) -> RenderStats {
        self.pending_image = None;
        self.viewport.resize(cells_width, cells_height, self.mode);
        self.viewport.render_2d_rgba(rgba)
    }

    /// Render a 3D scene for a cell rectangle.
    pub fn render_3d(
        &mut self,
        cells_width: i32,
        cells_height: i32,
        mesh: &Mesh,
        camera: &Camera,
        background: Rgb,
    ) -> RenderStats {
        self.pending_image = None;
        self.viewport.resize(cells_width, cells_height, self.mode);
        self.viewport.render(mesh, camera, background)
    }

    /// Blit the last rendered scene into the cell canvas using the active
    /// resolution mode.
    pub fn blit(&self, canvas: &mut Canvas, ox: i32, oy: i32) {
        self.viewport.blit(canvas, ox, oy);
    }

    /// Present the last rendered scene as a true pixel image when the engine
    /// selected Kitty graphics presentation, otherwise fall back to cells.
    pub fn blit_scene_image(&mut self, canvas: &mut Canvas, ox: i32, oy: i32) {
        if !self.image_presentation {
            self.blit(canvas, ox, oy);
            return;
        }
        let framebuffer = self.viewport.framebuffer();
        let image = SceneImage {
            x: ox,
            y: oy,
            cols: self.viewport.width(),
            rows: self.viewport.height(),
            width: framebuffer.width(),
            height: framebuffer.height(),
            rgba: framebuffer.to_rgba(),
        };
        self.pending_image = Some(image);
    }

    /// Take the image queued by the most recent `blit_scene_image` call.
    pub fn take_scene_image(&mut self) -> Option<SceneImage> {
        self.pending_image.take()
    }

    pub fn image_presentation_enabled(&self) -> bool {
        self.image_presentation
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vec3;

    #[test]
    fn headless_graphics_shares_one_resolution_mode_across_2d_and_3d() {
        let mut graphics = EngineGraphics::headless(PixelMode::Quadrant);
        assert_eq!(graphics.mode(), PixelMode::Quadrant);
        assert_eq!(graphics.pixel_size(10, 5), (20, 10));
        let mesh = Mesh::cube(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), Rgb::new(255, 128, 64));
        let stats = graphics.render_3d(10, 5, &mesh, &Camera::default(), Rgb::new(1, 2, 3));
        assert!(stats.filled_pixels > 0);
        let rgba = vec![255u8; 20 * 10 * 4];
        let stats = graphics.render_2d(10, 5, &rgba);
        assert_eq!(stats.filled_pixels, 200);
    }

    #[test]
    fn scene_image_presentation_captures_framebuffer_and_falls_back_to_cells() {
        let mut graphics = EngineGraphics::headless_image(PixelMode::Quadrant);
        let rgba = vec![200u8; 20 * 10 * 4];
        graphics.render_2d(10, 5, &rgba);
        let mut canvas = Canvas::new(10, 5);
        graphics.blit_scene_image(&mut canvas, 2, 3);
        let image = graphics.take_scene_image().expect("scene image queued");
        assert_eq!((image.x, image.y), (2, 3));
        assert_eq!((image.cols, image.rows), (10, 5));
        assert_eq!((image.width, image.height), (20, 10));
        assert_eq!(image.rgba.len(), 20 * 10 * 4);

        // Regular cell blit clears any pending image frame.
        graphics.render_2d(10, 5, &rgba);
        graphics.blit(&mut canvas, 0, 0);
        assert!(graphics.take_scene_image().is_none());

        // Cell-only contexts paint cells directly.
        let mut cell_graphics = EngineGraphics::headless(PixelMode::Quadrant);
        cell_graphics.render_2d(2, 2, &[255u8; 4 * 4 * 4]);
        let mut cell_canvas = Canvas::new(2, 2);
        cell_graphics.blit_scene_image(&mut cell_canvas, 0, 0);
        assert!(cell_graphics.take_scene_image().is_none());
        assert!(cell_canvas.cells().iter().any(|cell| cell.ch == '█'));
    }
}
