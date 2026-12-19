use std::io::{self, Stdout, Write as _};
use std::panic;
use std::sync::Arc;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event as TerminalEvent, KeyEvent,
    KeyboardEnhancementFlags, MouseEvent, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::queue;
use crossterm::style::{Attribute, Color, ResetColor, SetAttribute};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};

use crate::canvas::Canvas;
use crate::kitty::{self, SceneFrame};

static PANIC_HOOK: Once = Once::new();

/// One decoded input or redraw event from the terminal.
#[derive(Debug, Clone)]
pub enum InputEvent {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Redraw,
}

/// An input event stamped with the instant it was read from the terminal.
#[derive(Debug, Clone)]
pub struct TimedInput {
    pub event: InputEvent,
    pub at: Instant,
}

/// Dedicated terminal input reader.
///
/// Reading input on its own thread keeps the terminal input queue drained even
/// while the main thread is rendering a frame, writing the previous frame, or
/// waiting on a GPU readback. Events carry their arrival timestamp so the
/// engine loop can integrate simulation time accurately between key events.
pub struct InputReader {
    rx: Receiver<TimedInput>,
    shutdown: Arc<AtomicBool>,
}

impl InputReader {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel();
        let shutdown = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&shutdown);
        thread::Builder::new()
            .name("termforge-input".to_string())
            .spawn(move || read_loop(tx, stop))
            .ok();
        Self { rx, shutdown }
    }

    pub fn try_recv(&self) -> Option<TimedInput> {
        self.rx.try_recv().ok()
    }

    pub fn recv_timeout(&self, timeout: Duration) -> Result<TimedInput, RecvTimeoutError> {
        self.rx.recv_timeout(timeout)
    }
}

impl Drop for InputReader {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
    }
}

fn read_loop(tx: Sender<TimedInput>, shutdown: Arc<AtomicBool>) {
    loop {
        if shutdown.load(Ordering::Relaxed) {
            break;
        }
        match event::poll(Duration::from_millis(50)) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(_) => break,
        }
        match event::read() {
            Ok(TerminalEvent::Key(key)) => {
                let input = TimedInput {
                    event: InputEvent::Key(key),
                    at: Instant::now(),
                };
                if tx.send(input).is_err() {
                    break;
                }
            }
            Ok(TerminalEvent::Mouse(mouse)) => {
                let input = TimedInput {
                    event: InputEvent::Mouse(mouse),
                    at: Instant::now(),
                };
                if tx.send(input).is_err() {
                    break;
                }
            }
            Ok(TerminalEvent::Resize(_, _)) => {
                let input = TimedInput {
                    event: InputEvent::Redraw,
                    at: Instant::now(),
                };
                if tx.send(input).is_err() {
                    break;
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
}

/// Statistics for one presented frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PresentStats {
    pub bytes: usize,
    pub cells: usize,
    pub runs: usize,
    pub image: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StyleState {
    fg: Color,
    bg: Color,
    bold: bool,
}

impl Default for StyleState {
    fn default() -> Self {
        Self {
            fg: Color::Reset,
            bg: Color::Reset,
            bold: false,
        }
    }
}

/// Owns the full-screen terminal state. Dropping it always restores the cursor,
/// screen, and input mode, including when an error unwinds the program.
pub struct Terminal {
    stdout: Stdout,
    previous: Canvas,
    width: u16,
    height: u16,
    enhanced: bool,
    style: StyleState,
    image_active: bool,
}

impl Terminal {
    pub fn enter() -> io::Result<Self> {
        install_panic_hook();
        terminal::enable_raw_mode().map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("this game needs an interactive terminal ({error})"),
            )
        })?;
        let mut stdout = io::stdout();
        if let Err(error) = execute!(stdout, EnterAlternateScreen, EnableMouseCapture, Hide) {
            let _ = execute!(stdout, DisableMouseCapture, LeaveAlternateScreen);
            let _ = terminal::disable_raw_mode();
            return Err(error);
        }
        let mut enhanced = terminal::supports_keyboard_enhancement().unwrap_or(false);
        if enhanced
            && execute!(
                stdout,
                PushKeyboardEnhancementFlags(keyboard_enhancement_flags())
            )
            .is_err()
        {
            enhanced = false;
        }
        Ok(Self {
            stdout,
            previous: Canvas::new(0, 0).without_color(),
            width: 0,
            height: 0,
            enhanced,
            style: StyleState::default(),
            image_active: false,
        })
    }

    /// Present a rendered frame, emitting only cells that changed since the
    /// previous frame with a compact, style-cached ANSI diff.
    ///
    /// The encoder groups changed cells into horizontal runs, remembers the
    /// terminal's current SGR state across cells and frames, normalizes solid
    /// block cells to background-only spaces, chooses the cheaper color
    /// orientation for two-color quadrant glyphs, and wraps updates in
    /// synchronized-output markers so terminals present whole frames cleanly.
    pub fn present(
        &mut self,
        frame: Canvas,
        image: Option<SceneFrame>,
    ) -> io::Result<PresentStats> {
        let width = frame.width().max(0) as u16;
        let height = frame.height().max(0) as u16;
        let mut output = Vec::new();
        let mut opened = false;
        let mut style = self.style;

        if (width, height) != (self.width, self.height) {
            self.width = width;
            self.height = height;
            output.extend_from_slice(b"\x1b[?2026h\x1b[0m\x1b[2J\x1b[H");
            opened = true;
            style = StyleState::default();
            self.previous = Canvas::new(width, height).without_color();
        }

        let mut body = Vec::new();
        let mut stats = PresentStats::default();
        encode_diff(
            &self.previous,
            &frame,
            width,
            height,
            &mut style,
            &mut body,
            &mut stats,
        );
        if !body.is_empty() {
            if !opened {
                output.extend_from_slice(b"\x1b[?2026h");
                opened = true;
            }
            output.extend_from_slice(&body);
        }
        if image.is_some() || self.image_active {
            if !opened {
                output.extend_from_slice(b"\x1b[?2026h");
                opened = true;
            }
            if let Some(scene) = image {
                kitty::push_scene_frame(&mut output, &scene, self.image_active);
                self.image_active = true;
                stats.image = true;
            } else {
                kitty::push_delete_image(&mut output);
                self.image_active = false;
            }
        }
        if opened {
            output.extend_from_slice(b"\x1b[?2026l");
        }
        if output.is_empty() {
            return Ok(stats);
        }
        stats.bytes = output.len();
        self.stdout.write_all(&output)?;
        self.stdout.flush()?;
        self.style = style;
        self.previous = frame;
        Ok(stats)
    }

    /// True when the terminal accepted the Kitty keyboard enhancement protocol.
    pub fn keyboard_enhanced(&self) -> bool {
        self.enhanced
    }

    /// Current terminal size in cells, queried live so resizes take effect on
    /// the next frame. The cached `width`/`height` track only the last
    /// presented frame for diffing and screen-clear detection.
    pub fn size(&self) -> io::Result<(u16, u16)> {
        terminal::size()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if self.image_active {
            let mut delete = Vec::new();
            kitty::push_delete_image(&mut delete);
            let _ = self.stdout.write_all(&delete);
        }
        if self.enhanced {
            let _ = queue!(self.stdout, PopKeyboardEnhancementFlags);
        }
        let _ = queue!(
            self.stdout,
            ResetColor,
            SetAttribute(Attribute::Reset),
            DisableMouseCapture,
            Show,
            LeaveAlternateScreen
        );
        let _ = self.stdout.flush();
        let _ = terminal::disable_raw_mode();
    }
}

/// Keyboard protocol flags requested from terminals that support progressive
/// enhancement. Plain-text keys such as `a` and `d` only report repeat and
/// release events when they are encoded as escape codes too.
fn keyboard_enhancement_flags() -> KeyboardEnhancementFlags {
    KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
        | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
        | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES
}

const QUADRANT_GLYPHS: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];

#[allow(clippy::too_many_arguments)]
fn encode_diff(
    previous: &Canvas,
    frame: &Canvas,
    width: u16,
    height: u16,
    style: &mut StyleState,
    out: &mut Vec<u8>,
    stats: &mut PresentStats,
) {
    let old = previous.cells();
    let new = frame.cells();
    let row_len = usize::from(width);
    for y in 0..height {
        let row = usize::from(y) * row_len;
        let mut x = 0usize;
        while x < usize::from(width) {
            while x < usize::from(width) && new[row + x] == old[row + x] {
                x += 1;
            }
            if x >= usize::from(width) {
                break;
            }
            let run_start = x;
            while x < usize::from(width) && new[row + x] != old[row + x] {
                x += 1;
            }
            write_move(out, run_start as u16, y);
            stats.runs += 1;
            for cell in &new[row + run_start..row + x] {
                stats.cells += 1;
                let (ch, fg, bg, bold) = prepare_cell(*cell, *style);
                write_style(out, style, fg, bg, bold);
                let mut encoded = [0u8; 4];
                out.extend_from_slice(ch.encode_utf8(&mut encoded).as_bytes());
            }
        }
    }
}

fn prepare_cell(cell: crate::canvas::Cell, style: StyleState) -> (char, Color, Color, bool) {
    if cell.ch == ' ' {
        return (' ', style.fg, cell.bg, false);
    }
    if cell.fg == cell.bg && is_block_glyph(cell.ch) {
        return (' ', style.fg, cell.bg, false);
    }
    if let Some(mask) = quadrant_mask(cell.ch) {
        let swapped = 15 - mask;
        let normal_cost = u8::from(cell.fg != style.fg) + u8::from(cell.bg != style.bg);
        let swap_cost = u8::from(cell.bg != style.fg) + u8::from(cell.fg != style.bg);
        if swap_cost < normal_cost {
            return (
                QUADRANT_GLYPHS[swapped as usize],
                cell.bg,
                cell.fg,
                cell.bold,
            );
        }
    }
    (cell.ch, cell.fg, cell.bg, cell.bold)
}

fn is_block_glyph(ch: char) -> bool {
    matches!(ch, '▀' | '▄' | '█') || quadrant_mask(ch).is_some()
}

fn quadrant_mask(ch: char) -> Option<u8> {
    match ch {
        ' ' => Some(0),
        '▘' => Some(1),
        '▝' => Some(2),
        '▀' => Some(3),
        '▖' => Some(4),
        '▌' => Some(5),
        '▞' => Some(6),
        '▛' => Some(7),
        '▗' => Some(8),
        '▚' => Some(9),
        '▐' => Some(10),
        '▜' => Some(11),
        '▄' => Some(12),
        '▙' => Some(13),
        '▟' => Some(14),
        '█' => Some(15),
        _ => None,
    }
}

fn write_move(out: &mut Vec<u8>, x: u16, y: u16) {
    let _ = write!(out, "\x1b[{};{}H", y.saturating_add(1), x.saturating_add(1));
}

fn write_style(out: &mut Vec<u8>, style: &mut StyleState, fg: Color, bg: Color, bold: bool) {
    let fg_changed = fg != style.fg;
    let bg_changed = bg != style.bg;
    let bold_changed = bold != style.bold;
    if !fg_changed && !bg_changed && !bold_changed {
        return;
    }
    out.extend_from_slice(b"\x1b[");
    let mut first = true;
    if bold_changed {
        push_sgr_separator(out, &mut first);
        out.extend_from_slice(if bold { b"1" } else { b"22" });
        style.bold = bold;
    }
    if fg_changed {
        push_sgr_separator(out, &mut first);
        write_color(out, fg, false);
        style.fg = fg;
    }
    if bg_changed {
        push_sgr_separator(out, &mut first);
        write_color(out, bg, true);
        style.bg = bg;
    }
    out.push(b'm');
}

fn push_sgr_separator(out: &mut Vec<u8>, first: &mut bool) {
    if !*first {
        out.push(b';');
    }
    *first = false;
}

fn write_color(out: &mut Vec<u8>, color: Color, background: bool) {
    let basic = match (color, background) {
        (Color::Reset, false) => Some("39"),
        (Color::Reset, true) => Some("49"),
        (Color::Black, false) => Some("30"),
        (Color::Black, true) => Some("40"),
        (Color::DarkRed, false) => Some("31"),
        (Color::DarkRed, true) => Some("41"),
        (Color::DarkGreen, false) => Some("32"),
        (Color::DarkGreen, true) => Some("42"),
        (Color::DarkYellow, false) => Some("33"),
        (Color::DarkYellow, true) => Some("43"),
        (Color::DarkBlue, false) => Some("34"),
        (Color::DarkBlue, true) => Some("44"),
        (Color::DarkMagenta, false) => Some("35"),
        (Color::DarkMagenta, true) => Some("45"),
        (Color::DarkCyan, false) => Some("36"),
        (Color::DarkCyan, true) => Some("46"),
        (Color::Grey, false) => Some("37"),
        (Color::Grey, true) => Some("47"),
        (Color::DarkGrey, false) => Some("90"),
        (Color::DarkGrey, true) => Some("100"),
        (Color::Red, false) => Some("91"),
        (Color::Red, true) => Some("101"),
        (Color::Green, false) => Some("92"),
        (Color::Green, true) => Some("102"),
        (Color::Yellow, false) => Some("93"),
        (Color::Yellow, true) => Some("103"),
        (Color::Blue, false) => Some("94"),
        (Color::Blue, true) => Some("104"),
        (Color::Magenta, false) => Some("95"),
        (Color::Magenta, true) => Some("105"),
        (Color::Cyan, false) => Some("96"),
        (Color::Cyan, true) => Some("106"),
        (Color::White, false) => Some("97"),
        (Color::White, true) => Some("107"),
        (Color::Rgb { r, g, b }, false) => {
            let _ = write!(out, "38;2;{r};{g};{b}");
            None
        }
        (Color::Rgb { r, g, b }, true) => {
            let _ = write!(out, "48;2;{r};{g};{b}");
            None
        }
        (Color::AnsiValue(value), false) => {
            let _ = write!(out, "38;5;{value}");
            None
        }
        (Color::AnsiValue(value), true) => {
            let _ = write!(out, "48;5;{value}");
            None
        }
    };
    if let Some(code) = basic {
        out.extend_from_slice(code.as_bytes());
    }
}

fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let _ = terminal::disable_raw_mode();
            let mut stdout = io::stdout();
            let _ = execute!(
                stdout,
                ResetColor,
                SetAttribute(Attribute::Reset),
                DisableMouseCapture,
                Show,
                LeaveAlternateScreen
            );
            previous(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Canvas;
    use crossterm::style::Color;

    fn cell(ch: char, fg: Color, bg: Color) -> crate::canvas::Cell {
        crate::canvas::Cell {
            ch,
            fg,
            bg,
            bold: false,
        }
    }

    #[test]
    fn solid_block_normalizes_to_background_only_space() {
        let red = Color::Rgb { r: 255, g: 0, b: 0 };
        let style = StyleState::default();
        let (ch, fg, bg, _) = prepare_cell(cell('█', red, red), style);
        assert_eq!(ch, ' ');
        assert_eq!(fg, style.fg);
        assert_eq!(bg, red);
    }

    #[test]
    fn quadrant_orientation_picks_cached_color_first() {
        let red = Color::Rgb { r: 255, g: 0, b: 0 };
        let blue = Color::Rgb { r: 0, g: 0, b: 255 };
        let style = StyleState {
            fg: blue,
            bg: Color::Reset,
            bold: false,
        };
        let (ch, fg, bg, _) = prepare_cell(cell('▀', red, blue), style);
        // Swapped: blue becomes foreground (no change) and the glyph inverts.
        assert_eq!(ch, '▄');
        assert_eq!(fg, blue);
        assert_eq!(bg, red);
    }

    #[test]
    fn style_encoder_emits_only_changed_attributes() {
        let mut out = Vec::new();
        let mut style = StyleState::default();
        let red = Color::Rgb { r: 255, g: 0, b: 0 };
        write_style(&mut out, &mut style, red, Color::Reset, false);
        let first_len = out.len();
        write_style(&mut out, &mut style, red, Color::Reset, false);
        assert_eq!(out.len(), first_len);
        assert_eq!(style.fg, red);
        assert!(String::from_utf8_lossy(&out).contains("38;2;255;0;0"));
    }

    #[test]
    fn keyboard_enhancement_requests_event_types_for_text_keys() {
        let flags = keyboard_enhancement_flags();
        assert!(flags.contains(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES));
        assert!(flags.contains(KeyboardEnhancementFlags::REPORT_EVENT_TYPES));
        assert!(flags.contains(KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES));
    }

    #[test]
    fn unchanged_canvas_encodes_no_output() {
        let canvas = Canvas::new(4, 2);
        let mut style = StyleState::default();
        let mut out = Vec::new();
        let mut stats = PresentStats::default();
        encode_diff(&canvas, &canvas, 4, 2, &mut style, &mut out, &mut stats);
        assert!(out.is_empty());
        assert_eq!(stats.cells, 0);
    }
}
