use std::io::{self, Stdout, Write as _};
use std::panic;
use std::sync::Arc;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event as TerminalEvent, KeyEvent,
    KeyboardEnhancementFlags, MouseEvent, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::queue;
use crossterm::style::{
    Attribute, Print, ResetColor, SetAttribute, SetBackgroundColor, SetForegroundColor,
};
use crossterm::terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};

use crate::canvas::Canvas;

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
            .name("hatchwick-input".to_string())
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

/// Owns the full-screen terminal state. Dropping it always restores the cursor,
/// screen, and input mode, including when an error unwinds the program.
pub struct Terminal {
    stdout: Stdout,
    previous: Canvas,
    width: u16,
    height: u16,
    enhanced: bool,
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
                PushKeyboardEnhancementFlags(
                    KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                        | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
                )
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
        })
    }

    /// Present a rendered frame, emitting only the cells that changed since
    /// the previous frame.
    pub fn present(&mut self, frame: Canvas) -> io::Result<()> {
        let width = frame.width().max(0) as u16;
        let height = frame.height().max(0) as u16;
        if (width, height) != (self.width, self.height) {
            self.width = width;
            self.height = height;
            queue!(self.stdout, Clear(ClearType::All))?;
            self.previous = Canvas::new(width, height).without_color();
        }

        let Self {
            stdout,
            previous,
            width: _,
            height: _,
            enhanced: _,
        } = self;
        let old_cells = previous.cells();
        let new_cells = frame.cells();
        let row_len = usize::from(width);

        for y in 0..height {
            for x in 0..width {
                let index = usize::from(y) * row_len + usize::from(x);
                let cell = new_cells[index];
                if cell == old_cells[index] {
                    continue;
                }
                let attribute = if cell.bold {
                    Attribute::Bold
                } else {
                    Attribute::NormalIntensity
                };
                queue!(
                    stdout,
                    MoveTo(x, y),
                    SetForegroundColor(cell.fg),
                    SetBackgroundColor(cell.bg),
                    SetAttribute(attribute),
                    Print(cell.ch)
                )?;
            }
        }
        queue!(stdout, ResetColor, SetAttribute(Attribute::Reset))?;
        stdout.flush()?;
        *previous = frame;
        Ok(())
    }

    /// True when the terminal accepted the Kitty keyboard enhancement protocol.
    pub fn keyboard_enhanced(&self) -> bool {
        self.enhanced
    }

    /// Current terminal size in cells.
    pub fn size(&self) -> io::Result<(u16, u16)> {
        if self.width > 0 && self.height > 0 {
            return Ok((self.width, self.height));
        }
        terminal::size()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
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
