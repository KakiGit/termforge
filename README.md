# Termforge

> **A GPU-accelerated 2D/3D shell game engine for the terminal.**

[![CI](https://github.com/KakiGit/termforge/actions/workflows/ci.yml/badge.svg)](https://github.com/KakiGit/termforge/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/termforge.svg)](https://crates.io/crates/termforge)
[![Docs.rs](https://img.shields.io/docsrs/termforge.svg)](https://docs.rs/termforge)
[![License: MIT](https://img.shields.io/badge/license-MIT-ff9ec4.svg)](LICENSE)

Termforge is the standalone engine extracted from [Termagotchi](https://github.com/KakiGit/Termagotchi). It gives terminal games one production-grade runtime and one unified renderer for both 2D pixel scenes and 3D graphics.

```sh
cargo add termforge
```

```sh
# Interactive 3D mouse-orbit demo (drag rotate, wheel zoom, Space spin, Q quit)
cargo run --example spin
# Deterministic 3D mesh -> Termforge projection -> pixel-art sprite pipeline
cargo run --release --example sprite_pipeline -- model.tmesh out_dir
```

<p align="center">
  <img src="assets/spin.gif" alt="Termforge spin example: a rotating 3D crystal with a golden ring rendered in HD 2x2 quadrant blocks in the terminal." width="1000">
</p>

## Why Termforge

- **One engine start → game start.** `Engine::start()` enters the terminal, creates the single `EngineGraphics` context, and runs any `ShellGame` implementation through `Engine::run_game()`.
- **One backend for the whole game.** GPU or CPU is chosen once at startup. On GPU, 3D meshes use an OpenGL ES shader pipeline and 2D scenes are composited as RGBA textures in the same off-screen framebuffer. Any GPU failure flips the entire session to the pure-Rust CPU fallback.
- **One resolution switch for the whole game.** Default **HD 2×2 quadrant cells** pack 4 pixels per terminal cell; `TERMFORGE_RESOLUTION=half` switches every 2D and 3D scene to classic half-block cells (`▀`).
- **Responsive input by design.** A dedicated input thread drains and timestamps terminal events while the main thread renders. Simulation advances between event timestamps, so quick taps are not lost and a new direction never moves retroactively. Modern terminals with the Kitty keyboard protocol get key-release events for every key, including plain-text keys like `a` and `d`, and fully independent holds. On legacy terminals, `DirectionInput` forms sustained diagonal chords when orthogonal keys are pressed together (auto-repeat keeps the chord alive), while sequential direction changes outside the chord window take exclusive control with no ghosted hold.
- **Mouse support included.** SGR mouse capture, click/drag tracking, and wheel events are decoded by the runtime.
- **State-of-the-art Kitty graphics presentation.** Scenes are sent as compressed PNG frames with Up-filtered RGB/RGBA scanlines, table-driven CRC32, and zero-copy layer dispatch. In Ghostty/Kitty the engine stacks a small smooth-scaled background image under a crisp native-resolution transparent foreground, keeping 60 fps at extreme zoom-out with very low bandwidth; other Kitty terminals use the single-image path. Set `TERMFORGE_GRAPHICS=kitty` to force it or `TERMFORGE_GRAPHICS=cell` to disable.
- **Fast terminal presenter.** Frames are emitted as compact row-run ANSI diffs with persistent SGR style caching across cells and frames, solid-block background normalization, quadrant color-orientation selection, and synchronized-output markers (`DEC 2026`). This cuts full-scene scrolling output dramatically compared with per-cell cursor/color updates.
- **Adaptive cell pacing.** When only cell output is available, the runtime uses `PresentStats` byte/cell load to pace frames so input stays responsive and terminal output never builds an unbounded lag queue.
- **Diagnostics built in.** `EngineMetrics`, `PresentStats` (bytes, cells, runs per frame), a live **`F3`** debug overlay (FPS, update/draw/present timings, output KB/cells, input latency, backend, resolution), and `TERMFORGE_LOG=1` or `TERMFORGE_LOG=/path` timestamped logging.
- **Zero link-time GPU dependencies.** EGL and OpenGL ES are loaded dynamically at runtime with `dlopen`; builds work on machines with no GPU libraries.
- **Tiny dependency footprint:** `crossterm` + pure-Rust `miniz_oxide` for PNG compression.

## Engine in 20 lines

```rust
use std::time::Duration;
use crossterm::event::{KeyEvent, MouseEvent};
use termforge::{Canvas, Delta, Engine, EngineGraphics, ShellGame};

struct MyGame;

impl ShellGame for MyGame {
    fn update(&mut self, delta: Delta, now: u64) {
        let _ = (delta, now);
    }

    fn handle_key(&mut self, key: KeyEvent, now: u64) {
        let _ = (key, now);
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, width: u16, height: u16, now: u64) {
        let _ = (mouse, width, height, now);
    }

    fn draw(&mut self, canvas: &mut Canvas, graphics: &mut EngineGraphics) {
        // Every 2D/3D scene uses graphics.mode() and graphics.backend().
        let _ = (canvas, graphics);
    }

    fn should_quit(&self) -> bool {
        false
    }

    fn poll_interval(&self) -> Duration {
        Duration::from_millis(16)
    }
}

fn main() -> std::io::Result<()> {
    let mut engine = Engine::start()?;
    engine.run_game(&mut MyGame)
}
```

### Lower-level 3D rendering

```rust
use termforge::prelude::*;

let mesh = Mesh::sphere(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), Rgb::hex(0xFF9EC4), 24, 16);
let camera = Camera::default();
let mut view = Viewport::new(80, 20, PixelMode::Quadrant);

view.render(&mesh, &camera, Rgb::hex(0x1B1430));
let mut canvas = Canvas::new(80, 20);
view.blit(&mut canvas, 0, 0);
```

## Modules

| Module | Purpose |
| --- | --- |
| `runtime` | `Engine`, `ShellGame`, `EngineMetrics`, timestamp-integrated loop |
| `graphics` | `EngineGraphics` / `EngineConfig`: one mode + one backend |
| `terminal` | Raw mode, alternate screen, mouse capture, keyboard enhancement, diff presenter, `InputReader` |
| `input` | `DirectionInput` / `Direction`: concurrent directional holds, legacy chord handling, key mapping |
| `canvas` | `Canvas` / `Cell` terminal cell grid |
| `display` | `PixelMode`, half-block and HD quadrant blitters, resolution switch |
| `viewport` | Unified 2D/3D render target with GPU/CPU fallback |
| `gpu` | Runtime-loaded EGL + OpenGL ES renderer |
| `raster` | Pure-Rust z-buffered software rasterizer |
| `framebuffer` | CPU RGBA framebuffer + `Rgb` |
| `mesh` | Indexed `Mesh`, `Vertex`, procedural sphere/cube/cylinder/cone |
| `pixel_art` | Deterministic 3D-render → palette-mapped pixel-art sprite conversion (`ArtClass`, `PixelSprite`, `quantize_render`) |
| `math` | `Vec3`, `Mat4`, perspective/look-at, orbit `Camera` |
| `caps` | Terminal capability, color, and cell-pixel probes |
| `kitty` | Kitty graphics protocol PNG scene presentation with tmux passthrough |
| `time` | `Delta`, `Ticker`, clock helpers |

## Configuration

| Environment variable | Effect |
| --- | --- |
| `TERMFORGE_GPU=0` | Force the CPU renderer for the whole session |
| `TERMFORGE_RESOLUTION=half` | Use classic half-block cells for the whole session |
| `TERMFORGE_GRAPHICS=auto\|kitty\|cell` | Select Kitty graphics presentation or force cell output |
| `TERMFORGE_DEBUG=1` | Start with the `F3` debug overlay visible |
| `TERMFORGE_LOG=1` or `/path` | Write engine diagnostics log |

Legacy `HATCHWICK_*` names are still accepted when the matching `TERMFORGE_*` variable is unset.

`F3` toggles the live metrics overlay at any time.

## Documentation & research

See [`docs/ENGINE.md`](docs/ENGINE.md) for the architecture, input/timing design, terminal graphics research notes, implementation limits, and references. Hosted API docs are on [docs.rs/termforge](https://docs.rs/termforge).

## Projects using Termforge

- [Termagotchi](https://github.com/KakiGit/Termagotchi) — a cozy pixel-art terminal pet powered by Termforge.
- [Termpire](https://github.com/KakiGit/Termpire) — a bullet-heaven survivor game with procedurally generated gear and a 4×3 Depot.

## Showcase: Termagotchi's 3D Studio

<p align="center">
  <img src="assets/studio-3d.png" alt="Termagotchi's 3D Studio: an egg, a child companion, and a crowned adult Spark rendered as low-poly 3D models on gold-rimmed pedestals using 2x2 quadrant blocks in the terminal." width="800">
</p>

[Termagotchi](https://github.com/KakiGit/Termagotchi) runs its whole game on Termforge. Press `V` in Hearth mode to open an interactive 3D Studio that renders your actual companion — current stage, species, and rolled palette — as a chunky low-poly figurine on a gold-rimmed pedestal, using only the public engine API.

- **One renderer for the whole game** — the pixel meadow, Catch the Stars, 3D Studio, and UI scenes share the same `EngineGraphics` context. There is no per-scene graphics switch: the whole game is GPU-accelerated or CPU-rendered, and the whole game uses the same resolution mode.
- **GPU accelerated, with automatic fallback** — headless EGL + OpenGL ES is loaded at runtime. 3D pets are rasterized by the GPU while 2D scenes are uploaded and composited through the same GPU framebuffer. If EGL/GLES or any GPU step fails, the entire game falls back to the pure-Rust software renderer.
- **Real 3D geometry** — procedural low-poly companion meshes for every life stage, with unique crowns for Spark, Dewdrop, and Pebble.
- **HD 2×2 terminal pixels everywhere** — every scene packs 4 pixels per terminal cell using a best-two-colour partition for each 2×2 square. `TERMFORGE_RESOLUTION=half` switches the entire game — 2D and 3D — to classic half-block cells.
- **Mouse and keyboard camera** — drag to orbit and rotate, scroll or `+`/`-` to zoom, WASD/arrows to orbit, `R` to reset, and `V`/`Esc` to return.
- **Smooth presentation that fits the terminal** — in Ghostty/Kitty, Termforge stacks a compact smoothly-scaled background under a crisp native-resolution transparent foreground for 60 fps gradients and subpixel sprite motion even when zoomed far out; WezTerm/Konsole use the single-image Kitty path. In tmux/legacy cell mode it emits compact run-batched ANSI diffs with persistent style caching and adaptive pacing.
- **Works over SSH and tmux** — block-cell rendering needs no image passthrough, and the software renderer keeps the full 3D Studio available without a GPU.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
cargo run --example spin
# Deterministic 3D mesh -> Termforge projection -> pixel-art sprite pipeline
cargo run --release --example sprite_pipeline -- model.tmesh out_dir
```

## License

MIT © KakiGit
