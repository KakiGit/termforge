# Changelog

All notable changes to Termforge are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-18

### Added

- Initial standalone release extracted from Hatchwick.
- `Engine` runtime and `ShellGame` loop with event-timestamp-integrated simulation.
- Dedicated input thread with `TimedInput` queue and legacy/Kitty keyboard support.
- Shared `EngineGraphics` context with one resolution mode and one GPU/CPU backend.
- Runtime-loaded headless EGL + OpenGL ES renderer for 3D meshes and 2D RGBA surfaces.
- Pure-Rust z-buffered software renderer and direct 2D surface fallback.
- HD 2×2 quadrant-cell and classic half-block terminal blitters.
- Procedural mesh primitives, math, framebuffer, terminal capability probing.
- `EngineMetrics`, `F3` debug overlay, and `HATCHWICK_LOG` diagnostics.
- `DirectionInput` concurrent directional holds with legacy terminal diagonal chords.
- Compact style-cached, run-batched terminal presenter with solid-block normalization, quadrant color-orientation optimization, synchronized updates (`DEC 2026`), and `PresentStats` byte/cell metrics in `EngineMetrics` and the F3 overlay.
- Kitty graphics protocol presentation backend with compressed PNG scene images, bilinear upscaling, tmux passthrough, and automatic/forced fallback.
- Adaptive cell fallback pacing driven by presented byte/cell load.
- Interactive 3D mouse-orbit example (`examples/spin.rs`).
