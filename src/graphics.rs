//! Engine-owned graphics context: one resolution mode and one backend
//! (GPU with automatic CPU fallback) shared by every scene in the game.

use std::fmt;

use crate::canvas::Canvas;

use super::caps::gpu_disabled_by_env;
use super::display::PixelMode;
use super::framebuffer::Rgb;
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
        }
    }

    /// Software render context used by deterministic previews and tests.
    pub fn headless(mode: PixelMode) -> Self {
        Self {
            viewport: Viewport::new_software(1, 1, mode),
            mode,
        }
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
        self.viewport.resize(cells_width, cells_height, self.mode);
        self.viewport.render(mesh, camera, background)
    }

    /// Blit the last rendered scene into the cell canvas using the active
    /// resolution mode.
    pub fn blit(&self, canvas: &mut Canvas, ox: i32, oy: i32) {
        self.viewport.blit(canvas, ox, oy);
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
}
