//! Engine runtime: starts the terminal, owns the graphics context, and drives
//! an event-integrated game loop. Games implement [`ShellGame`] and run on top.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, MouseEvent};
use crossterm::style::Color;

use crate::canvas::Canvas;
use crate::time::{Delta, unix_now};

use super::caps::colors_enabled;
use super::graphics::{EngineConfig, EngineGraphics};
use super::terminal::{InputEvent, InputReader, Terminal, TimedInput};

const ABSENCE_GAP: Duration = Duration::from_secs(5);
const MAX_ACTIVE_STEP: Duration = Duration::from_secs(2);
const CELL_BYTES_PER_SECOND: f32 = 10_000_000.0;
const IMAGE_BYTES_PER_SECOND: f32 = 6_000_000.0;
const MAX_FRAME_MS: f32 = 200.0;
const DEBUG_BG: Color = Color::Rgb {
    r: 32,
    g: 24,
    b: 50,
};
const DEBUG_INK: Color = Color::Rgb {
    r: 255,
    g: 216,
    b: 107,
};

/// The game contract consumed by the engine loop.
pub trait ShellGame {
    /// Called once after the terminal and renderer are ready.
    fn on_ready(&mut self, _keyboard_enhanced: bool) {}

    /// Advance simulation by one active frame or an away gap.
    fn update(&mut self, delta: Delta, now: u64);

    fn handle_key(&mut self, key: KeyEvent, now: u64);

    fn handle_mouse(&mut self, mouse: MouseEvent, width: u16, height: u16, now: u64);

    /// Draw one full frame into the engine-owned canvas using the engine's
    /// shared graphics context and resolution mode.
    fn draw(&mut self, canvas: &mut Canvas, graphics: &mut EngineGraphics);

    fn should_quit(&self) -> bool;

    fn poll_interval(&self) -> Duration;
}

/// Live frame, input, and backend metrics exposed for diagnostics and overlays.
#[derive(Debug, Clone, Copy, Default)]
pub struct EngineMetrics {
    pub frames: u64,
    pub fps: f32,
    pub frame_ms: f32,
    pub work_ms: f32,
    pub update_ms: f32,
    pub draw_ms: f32,
    pub present_ms: f32,
    pub input_latency_ms: f32,
    pub max_input_latency_ms: f32,
    pub inputs: u64,
    pub frame_inputs: usize,
    pub bytes_out: usize,
    pub cells_out: usize,
    pub image: bool,
}

impl EngineMetrics {
    pub fn summary(&self) -> String {
        format!(
            "frames={} fps={:.1} frame_ms={:.2} update_ms={:.2} draw_ms={:.2} present_ms={:.2} input_ms={:.2} max_input_ms={:.2} inputs={} bytes_out={} cells_out={} image={}",
            self.frames,
            self.fps,
            self.frame_ms,
            self.update_ms,
            self.draw_ms,
            self.present_ms,
            self.input_latency_ms,
            self.max_input_latency_ms,
            self.inputs,
            self.bytes_out,
            self.cells_out,
            self.image
        )
    }
}

/// Optional diagnostics log enabled with `TERMFORGE_LOG=1` (writes
/// `termforge-engine.log`) or `TERMFORGE_LOG=/path/to/file.log`.
struct EngineLog {
    file: Option<File>,
}

impl EngineLog {
    fn from_env() -> Self {
        let Some(value) = crate::env::string("TERMFORGE_LOG", "HATCHWICK_LOG") else {
            return Self { file: None };
        };
        let lower = value.to_ascii_lowercase();
        if lower.is_empty() || matches!(lower.as_str(), "0" | "off" | "false" | "no") {
            return Self { file: None };
        }
        let path = if matches!(lower.as_str(), "1" | "on" | "true" | "yes") {
            "termforge-engine.log".to_string()
        } else {
            value
        };
        let file = OpenOptions::new().create(true).append(true).open(path).ok();
        Self { file }
    }

    fn line(&mut self, message: impl AsRef<str>) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_millis());
        let _ = writeln!(file, "[{millis}] {}", message.as_ref());
        let _ = file.flush();
    }
}

/// Simulation clock that integrates elapsed active time up to exact input event
/// timestamps and turns wall-clock gaps (suspend/clock jumps) into away time.
struct LoopClock {
    last_wall: SystemTime,
    last_step: Instant,
}

impl LoopClock {
    fn new() -> Self {
        Self {
            last_wall: SystemTime::now(),
            last_step: Instant::now(),
        }
    }

    fn advance_to<G: ShellGame>(&mut self, game: &mut G, target: Instant) {
        let wall = SystemTime::now();
        let wall_gap = wall.duration_since(self.last_wall).unwrap_or_default();
        self.last_wall = wall;
        let now = unix_now();
        if wall_gap >= ABSENCE_GAP {
            self.last_step = Instant::now();
            game.update(Delta::Away(wall_gap), now);
            return;
        }
        let target = target.min(Instant::now());
        if target <= self.last_step {
            return;
        }
        let elapsed = target.saturating_duration_since(self.last_step);
        self.last_step = target;
        game.update(Delta::Active(elapsed.min(MAX_ACTIVE_STEP)), now);
    }
}

/// Started shell engine session. Owns the terminal, input queue, and the single
/// graphics backend/resolution mode used by the whole game.
pub struct Engine {
    terminal: Terminal,
    graphics: EngineGraphics,
}

impl Engine {
    /// Start the engine with configuration from the environment.
    pub fn start() -> io::Result<Self> {
        Self::start_with(EngineConfig::from_env())
    }

    /// Start the engine with explicit configuration.
    pub fn start_with(config: EngineConfig) -> io::Result<Self> {
        let terminal = Terminal::enter()?;
        let graphics = EngineGraphics::new(config);
        Ok(Self { terminal, graphics })
    }

    pub fn graphics(&self) -> &EngineGraphics {
        &self.graphics
    }

    /// Run a game on top of the engine until it asks to quit.
    pub fn run_game<G: ShellGame>(&mut self, game: &mut G) -> io::Result<()> {
        game.on_ready(self.terminal.keyboard_enhanced());
        let mut log = EngineLog::from_env();
        let size = self.terminal.size().unwrap_or((0, 0));
        log.line(format!(
            "engine start mode={} backend={} presentation={} size={}x{} cell_pixels={:?} keyboard_enhanced={}",
            self.graphics.mode().as_str(),
            self.graphics.backend(),
            if self.graphics.image_presentation_enabled() {
                "kitty-graphics"
            } else {
                "cells"
            },
            size.0,
            size.1,
            crate::caps::cell_pixel_size(),
            self.terminal.keyboard_enhanced()
        ));

        let input = InputReader::spawn();
        let mut pending: VecDeque<TimedInput> = VecDeque::new();
        let mut clock = LoopClock::new();
        let mut metrics = EngineMetrics::default();
        let mut debug = env_flag("TERMFORGE_DEBUG", "HATCHWICK_DEBUG");
        let mut had_gpu = self.graphics.is_gpu();
        let mut last_frame_end: Option<Instant> = None;
        let mut last_draw = Instant::now();
        let mut target_interval = Duration::ZERO;
        let mut bytes_ema = 0.0_f32;
        let mut last_image = false;

        loop {
            let next_draw = last_draw + target_interval;
            let mut frame_inputs = 0usize;
            let mut update_total = Duration::ZERO;

            // Process input continuously while waiting for the next draw
            // deadline, so controls stay responsive under adaptive pacing.
            loop {
                while let Some(timed) = input.try_recv() {
                    pending.push_back(timed);
                }
                let process_start = Instant::now();
                while let Some(timed) = pending.pop_front() {
                    clock.advance_to(game, timed.at);
                    if game.should_quit() {
                        break;
                    }
                    let latency = Instant::now()
                        .saturating_duration_since(timed.at)
                        .as_secs_f32()
                        * 1000.0;
                    metrics.input_latency_ms = smooth(metrics.input_latency_ms, latency, 0.2);
                    metrics.max_input_latency_ms = metrics.max_input_latency_ms.max(latency);
                    if is_debug_toggle(&timed.event) {
                        debug = !debug;
                        log.line(format!(
                            "debug overlay {}",
                            if debug { "on" } else { "off" }
                        ));
                    } else {
                        metrics.inputs += 1;
                        frame_inputs += 1;
                        dispatch_event(&mut self.terminal, game, timed.event)?;
                    }
                    if game.should_quit() {
                        break;
                    }
                }
                if game.should_quit() {
                    break;
                }
                clock.advance_to(game, Instant::now());
                update_total += process_start.elapsed();
                if game.should_quit() {
                    break;
                }
                let now = Instant::now();
                if now >= next_draw {
                    break;
                }
                let wait = next_draw.saturating_duration_since(now);
                match input.recv_timeout(wait) {
                    Ok(timed) => pending.push_back(timed),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err(io::Error::new(
                            io::ErrorKind::BrokenPipe,
                            "terminal input reader stopped",
                        ));
                    }
                }
            }
            if game.should_quit() {
                break;
            }
            let update_ms = update_total.as_secs_f32() * 1000.0;

            let (width, height) = self.terminal.size()?;
            let mut canvas = Canvas::new(width, height);
            if !colors_enabled() {
                canvas = canvas.without_color();
            }
            let draw_start = Instant::now();
            let frame_start = draw_start;
            game.draw(&mut canvas, &mut self.graphics);
            if had_gpu && !self.graphics.is_gpu() {
                had_gpu = false;
                log.line(format!(
                    "backend fell back to CPU: {}",
                    self.graphics.backend()
                ));
            }
            let draw_ms = draw_start.elapsed().as_secs_f32() * 1000.0;
            if debug {
                let mut preview = metrics;
                preview.frame_inputs = frame_inputs;
                draw_debug_overlay(&mut canvas, &preview, &self.graphics);
            }
            let present_start = Instant::now();
            let frame = self.graphics.take_scene_frame();
            let present_stats = self.terminal.present(canvas, frame)?;
            let present_ms = present_start.elapsed().as_secs_f32() * 1000.0;

            let frame_end = Instant::now();
            last_draw = frame_start;
            metrics.frames += 1;
            metrics.frame_inputs = frame_inputs;
            metrics.bytes_out = present_stats.bytes;
            metrics.cells_out = present_stats.cells;
            metrics.image = present_stats.image;
            metrics.update_ms = smooth(metrics.update_ms, update_ms, 0.2);
            metrics.draw_ms = smooth(metrics.draw_ms, draw_ms, 0.2);
            metrics.present_ms = smooth(metrics.present_ms, present_ms, 0.2);
            metrics.work_ms = smooth(metrics.work_ms, update_ms + draw_ms + present_ms, 0.2);
            if let Some(previous) = last_frame_end {
                let frame_ms = frame_end.saturating_duration_since(previous).as_secs_f32() * 1000.0;
                metrics.frame_ms = smooth(metrics.frame_ms, frame_ms, 0.15);
                if metrics.frame_ms > 0.0 {
                    metrics.fps = 1000.0 / metrics.frame_ms;
                }
            }
            last_frame_end = Some(frame_end);

            let sample = present_stats.bytes as f32;
            if present_stats.image != last_image {
                bytes_ema = sample;
                last_image = present_stats.image;
            } else {
                bytes_ema = smooth(bytes_ema, sample, 0.2);
            }
            target_interval =
                adaptive_interval(game.poll_interval(), bytes_ema, present_stats.image);
        }

        log.line(format!("engine exit {}", metrics.summary()));
        Ok(())
    }
}

fn adaptive_interval(base: Duration, bytes_ema: f32, image: bool) -> Duration {
    let base_secs = base.as_secs_f32().max(0.001);
    let rate = if image {
        IMAGE_BYTES_PER_SECOND
    } else {
        CELL_BYTES_PER_SECOND
    };
    let budget = (rate * base_secs).max(1.0);
    let factor = (bytes_ema.max(0.0) / budget).max(1.0);
    let base_ms = base_secs * 1000.0;
    let target_ms = (base_ms * factor).clamp(base_ms, MAX_FRAME_MS);
    Duration::from_secs_f32(target_ms / 1000.0)
}

fn smooth(current: f32, sample: f32, alpha: f32) -> f32 {
    if current == 0.0 {
        sample
    } else {
        current + (sample - current) * alpha
    }
}

fn env_flag(name: &str, legacy: &str) -> bool {
    crate::env::string(name, legacy).is_some_and(|value| {
        matches!(
            value.to_ascii_lowercase().as_str(),
            "1" | "on" | "true" | "yes"
        )
    })
}

fn is_debug_toggle(event: &InputEvent) -> bool {
    matches!(
        event,
        InputEvent::Key(key) if key.kind == KeyEventKind::Press && key.code == KeyCode::F(3)
    )
}

fn dispatch_event<G: ShellGame>(
    terminal: &mut Terminal,
    game: &mut G,
    event: InputEvent,
) -> io::Result<()> {
    match event {
        InputEvent::Key(key) => game.handle_key(key, unix_now()),
        InputEvent::Mouse(mouse) => {
            let (width, height) = terminal.size()?;
            game.handle_mouse(mouse, width, height, unix_now());
        }
        InputEvent::Redraw => {}
    }
    Ok(())
}

fn draw_debug_overlay(canvas: &mut Canvas, metrics: &EngineMetrics, graphics: &EngineGraphics) {
    let width = canvas.width();
    let height = canvas.height();
    if width <= 0 || height <= 0 {
        return;
    }
    let backend = if graphics.is_gpu() { "GPU" } else { "CPU" };
    let full = format!(
        " DBG {:.0}fps {:.1}ms | upd {:.1} draw {:.1} out {:.1} {}KB/{}c | input {:.1}ms x{} | {} {} | F3 ",
        metrics.fps,
        metrics.frame_ms,
        metrics.update_ms,
        metrics.draw_ms,
        metrics.present_ms,
        metrics.bytes_out as f32 / 1024.0,
        metrics.cells_out,
        metrics.input_latency_ms,
        metrics.frame_inputs,
        backend,
        graphics.mode().as_str(),
    );
    let compact = format!(
        " DBG {:.0}fps {:.1}ms d{:.1} p{:.1} {:.0}KB {:.0}c in{:.1} | {} {} | F3 ",
        metrics.fps,
        metrics.frame_ms,
        metrics.draw_ms,
        metrics.present_ms,
        metrics.bytes_out as f32 / 1024.0,
        metrics.cells_out,
        metrics.input_latency_ms,
        backend,
        graphics.mode().as_str(),
    );
    let line = if width as usize >= full.chars().count() {
        full
    } else {
        compact
    };
    let clipped: String = line.chars().take(width.max(0) as usize).collect();
    canvas.fill_rect(0, height - 1, width, 1, ' ', DEBUG_INK, DEBUG_BG);
    canvas.text_on(0, height - 1, &clipped, DEBUG_INK, DEBUG_BG, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_ema_starts_from_first_sample() {
        assert_eq!(smooth(0.0, 12.0, 0.2), 12.0);
        assert!((smooth(10.0, 20.0, 0.2) - 12.0).abs() < 1e-4);
    }

    struct RecordingGame {
        deltas: Vec<f64>,
    }

    impl ShellGame for RecordingGame {
        fn update(&mut self, delta: Delta, _now: u64) {
            if let Delta::Active(duration) = delta {
                self.deltas.push(duration.as_secs_f64());
            }
        }
        fn handle_key(&mut self, _key: KeyEvent, _now: u64) {}
        fn handle_mouse(&mut self, _mouse: MouseEvent, _width: u16, _height: u16, _now: u64) {}
        fn draw(&mut self, _canvas: &mut Canvas, _graphics: &mut EngineGraphics) {}
        fn should_quit(&self) -> bool {
            false
        }
        fn poll_interval(&self) -> Duration {
            Duration::from_millis(16)
        }
    }

    #[test]
    fn simulator_splits_elapsed_time_at_event_timestamps() {
        let base = Instant::now()
            .checked_sub(Duration::from_millis(500))
            .expect("instant has history");
        let mut clock = LoopClock {
            last_wall: SystemTime::now(),
            last_step: base,
        };
        let mut game = RecordingGame { deltas: Vec::new() };
        clock.advance_to(&mut game, base + Duration::from_millis(50));
        clock.advance_to(&mut game, base + Duration::from_millis(130));
        assert_eq!(game.deltas.len(), 2);
        assert!((game.deltas[0] - 0.05).abs() < 1e-3);
        assert!((game.deltas[1] - 0.08).abs() < 1e-3);
    }

    #[test]
    fn debug_toggle_only_matches_f3_press() {
        let press = InputEvent::Key(KeyEvent::new(
            KeyCode::F(3),
            crossterm::event::KeyModifiers::NONE,
        ));
        assert!(is_debug_toggle(&press));
        let mut release = KeyEvent::new(KeyCode::F(3), crossterm::event::KeyModifiers::NONE);
        release.kind = KeyEventKind::Release;
        assert!(!is_debug_toggle(&InputEvent::Key(release)));
    }
    #[test]
    fn adaptive_pacing_scales_with_output_load_and_backend() {
        let base = Duration::from_millis(16);
        let idle = adaptive_interval(base, 1_000.0, false);
        assert!((idle.as_secs_f32() - base.as_secs_f32()).abs() < 1e-4);
        let normal_cells = adaptive_interval(base, 90_000.0, false);
        assert!((normal_cells.as_secs_f32() - base.as_secs_f32()).abs() < 1e-4);
        let heavy_cells = adaptive_interval(base, 250_000.0, false);
        assert!(heavy_cells > base);
        let heavy_image = adaptive_interval(base, 90_000.0, true);
        assert!((heavy_image.as_secs_f32() - base.as_secs_f32()).abs() < 1e-4);
        let capped = adaptive_interval(base, 1_000_000_000.0, false);
        assert!((capped.as_secs_f32() - 0.2).abs() < 1e-4);
    }
}
