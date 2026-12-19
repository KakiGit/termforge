//! # Termforge
//!
//! **Termforge** is a GPU-accelerated 2D/3D shell game engine for the terminal.
//! One engine start owns the terminal, input queue, game loop, resolution mode,
//! and GPU/CPU render backend for the whole game.
//!
//! ## Highlights
//!
//! - [`Engine`] starts the terminal, creates the shared [`EngineGraphics`]
//!   context once, and runs any [`ShellGame`].
//! - **One backend for the whole game:** headless EGL + OpenGL ES via runtime
//!   loading, with automatic pure-Rust CPU fallback. 3D meshes use the GPU
//!   shader pipeline; 2D scenes are uploaded as RGBA textures and composited in
//!   the same GPU framebuffer.
//! - **One resolution switch:** [`PixelMode::Quadrant`] (default HD 2×2 cells,
//!   4 pixels per terminal cell) or [`PixelMode::HalfBlock`] (classic `▀`
//!   cells), selectable globally with `TERMFORGE_RESOLUTION=half`.
//! - **Event-integrated input:** a dedicated input thread timestamps every
//!   key/mouse event and the loop integrates simulation time between events, so
//!   taps are never lost and new directions never move retroactively.
//! - **Diagnostics:** [`EngineMetrics`], a live `F3` debug overlay
//!   (`TERMFORGE_DEBUG=1`), and `TERMFORGE_LOG=1|<PATH>` startup/fallback/exit
//!   logging.
//! - **3D math and mesh primitives:** [`Vec3`], [`Mat4`], [`Camera`], [`Mesh`],
//!   [`GpuRenderer`], [`SoftwareRenderer`], and [`Viewport`].
//! - **Terminal cells and pixel surfaces:** [`Canvas`], [`Cell`], [`Framebuffer`],
//!   [`Rgb`], [`PixelMode`], and [`TerminalCapabilities`].
//!
//! ## Example
//!
//! ```no_run
//! use termforge::{Engine, EngineGraphics, ShellGame};
//! use termforge::{Canvas, Delta};
//!
//! struct MyGame;
//!
//! impl ShellGame for MyGame {
//!     fn update(&mut self, delta: Delta, now: u64) {
//!         let _ = (delta, now);
//!     }
//!     fn handle_key(&mut self, key: crossterm::event::KeyEvent, now: u64) {
//!         let _ = (key, now);
//!     }
//!     fn handle_mouse(
//!         &mut self,
//!         mouse: crossterm::event::MouseEvent,
//!         width: u16,
//!         height: u16,
//!         now: u64,
//!     ) {
//!         let _ = (mouse, width, height, now);
//!     }
//!     fn draw(&mut self, canvas: &mut Canvas, graphics: &mut EngineGraphics) {
//!         let _ = (canvas, graphics);
//!     }
//!     fn should_quit(&self) -> bool {
//!         false
//!     }
//!     fn poll_interval(&self) -> std::time::Duration {
//!         std::time::Duration::from_millis(16)
//!     }
//! }
//!
//! let mut engine = Engine::start()?;
//! engine.run_game(&mut MyGame)?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! Run the interactive 3D demo with `cargo run --example spin`.
//! See `docs/ENGINE.md` and the crate README for architecture, research notes,
//! and references.

pub mod canvas;
pub mod caps;
pub mod display;
mod env;
pub mod framebuffer;
pub mod gpu;
pub mod graphics;
pub mod input;
pub mod kitty;
pub mod math;
pub mod mesh;
pub mod pixel_art;
pub mod raster;
pub mod runtime;
pub mod terminal;
pub mod time;
pub mod viewport;

pub use canvas::{Canvas, Cell};
pub use caps::{TerminalCapabilities, colors_enabled, gpu_disabled_by_env};
pub use display::{PixelMode, blit};
pub use framebuffer::{Framebuffer, Rgb};
pub use gpu::GpuRenderer;
pub use graphics::{EngineConfig, EngineGraphics};
pub use input::{Direction, DirectionInput};
pub use kitty::{SceneFrame, SceneImage};
pub use math::{Camera, Mat4, Vec3};
pub use mesh::{Mesh, Vertex};
pub use pixel_art::{ArtClass, PixelSprite, QuantizeOptions, quantize_render};
pub use raster::{RenderStats, SoftwareRenderer};
pub use runtime::{Engine, EngineMetrics, ShellGame};
pub use terminal::{InputEvent, InputReader, PresentStats, Terminal, TimedInput};
pub use time::{Delta, Ticker, seed_from_clock, unix_now};
pub use viewport::{RenderBackend, Viewport};

/// Common imports for shell games built on Termforge.
pub mod prelude {
    pub use super::{
        ArtClass, Camera, Canvas, Cell, Delta, Direction, DirectionInput, Engine, EngineConfig,
        EngineGraphics, Framebuffer, Mat4, Mesh, PixelMode, PixelSprite, QuantizeOptions,
        RenderBackend, Rgb, ShellGame, SoftwareRenderer, Vec3, Viewport,
    };
}
