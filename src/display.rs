//! Convert an engine framebuffer into terminal cells.
//!
//! * Half-block cells pack 1×2 pixels per cell (maximum compatibility).
//! * Quadrant-block cells pack 2×2 pixels per cell (double horizontal detail).
//!   Each cell picks the best two-colour partition of its four pixels.

use crossterm::style::Color;

use crate::canvas::Canvas;

use super::framebuffer::{Framebuffer, Rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PixelMode {
    HalfBlock,
    #[default]
    Quadrant,
}

impl PixelMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HalfBlock => "half-block",
            Self::Quadrant => "HD 2×2",
        }
    }

    /// Pixels per terminal cell horizontally (vertical is always 2).
    pub fn horizontal_scale(self) -> i32 {
        match self {
            Self::HalfBlock => 1,
            Self::Quadrant => 2,
        }
    }

    /// Framebuffer pixel dimensions for a rectangle measured in terminal cells.
    pub fn pixel_size(self, cells_width: i32, cells_height: i32) -> (i32, i32) {
        (
            cells_width.max(1) * self.horizontal_scale(),
            cells_height.max(1) * 2,
        )
    }

    /// Whole-game resolution switch, read once by the engine at startup.
    /// Defaults to HD quadrant cells; `TERMFORGE_RESOLUTION=half` opts out.
    pub fn from_env() -> Self {
        let value = crate::env::string("TERMFORGE_RESOLUTION", "HATCHWICK_RESOLUTION")
            .unwrap_or_default()
            .to_ascii_lowercase();
        match value.as_str() {
            "half" | "half-block" | "halfblock" | "classic" | "1" => Self::HalfBlock,
            _ => Self::Quadrant,
        }
    }
}

pub fn blit(framebuffer: &Framebuffer, canvas: &mut Canvas, ox: i32, oy: i32, mode: PixelMode) {
    match mode {
        PixelMode::HalfBlock => blit_halfblock(framebuffer, canvas, ox, oy),
        PixelMode::Quadrant => blit_quadrant(framebuffer, canvas, ox, oy),
    }
}

pub fn blit_halfblock(framebuffer: &Framebuffer, canvas: &mut Canvas, ox: i32, oy: i32) {
    for y in (0..framebuffer.height()).step_by(2) {
        for x in 0..framebuffer.width() {
            let top = framebuffer.get(x, y).unwrap_or_default();
            let bottom = framebuffer.get(x, y + 1).unwrap_or(top);
            canvas.paint(
                ox + x,
                oy + y / 2,
                '▀',
                to_color(top),
                to_color(bottom),
                false,
            );
        }
    }
}

pub fn blit_quadrant(framebuffer: &Framebuffer, canvas: &mut Canvas, ox: i32, oy: i32) {
    const GLYPHS: [char; 16] = [
        ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
    ];
    let cells_x = (framebuffer.width() + 1) / 2;
    let cells_y = (framebuffer.height() + 1) / 2;
    for cy in 0..cells_y {
        for cx in 0..cells_x {
            let x = cx * 2;
            let y = cy * 2;
            let pixels = [
                framebuffer.get(x, y).unwrap_or_default(),
                framebuffer.get(x + 1, y).unwrap_or_default(),
                framebuffer.get(x, y + 1).unwrap_or_default(),
                framebuffer.get(x + 1, y + 1).unwrap_or_default(),
            ];
            let (mask, fg, bg) = best_partition(pixels);
            canvas.paint(
                ox + cx,
                oy + cy,
                GLYPHS[mask as usize],
                to_color(fg),
                to_color(bg),
                false,
            );
        }
    }
}

fn best_partition(pixels: [Rgb; 4]) -> (u8, Rgb, Rgb) {
    if pixels.windows(2).all(|pair| pair[0] == pair[1]) {
        return (15, pixels[0], pixels[0]);
    }
    // Only use colors that actually exist in the 2x2 block. Averaging a
    // cluster invents muddy in-between colors that read as semi-transparent
    // artifacts around crisp pixel art.
    let mut best = (15, pixels[0], pixels[0]);
    let mut best_error = i32::MAX;
    for (fg_index, &fg) in pixels.iter().enumerate() {
        for (bg_index, &bg) in pixels.iter().enumerate() {
            if fg_index == bg_index || fg == bg {
                continue;
            }
            let mut mask = 0u8;
            let mut error = 0i32;
            for (index, &pixel) in pixels.iter().enumerate() {
                let fg_error = channel_error(pixel, fg);
                let bg_error = channel_error(pixel, bg);
                if fg_error <= bg_error {
                    mask |= 1 << index;
                    error += fg_error;
                } else {
                    error += bg_error;
                }
            }
            if error >= best_error {
                continue;
            }
            best_error = error;
            best = match mask {
                0 => (15, bg, bg),
                15 => (15, fg, fg),
                _ => (mask, fg, bg),
            };
        }
    }
    best
}
fn channel_error(a: Rgb, b: Rgb) -> i32 {
    let dr = i32::from(a.r) - i32::from(b.r);
    let dg = i32::from(a.g) - i32::from(b.g);
    let db = i32::from(a.b) - i32::from(b.b);
    dr * dr + dg * dg + db * db
}

fn to_color(rgb: Rgb) -> Color {
    Color::Rgb {
        r: rgb.r,
        g: rgb.g,
        b: rgb.b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadrant_blit_keeps_four_pixel_detail() {
        let mut fb = Framebuffer::new(2, 2, Rgb::new(0, 0, 0));
        fb.set(0, 0, Rgb::new(255, 0, 0));
        fb.set(1, 0, Rgb::new(0, 255, 0));
        fb.set(0, 1, Rgb::new(0, 0, 255));
        fb.set(1, 1, Rgb::new(255, 255, 255));
        let mut canvas = Canvas::new(1, 1);
        blit_quadrant(&fb, &mut canvas, 0, 0);
        let cell = canvas.get(0, 0).unwrap();
        assert_ne!(cell.ch, ' ');
        assert!(matches!(cell.fg, Color::Rgb { .. }));
    }

    #[test]
    fn quadrant_partition_uses_actual_source_colors() {
        let pixels = [
            Rgb::new(255, 0, 0),
            Rgb::new(0, 255, 0),
            Rgb::new(0, 0, 255),
            Rgb::new(255, 255, 255),
        ];
        let (_, fg, bg) = best_partition(pixels);
        assert!(pixels.contains(&fg));
        assert!(pixels.contains(&bg));
        let two = [
            Rgb::new(10, 20, 30),
            Rgb::new(200, 100, 50),
            Rgb::new(10, 20, 30),
            Rgb::new(200, 100, 50),
        ];
        let (_, fg, bg) = best_partition(two);
        assert!(two.contains(&fg));
        assert!(two.contains(&bg));
    }

    #[test]
    fn uniform_blocks_become_full_blocks() {
        let mut fb = Framebuffer::new(2, 2, Rgb::new(10, 20, 30));
        fb.clear(Rgb::new(10, 20, 30));
        let mut canvas = Canvas::new(1, 1);
        blit_quadrant(&fb, &mut canvas, 0, 0);
        assert_eq!(canvas.get(0, 0).unwrap().ch, '█');
    }
}
