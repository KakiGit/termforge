//! Engine-owned graphics context: one resolution mode and one backend
//! (GPU with automatic CPU fallback) shared by every scene in the game.

use std::fmt;

use crate::canvas::Canvas;

use super::caps::gpu_disabled_by_env;
use super::display::PixelMode;
use super::framebuffer::Rgb;
use super::kitty::{self, SceneFrame, SceneImage};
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
    pending_frame: Option<SceneFrame>,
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
            pending_frame: None,
        }
    }

    /// Software render context used by deterministic previews and tests.
    pub fn headless(mode: PixelMode) -> Self {
        Self {
            viewport: Viewport::new_software(1, 1, mode),
            mode,
            image_presentation: false,
            pending_frame: None,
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

    /// Native pixel dimensions for a Kitty-presented scene covering the given
    /// cell rectangle, or `None` when cells are used. Games can render their
    /// world directly at this resolution so sprites move smoothly and stay in
    /// lockstep with the background instead of stepping on the coarse cell grid.
    pub fn scene_image_pixels(&self, cells_width: i32, cells_height: i32) -> Option<(i32, i32)> {
        if !self.image_presentation {
            return None;
        }
        kitty::target_image_size(cells_width, cells_height)
            .map(|(width, height)| (width as i32, height as i32))
    }

    /// Render a 2D pixel surface (RGBA8, top row first) for a cell rectangle.
    pub fn render_2d(&mut self, cells_width: i32, cells_height: i32, rgba: &[u8]) -> RenderStats {
        self.pending_frame = None;
        self.viewport.resize(cells_width, cells_height, self.mode);
        self.viewport.render_2d_rgba(rgba)
    }

    /// Render a 2D pixel surface at an explicit pixel resolution for a cell
    /// rectangle. Used for native-resolution Kitty scene images.
    pub fn render_2d_sized(
        &mut self,
        cells_width: i32,
        cells_height: i32,
        pixel_width: i32,
        pixel_height: i32,
        rgba: &[u8],
    ) -> RenderStats {
        self.pending_frame = None;
        self.viewport
            .resize_pixels(cells_width, cells_height, pixel_width, pixel_height);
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
        self.pending_frame = None;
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
            pixels: framebuffer.to_rgb(),
            has_alpha: false,
            upscale: true,
        };
        self.pending_frame = Some(SceneFrame {
            layers: vec![image],
        });
    }

    /// True when the active terminal supports layered Kitty images (z-order
    /// plus alpha transparency), enabling smooth scaled backgrounds under a
    /// crisp native foreground layer.
    pub fn layered_scene_supported(&self) -> bool {
        self.image_presentation && kitty::layered_available_from_env()
    }

    /// Queue a two-layer scene (smooth background + transparent foreground).
    pub fn queue_scene_layers(&mut self, background: SceneImage, overlay: SceneImage) {
        if !self.image_presentation
            || !valid_scene_image(&background)
            || !valid_scene_image(&overlay)
        {
            return;
        }
        self.pending_frame = Some(SceneFrame {
            layers: vec![background, overlay],
        });
    }

    /// Queue an already-composed top-down RGB8 scene surface for Kitty image
    /// presentation, skipping the GPU upload/readback round trip. Only active
    /// when image presentation is enabled; malformed sizes are ignored.
    pub fn queue_scene_image(&mut self, mut image: SceneImage) {
        if !self.image_presentation || !valid_scene_image(&image) {
            return;
        }
        image.cols = image.cols.max(1);
        image.rows = image.rows.max(1);
        self.pending_frame = Some(SceneFrame {
            layers: vec![image],
        });
    }

    /// Take the frame queued by the most recent image presentation call.
    pub fn take_scene_frame(&mut self) -> Option<SceneFrame> {
        self.pending_frame.take()
    }

    pub fn image_presentation_enabled(&self) -> bool {
        self.image_presentation
    }
}

fn valid_scene_image(image: &SceneImage) -> bool {
    if image.width <= 0 || image.height <= 0 {
        return false;
    }
    let channels = if image.has_alpha { 4 } else { 3 };
    image.pixels.len() == (image.width as usize) * (image.height as usize) * channels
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
    fn layered_scene_preserves_background_and_overlay_order() {
        let mut graphics = EngineGraphics::headless_image(PixelMode::Quadrant);
        let background = SceneImage {
            x: 0,
            y: 1,
            cols: 2,
            rows: 1,
            width: 2,
            height: 1,
            pixels: vec![1, 2, 3, 4, 5, 6],
            has_alpha: false,
            upscale: false,
        };
        let overlay = SceneImage {
            x: 0,
            y: 1,
            cols: 2,
            rows: 1,
            width: 2,
            height: 1,
            pixels: vec![0; 2 * 4],
            has_alpha: true,
            upscale: false,
        };
        graphics.queue_scene_layers(background, overlay);
        let frame = graphics.take_scene_frame().expect("frame");
        assert_eq!(frame.layers.len(), 2);
        assert!(!frame.layers[0].has_alpha);
        assert!(frame.layers[1].has_alpha);
    }

    #[test]
    fn sized_2d_surface_keeps_explicit_pixel_dimensions_and_restores_cell_size() {
        let mut graphics = EngineGraphics::headless_image(PixelMode::Quadrant);
        let rgba = vec![120u8; 6 * 4 * 4];
        graphics.render_2d_sized(2, 1, 6, 4, &rgba);
        let mut canvas = Canvas::new(2, 1);
        graphics.blit_scene_image(&mut canvas, 0, 0);
        let frame = graphics.take_scene_frame().expect("scene frame queued");
        let image = frame.layers.first().expect("layer");
        assert_eq!((image.width, image.height), (6, 4));
        assert_eq!((image.cols, image.rows), (2, 1));
        // A later regular 2D render restores the mode's cell pixel size.
        graphics.render_2d(2, 1, &[0u8; 4 * 2 * 4]);
        graphics.blit_scene_image(&mut canvas, 0, 0);
        let frame = graphics.take_scene_frame().expect("scene frame queued");
        let image = frame.layers.first().expect("layer");
        assert_eq!((image.width, image.height), (4, 2));
    }

    #[test]
    fn queued_rgb_scene_image_skips_render_and_is_taken_directly() {
        let mut graphics = EngineGraphics::headless_image(PixelMode::Quadrant);
        let rgb = vec![90u8; 6 * 4 * 3];
        graphics.queue_scene_image(SceneImage {
            x: 1,
            y: 2,
            cols: 3,
            rows: 2,
            width: 6,
            height: 4,
            pixels: rgb,
            has_alpha: false,
            upscale: false,
        });
        let frame = graphics.take_scene_frame().expect("queued frame");
        let image = frame.layers.first().expect("layer");
        assert_eq!((image.x, image.y), (1, 2));
        assert_eq!((image.width, image.height), (6, 4));
        assert_eq!(image.pixels.len(), 6 * 4 * 3);
        // Wrong byte counts are rejected rather than queued corrupt frames.
        graphics.queue_scene_image(SceneImage {
            x: 0,
            y: 0,
            cols: 3,
            rows: 2,
            width: 6,
            height: 4,
            pixels: vec![0; 5],
            has_alpha: false,
            upscale: false,
        });
        assert!(graphics.take_scene_frame().is_none());
    }

    #[test]
    fn scene_image_presentation_captures_framebuffer_and_falls_back_to_cells() {
        let mut graphics = EngineGraphics::headless_image(PixelMode::Quadrant);
        let rgba = vec![200u8; 20 * 10 * 4];
        graphics.render_2d(10, 5, &rgba);
        let mut canvas = Canvas::new(10, 5);
        graphics.blit_scene_image(&mut canvas, 2, 3);
        let frame = graphics.take_scene_frame().expect("scene frame queued");
        let image = frame.layers.first().expect("layer");
        assert_eq!((image.x, image.y), (2, 3));
        assert_eq!((image.cols, image.rows), (10, 5));
        assert_eq!((image.width, image.height), (20, 10));
        assert_eq!(image.pixels.len(), 20 * 10 * 3);

        // Regular cell blit clears any pending image frame.
        graphics.render_2d(10, 5, &rgba);
        graphics.blit(&mut canvas, 0, 0);
        assert!(graphics.take_scene_frame().is_none());

        // Cell-only contexts paint cells directly.
        let mut cell_graphics = EngineGraphics::headless(PixelMode::Quadrant);
        cell_graphics.render_2d(2, 2, &[255u8; 4 * 4 * 4]);
        let mut cell_canvas = Canvas::new(2, 2);
        cell_graphics.blit_scene_image(&mut cell_canvas, 0, 0);
        assert!(cell_graphics.take_scene_frame().is_none());
        assert!(cell_canvas.cells().iter().any(|cell| cell.ch == '█'));
    }
}
