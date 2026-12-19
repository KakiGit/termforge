# Termforge Shell Game Engine

Termforge is a shell game engine for the terminal. It lives in [`src`](../src) and is exported from the crate root as `termforge`. It is dependency-free at the GPU layer, works over SSH/tmux, and adds no extra crates beyond its single `crossterm` dependency.

The whole game runs on top of the engine: `Engine::start()` enters the terminal and creates the shared renderer, then `Engine::run_game(&mut app)` drives the game. Termagotchi's `App` implements [`ShellGame`](../src/runtime.rs), and every 2D scene and 3D Studio frame renders through the same engine context.

```sh
# Run the engine demo: orbiting crystal, mouse drag, zoom, GPU/CPU badge
cargo run --example spin
```

## What is in the box

| Module | Purpose |
| --- | --- |
| `runtime` | `Engine` start, game loop, input/timing, and the `ShellGame` trait |
| `graphics` | `EngineGraphics` and `EngineConfig`: one resolution mode and one backend shared by the whole game |
| `terminal` | Raw mode, alternate screen, mouse capture, keyboard enhancement, cell diff presenter |
| `input` | `DirectionInput`: concurrent directional holds, legacy chord handling, key mapping |
| `kitty` | Kitty graphics protocol PNG scene images, base64 chunking, tmux passthrough |
| `math` | `Vec3`, column-major `Mat4`, perspective/look-at, orbit `Camera` |
| `mesh` | `Vertex` + indexed `Mesh` and procedural sphere, cube, cylinder, and cone primitives |
| `framebuffer` | CPU RGBA `Framebuffer` and `Rgb` color helpers |
| `raster` | Pure-Rust z-buffered software rasterizer with directional shading |
| `gpu` | Runtime-loaded headless EGL + OpenGL ES renderer (no link-time GPU dependency) |
| `caps` | Terminal capability probes: truecolor, kitty/sixel/iTerm2 hints, tmux, and cell pixel size |
| `display` | Converts framebuffers to terminal cells: half-block `▀` or HD 2×2 quadrant blocks; owns `PixelMode` |
| `viewport` | Shared render target for 3D meshes and 2D RGBA surfaces with GPU/CPU fallback and cell blitting |

## One renderer for the whole game

The engine makes two decisions once, at startup, and the game cannot override them per scene:

1. **Resolution mode** (`PixelMode`): HD 2×2 quadrant cells by default, or classic half-block cells when `TERMFORGE_RESOLUTION=half`.
2. **Render backend** (`RenderBackend`): GPU if headless EGL/OpenGL ES initialises, otherwise CPU. `TERMFORGE_GPU=0` forces CPU.

`Engine::start()` builds `EngineGraphics` before `run_game` is called. `EngineGraphics` owns a single `Viewport`; every frame calls either `render_2d` (a pixel surface produced by a 2D scene) or `render_3d` (mesh + camera) and then `blit` into the terminal cell canvas. On the GPU backend, 3D meshes are rasterized by the GPU shader pipeline and 2D surfaces are uploaded as RGBA textures and composited in the same off-screen GPU framebuffer. The CPU fallback handles both paths. A GPU failure anywhere flips the whole session to CPU rather than mixing backends. UI text, panels, and bars are composed as terminal cells on top of the scene layer by the engine canvas.

### Input, timing, and diagnostics

Responsive controls are an engine concern, not a game concern:

- **Dedicated input thread** (`terminal::InputReader`): terminal events are read continuously while the main thread updates, renders, or writes to stdout. Each event is stamped with `Instant::now()` at the moment it is read, so the input queue never backs up behind a slow frame.
- **Event-integrated simulation** (`runtime::LoopClock`): the loop advances simulation time up to each event's timestamp *before* applying it, then advances to the next event. A tap that is pressed and released while a frame is rendering still gets its exact held duration; a new direction never retroactively moves the player for time before the key was pressed. Wall-clock gaps over 5 seconds still become away time.
- **Concurrent directional input** (`input::DirectionInput`): terminals supporting the Kitty keyboard protocol report key releases, so directional holds are fully independent and diagonals are exact. On legacy terminals without key-up events, near-simultaneous orthogonal keys form a chord: auto-repeat of either key refreshes the whole chord for a sustained diagonal, and once repeats stop the chord expires promptly. A new direction pressed outside the chord window takes exclusive control immediately, so switching direction leaves no ghosted orthogonal hold. Games can still add click-to-move on top (Termpire does this in the Delve).
- **Live metrics** (`EngineMetrics`): frame FPS and interval, update/draw/present milliseconds, input latency (EMA and session max), event counts, backend, and resolution. Press **`F3`** (or start with `TERMFORGE_DEBUG=1`) to show the overlay on the bottom row; `Engine::graphics()` exposes the same backend/mode info to games.
- **Kitty graphics presentation**: when running in Ghostty/Kitty/WezTerm/Konsole, scenes can be sent as compressed true-pixel PNG images via the Kitty graphics protocol (`TERMFORGE_GRAPHICS=kitty` forces it; `cell` disables it). Images are framed with synchronized output and replace the cell grid for the scene rectangle. PNG encoding uses the Up filter, table-driven CRC32, and direct RGB/RGBA buffers. In Ghostty/Kitty the presenter stacks a compact background image (scaled smoothly by the terminal) below a native-resolution RGBA foreground, so smooth gradients and crisp sprites stay at 60 fps even when zoomed far out; `queue_scene_image` / `queue_scene_layers` let games bypass the GPU upload/readback round trip for already-composed 2D surfaces.
- **Adaptive cell pacing**: cell-only terminals pace frames from `PresentStats` byte/cell load so input stays responsive and visual lag does not accumulate under full-screen updates.
- **Compact terminal presentation**: changed cells are encoded as row runs with a persistent SGR style cache across cells and frames, solid block cells normalize to background-only spaces, two-color quadrant glyphs pick the orientation reusing the previous color, and the frame is wrapped in synchronized-output markers (`DEC 2026`). Each frame is written in one buffered syscall.
- **Optional diagnostics log**: `TERMFORGE_LOG=1` writes `termforge-engine.log`; `TERMFORGE_LOG=/path` writes to a specific file. Startup logs include terminal size, keyboard-enhancement state, mode, and backend; backend fallbacks are logged with the reason; exit logs the final metrics summary.

```rust
use termforge::{Canvas, Engine, EngineGraphics, ShellGame};

struct MyGame { /* state */ }

impl ShellGame for MyGame {
    fn update(&mut self, delta: termforge::Delta, now: u64) { /* tick */ }
    fn handle_key(&mut self, key: crossterm::event::KeyEvent, now: u64) { /* input */ }
    fn handle_mouse(&mut self, mouse: crossterm::event::MouseEvent, w: u16, h: u16, now: u64) { /* mouse */ }
    fn draw(&mut self, canvas: &mut Canvas, graphics: &mut EngineGraphics) {
        // graphics.mode() is the one resolution mode for the whole game;
        // graphics.backend() is the one GPU/CPU backend for the whole game.
        let _ = (canvas, graphics);
    }
    fn should_quit(&self) -> bool { false }
    fn poll_interval(&self) -> std::time::Duration { std::time::Duration::from_millis(16) }
}

let mut game = MyGame { /* ... */ };
let mut engine = Engine::start()?;
engine.run_game(&mut game)?;
```

Minimal lower-level usage (`Viewport` directly, as in `examples/spin.rs`):

```rust
use termforge::prelude::*;
use termforge::Canvas;

let mesh = Mesh::sphere(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), Rgb::hex(0xFF9EC4), 24, 16);
let camera = Camera::default();

// `Quadrant` packs 2×2 pixels per terminal cell. It tries headless EGL/GLES
// first and transparently falls back to the software rasterizer.
let mut viewport = Viewport::new(80, 20, PixelMode::Quadrant);
viewport.render(&mesh, &camera, Rgb::hex(0x1B1430));

let mut canvas = Canvas::new(80, 20);
viewport.blit(&mut canvas, 0, 0);
```

`Viewport::backend()` reports which backend is active:

```text
GPU (NVIDIA GeForce RTX 5070/PCIe/SSE2, OpenGL ES 3.2 NVIDIA 620.85.02)
CPU software fallback (no usable EGL display)
```

## Research notes: what terminals can actually do

### Higher resolution and terminal font size

Text terminals expose a grid of character cells, not pixels. On a normal 2:1 cell, a Unicode block glyph can carry sub-cell pixels:

- **Half blocks** (`▀`, `▄`, `█`) pack **1×2 pixels per cell** using foreground/background colors. This is the engine's classic resolution mode (`TERMFORGE_RESOLUTION=half`).
- **Quadrant blocks** (`▘ ▝ ▀ ▖ ▌ ▞ ▛ ▗ ▚ ▐ ▜ ▄ ▙ ▟ █`, U+2596–U+259F) pack **2×2 pixels per cell**. That is 4× the pixel count of one text cell and 2× the horizontal detail of half blocks. Every UTF-8 terminal, tmux, and SSH session can display them without graphics passthrough. Termforge defaults to this mode for **all** 2D scenes and 3D Studio.

`display::blit_quadrant` chooses the best two-color partition of each 2×2 pixel square using only colors that actually occur in the four source pixels (best pair plus nearest assignment). This preserves crisp palette colors instead of inventing muddy averaged in-between colors. Pixel-art scenes can also be presented as true-pixel Kitty images where the terminal supports them.

Cell size in physical pixels can be queried with `TIOCGWINSZ` (`ws_xpixel`, `ws_ypixel` divided by `ws_col`, `ws_row`); see `caps::cell_pixel_size`. Smaller terminal fonts or zooming out (`Ctrl+-`, `Cmd+-`) create more cells and therefore more pixels. The game adapts to the grid it is given. The same `PixelMode` is passed to 2D scene surfaces and the 3D viewport, so changing the switch changes the resolution of every graphical scene together.

**What about nested tmux or changing the font from the app?** tmux is a terminal multiplexer, not a font renderer: its panes inherit the outer terminal's font, so a nested tmux with a "smaller font" does not exist as a portable feature. Escape sequences for font-size changes are terminal-specific (xterm font ops, kitty remote control, WezTerm config), and there is no portable "set font size" sequence. Termforge therefore focuses on what is portable: more pixels per cell, adaptive cell sizes, and truecolor block rendering. If you control the terminal profile, a smaller font or zooming out gives the app a larger grid to fill.

### Graphics protocol landscape

| Technique | Pixel fidelity | Portability | Notes |
| --- | --- | --- | --- |
| Half-block / quadrant blocks | Cell-quantized, 2×2 pixels/cell max | Universal UTF-8 terminals, tmux, SSH | Truecolor required for full palette; no image size limits |
| Kitty graphics protocol | Pixel-perfect, GPU-composited in kitty/Ghostty/WezTerm/Konsole | Requires capable terminal; tmux needs passthrough/allow-passthrough | Supports PNG/RGB payloads, placements, z-order |
| Sixel | Pixel-perfect raster | foot, mlterm, contour, xterm with sixel, WezTerm; tmux passthrough is best-effort | Large payloads and slower over SSH |
| iTerm2 OSC 1337 images | Pixel-perfect raster | iTerm2 and compatible terminals | Simple inline image protocol |

Termforge uses the universal block-cell path today and leaves room for a protocol backend that uploads a viewport texture directly. It produces the same visual result on GPU and CPU backends; `TerminalCapabilities` already probes kitty/sixel/iTerm2 environment hints.

### Headless GPU rendering

There is no need for a window to use the GPU from a terminal game. The engine:

1. Loads `libEGL` and `libGLESv2` at runtime with `dlopen`/`dlsym` (no link-time dependency, and builds still work on machines without GPU libraries).
2. Creates a headless EGL display using `EGL_EXT_platform_device` or `EGL_MESA_platform_surfaceless` (falling back to the default EGL display), then an OpenGL ES 2/3 context with no window surface.
3. Renders into an off-screen framebuffer object (RGBA8 color + depth24 renderbuffer):
   - **2D scenes:** the engine uploads the RGBA surface as a nearest-filtered texture and composites a full-screen textured quad in the GPU framebuffer.
   - **3D scenes:** vertices and indices are uploaded and drawn with a small lighting shader matching the software renderer.
4. Reads pixels back with `glReadPixels`, flips the rows, and packs them into terminal cells using the active resolution mode.

If any step fails — missing libraries, no EGL display, shader/FBO failure, a GL error during a 2D or 3D draw, or a resize failure — `Viewport` records the reason in `RenderBackend::Software` and the **whole session** continues with the pure-Rust rasterizer and direct 2D copy. `TERMFORGE_GPU=0` (or `off`, `false`, `cpu`) forces CPU from startup. The GPU path was selected automatically on an NVIDIA RTX 5070 test machine with OpenGL ES 3.2 via headless EGL; CPU/GPU 2D orientation and 3D framing are covered by tests.

### Mouse and keyboard input

- The terminal layer enables SGR mouse reporting (`1006`) with button and drag tracking (`1000` + `1002`) through crossterm, plus the Kitty keyboard protocol when supported for key-release events. It requests disambiguated escape codes, event types, and all keys as escape codes, so plain-text keys such as `a` and `d` also report repeats and releases.
- In Termagotchi's 3D Studio, left-button drag orbits (`yaw`/`pitch`), the wheel zooms, and `R` resets the camera. In the main game, the care action bars are clickable.
- Raw mode, alternate screen, mouse capture, and cursor visibility are always restored on drop and in a panic hook.

## Notes on limits and future work

- `glReadPixels` is a synchronous readback. It is cheap for grid-sized framebuffers (a few thousand triangles or a few ten-thousand 2D pixels). Games that already compose 2D surfaces on the CPU can use `queue_scene_image` / `queue_scene_layers` to present directly to Kitty graphics without the GPU upload/readback round trip.
- 2D scenes are authored as CPU-side procedural pixel surfaces, then presented through the selected engine backend. This keeps the pixel-art generators simple and identical across backends while still ensuring every frame goes through the active engine renderer.
- Quadrant blocks cannot represent more than two colors per 2×2 square; dithering or a Kitty/Sixel backend would be needed for photographic images.
- Terminals report cell pixel size inconsistently. The engine defaults to square-ish quadrant pixels and computes physical aspect from the cell rectangle; if a terminal reports `ws_xpixel`/`ws_ypixel`, the capability probe exposes it for games that want exact ratios.

## References and further reading

- Unicode Standard, *Block Elements* (U+2580–U+259F): <https://www.unicode.org/charts/PDF/U2580.pdf>
- Kitty, *Terminal graphics protocol*: <https://sw.kovidgoyal.net/kitty/graphics-protocol/>
- Kitty, *Keyboard protocol*: <https://sw.kovidgoyal.net/kitty/keyboard-protocol/>
- VT340 / Sixel graphics reference: <https://www.vt100.net/docs/vt3xx-gp/chapter14.html>
- iTerm2, *Inline Images Protocol*: <https://iterm2.com/documentation-images.html>
- XTerm, *Control Sequences* (mouse tracking 1000/1002/1006, window/cell size queries): <https://invisible-island.net/xterm/ctlseqs/ctlseqs.html>
- crossterm source and docs (event decoding and mouse capture): <https://github.com/crossterm-rs/crossterm>
- Khronos, *EGL 1.5 Specification* and `EGL_EXT_platform_device`: <https://registry.khronos.org/EGL/extensions/EXT/EGL_EXT_platform_device.txt>
- Mesa, `EGL_MESA_platform_surfaceless`: <https://registry.khronos.org/EGL/extensions/MESA/EGL_MESA_platform_surfaceless.txt>
- Khronos, *OpenGL ES 3.0 / GLSL ES 3.00 Specifications*: <https://registry.khronos.org/OpenGL/index_es.php>
- Mesa EGL documentation (surfaceless and device platforms): <https://docs.mesa3d.org/egl.html>
- Linus Åkesson, *The TTY demystified*: <http://www.linusakesson.net/programming/tty/>
