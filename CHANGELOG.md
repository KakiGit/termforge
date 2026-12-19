# Changelog

All notable changes to Termforge are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/).

## [0.1.2] - 2026-12-19

### Fixed

- Improved cell-mode frame rate in tmux, podman/container exec, and SSH sessions by raising the adaptive cell-output budget from 1.2 MB/s to 10 MB/s. Heavy frames still slow down smoothly instead of flooding slow terminals.

## [0.1.1] - 2026-12-19

### Fixed

- Terminal size is now queried live on every frame instead of returning the last presented dimensions. Resizing the terminal now redraws the game at the new cell size immediately.

## [0.1.0] - 2026-12-18

### Added

- Initial standalone release extracted from Termagotchi.
- `Engine` runtime and `ShellGame` loop with event-timestamp-integrated simulation.
- Dedicated input thread with `TimedInput` queue and legacy/Kitty keyboard support.
- Shared `EngineGraphics` context with one resolution mode and one GPU/CPU backend.
- Runtime-loaded headless EGL + OpenGL ES renderer for 3D meshes and 2D RGBA surfaces.
- Pure-Rust z-buffered software renderer and direct 2D surface fallback.
- HD 2×2 quadrant-cell and classic half-block terminal blitters.
- Procedural mesh primitives, math, framebuffer, terminal capability probing.
- `EngineMetrics`, `F3` debug overlay, and `TERMFORGE_LOG` diagnostics.
- `DirectionInput` concurrent directional holds with legacy terminal diagonal chords.
- Compact style-cached, run-batched terminal presenter with solid-block normalization, quadrant color-orientation optimization, synchronized updates (`DEC 2026`), and `PresentStats` byte/cell metrics in `EngineMetrics` and the F3 overlay.
- Kitty graphics protocol presentation backend with compressed PNG scene images, tmux passthrough, and automatic/forced fallback.
- Adaptive cell fallback pacing driven by presented byte/cell load.
- Interactive 3D mouse-orbit example (`examples/spin.rs`).
- High-performance Kitty image pipeline: Up-filtered PNG encoding, table-driven CRC32, direct RGB/RGBA `SceneImage` buffers, layered `SceneFrame` presentation with terminal-scaled smooth backgrounds and transparent native foregrounds, and `queue_scene_image` / `queue_scene_layers` direct dispatch for CPU-composed 2D surfaces.
- Palette-preserving HD quadrant encoder that avoids averaged in-between colors on pixel-art edges.
