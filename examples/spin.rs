//! Minimal 3D scene built with Termforge.
//!
//! Run with:
//! `cargo run --example spin`
//!
//! Drag with the left mouse button to orbit, scroll to zoom, press Q to quit.

use std::io::{self, Stdout, Write};
use std::time::{Duration, Instant};

use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, MouseButton,
    MouseEventKind,
};
use crossterm::execute;
use crossterm::queue;
use crossterm::style::{
    Attribute, Color, Print, ResetColor, SetAttribute, SetBackgroundColor, SetForegroundColor,
};
use crossterm::terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};

use termforge::{Camera, Canvas, Cell, Mat4, Mesh, PixelMode, Rgb, Vec3, Viewport};

const HEADER_BG: Color = Color::Rgb {
    r: 18,
    g: 14,
    b: 36,
};
const HEADER_INK: Color = Color::Rgb {
    r: 255,
    g: 216,
    b: 107,
};
const HINT_BG: Color = Color::Rgb {
    r: 36,
    g: 27,
    b: 56,
};

struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableMouseCapture,
            Show,
            LeaveAlternateScreen
        );
        let _ = terminal::disable_raw_mode();
    }
}

struct Orbit {
    yaw: f32,
    pitch: f32,
    distance: f32,
    dragging: bool,
    last: (u16, u16),
    spinning: bool,
    started: Instant,
}

impl Orbit {
    fn new() -> Self {
        Self {
            yaw: 0.3,
            pitch: 0.25,
            distance: 5.2,
            dragging: false,
            last: (0, 0),
            spinning: true,
            started: Instant::now(),
        }
    }

    fn camera(&self) -> Camera {
        let spin = if self.spinning {
            self.started.elapsed().as_secs_f32() * 0.55
        } else {
            0.0
        };
        Camera {
            yaw: self.yaw + spin,
            pitch: self.pitch,
            distance: self.distance,
            target: Vec3::ZERO,
            fov_y: 0.72,
        }
    }

    fn mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) {
        match kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.dragging = true;
                self.last = (column, row);
            }
            MouseEventKind::Drag(MouseButton::Left) if self.dragging => {
                let dx = f32::from(column) - f32::from(self.last.0);
                let dy = f32::from(row) - f32::from(self.last.1);
                self.yaw -= dx * 0.035;
                self.pitch = (self.pitch + dy * 0.028).clamp(-0.2, 1.25);
                self.last = (column, row);
            }
            MouseEventKind::Up(MouseButton::Left) => self.dragging = false,
            MouseEventKind::ScrollUp => self.distance = (self.distance * 0.92).max(2.5),
            MouseEventKind::ScrollDown => self.distance = (self.distance * 1.08).min(9.0),
            _ => {}
        }
    }
}

fn main() -> io::Result<()> {
    terminal::enable_raw_mode()?;
    let _restore = Restore;
    let mut out = io::stdout();
    execute!(out, EnterAlternateScreen, EnableMouseCapture, Hide)?;

    let mesh = crystal_mesh();
    let mut orbit = Orbit::new();
    let mut viewport: Option<Viewport> = None;
    let mut previous: Vec<Cell> = Vec::new();

    loop {
        if event::poll(Duration::from_millis(16))? {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                    KeyCode::Char('q' | 'Q') | KeyCode::Esc => break,
                    KeyCode::Char(' ') => orbit.spinning = !orbit.spinning,
                    KeyCode::Char('r' | 'R') => orbit = Orbit::new(),
                    _ => {}
                },
                Event::Mouse(mouse) => orbit.mouse(mouse.kind, mouse.column, mouse.row),
                _ => {}
            }
        }

        let (width, height) = terminal::size()?;
        let view_rows = height.saturating_sub(2).max(1);
        let active = viewport.get_or_insert_with(|| {
            Viewport::new(i32::from(width), i32::from(view_rows), PixelMode::Quadrant)
        });
        active.resize(i32::from(width), i32::from(view_rows), PixelMode::Quadrant);
        active.render(&mesh, &orbit.camera(), Rgb::hex(0x15112B));

        let mut canvas = Canvas::new(width, height);
        active.blit(&mut canvas, 0, 1);
        let header = format!(
            " ✦ SHELL ENGINE · {} · drag orbit · wheel zoom · space spin · Q quit",
            active.backend().short_label()
        );
        canvas.fill_rect(0, 0, canvas.width(), 1, ' ', HEADER_INK, HEADER_BG);
        let header = truncate(&header, width as usize);
        canvas.text_on(1, 0, &header, HEADER_BG, HEADER_INK, true);
        canvas.fill_rect(
            0,
            canvas.height() - 1,
            canvas.width(),
            1,
            ' ',
            Color::Reset,
            HINT_BG,
        );

        draw_diff(&mut out, &mut previous, &canvas)?;
    }
    Ok(())
}

fn truncate(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn crystal_mesh() -> Mesh {
    let mut mesh = Mesh::new();
    mesh.merge(&Mesh::sphere(
        Vec3::ZERO,
        Vec3::new(0.82, 0.9, 0.82),
        Rgb::hex(0x9B8CFF),
        28,
        18,
    ));
    mesh.merge(&Mesh::sphere(
        Vec3::new(0.0, 0.8, 0.0),
        Vec3::new(0.35, 0.55, 0.35),
        Rgb::hex(0x8FE3D1),
        20,
        14,
    ));
    let ring = Mesh::cylinder(Vec3::ZERO, 1.5, 0.07, Rgb::hex(0xFFD86B), 40)
        .rotated(Mat4::rotation_x(1.1))
        .rotated(Mat4::rotation_z(0.18));
    mesh.merge(&ring);
    mesh.merge(&Mesh::sphere(
        Vec3::new(1.25, 0.0, 0.0),
        Vec3::new(0.16, 0.16, 0.16),
        Rgb::hex(0xFFB7D5),
        16,
        10,
    ));
    mesh
}

fn draw_diff(out: &mut Stdout, previous: &mut Vec<Cell>, canvas: &Canvas) -> io::Result<()> {
    let cells = canvas.cells();
    if previous.len() != cells.len() {
        previous.clear();
        previous.resize(cells.len(), Cell::default());
        queue!(out, Clear(ClearType::All))?;
    }
    let row_len = canvas.width() as usize;
    for (index, cell) in cells.iter().enumerate() {
        if previous[index] == *cell {
            continue;
        }
        let x = (index % row_len) as u16;
        let y = (index / row_len) as u16;
        let attribute = if cell.bold {
            Attribute::Bold
        } else {
            Attribute::NormalIntensity
        };
        queue!(
            out,
            MoveTo(x, y),
            SetForegroundColor(cell.fg),
            SetBackgroundColor(cell.bg),
            SetAttribute(attribute),
            Print(cell.ch)
        )?;
        previous[index] = *cell;
    }
    queue!(out, ResetColor, SetAttribute(Attribute::Reset))?;
    out.flush()
}
