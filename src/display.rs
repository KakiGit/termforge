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
    /// Defaults to HD quadrant cells; `HATCHWICK_RESOLUTION=half` opts out.
    pub fn from_env() -> Self {
        let value = std::env::var("HATCHWICK_RESOLUTION")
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
    let mut best = (15, pixels[0], pixels[0]);
    let mut best_error = f32::INFINITY;
    for mask in 1u8..15 {
        let mut fg_sum = (0i32, 0i32, 0i32);
        let mut bg_sum = (0i32, 0i32, 0i32);
        let mut fg_count = 0i32;
        let mut bg_count = 0i32;
        for (index, pixel) in pixels.iter().enumerate() {
            if mask & (1 << index) != 0 {
                fg_sum.0 += i32::from(pixel.r);
                fg_sum.1 += i32::from(pixel.g);
                fg_sum.2 += i32::from(pixel.b);
                fg_count += 1;
            } else {
                bg_sum.0 += i32::from(pixel.r);
                bg_sum.1 += i32::from(pixel.g);
                bg_sum.2 += i32::from(pixel.b);
                bg_count += 1;
            }
        }
        let fg = Rgb::new(
            (fg_sum.0 / fg_count) as u8,
            (fg_sum.1 / fg_count) as u8,
            (fg_sum.2 / fg_count) as u8,
        );
        let bg = Rgb::new(
            (bg_sum.0 / bg_count) as u8,
            (bg_sum.1 / bg_count) as u8,
            (bg_sum.2 / bg_count) as u8,
        );
        let mut error = 0i32;
        for (index, pixel) in pixels.iter().enumerate() {
            let target = if mask & (1 << index) != 0 { fg } else { bg };
            error += channel_error(*pixel, target);
        }
        if (error as f32) < best_error {
            best_error = error as f32;
            best = (mask, fg, bg);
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
    fn uniform_blocks_become_full_blocks() {
        let mut fb = Framebuffer::new(2, 2, Rgb::new(10, 20, 30));
        fb.clear(Rgb::new(10, 20, 30));
        let mut canvas = Canvas::new(1, 1);
        blit_quadrant(&fb, &mut canvas, 0, 0);
        assert_eq!(canvas.get(0, 0).unwrap().ch, '█');
    }
}
