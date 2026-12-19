//! Deterministic 3D-render to pixel-art sprite conversion.
//!
//! Rendered pixel colors are classified back to a small set of semantic
//! palette symbols (ignoring lighting brightness), downsampled to a target
//! grid, optionally outlined, and trimmed into the text sprite format used by
//! terminal games.

use super::framebuffer::{Framebuffer, Rgb};

/// A semantic sprite class: one output symbol and the colour used to identify
/// it in a 3D render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtClass {
    pub symbol: char,
    pub color: Rgb,
}

/// Conversion settings for [`quantize_render`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuantizeOptions {
    /// Output sprite grid size in pixels.
    pub width: i32,
    pub height: i32,
    /// Render background colour treated as transparent.
    pub background: Rgb,
    /// Symbol drawn around the silhouette, if any.
    pub outline: Option<char>,
    /// Crop fully transparent edges after conversion.
    pub trim: bool,
}

/// A converted pixel-art sprite. Transparent cells are `.`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelSprite {
    pub rows: Vec<String>,
    pub width: i32,
    pub height: i32,
}

impl PixelSprite {
    /// Text form with a trailing newline, matching embedded sprite assets.
    pub fn to_text(&self) -> String {
        let mut out = self.rows.join("\n");
        out.push('\n');
        out
    }
}

/// Convert a rendered framebuffer into a pixel-art sprite.
///
/// The framebuffer may be supersampled relative to the requested grid; each
/// output cell takes the majority class of its source block. `classes` order
/// is used for deterministic tie-breaking.
pub fn quantize_render(
    framebuffer: &Framebuffer,
    classes: &[ArtClass],
    options: QuantizeOptions,
) -> PixelSprite {
    let width = options.width.max(1);
    let height = options.height.max(1);
    let src_w = framebuffer.width();
    let src_h = framebuffer.height();
    let class_map = classify_framebuffer(framebuffer, classes, options.background);
    let mut grid = downsample(&class_map, src_w, src_h, width, height, classes);
    if let Some(outline) = options.outline {
        add_outline(&mut grid, width, height, outline);
    }
    let rows = grid_to_rows(&grid, width, height);
    let sprite = PixelSprite {
        rows,
        width,
        height,
    };
    if options.trim {
        trim_sprite(sprite)
    } else {
        sprite
    }
}

fn classify_framebuffer(
    framebuffer: &Framebuffer,
    classes: &[ArtClass],
    background: Rgb,
) -> Vec<Option<char>> {
    let mut out = Vec::with_capacity(framebuffer.pixels().len());
    for &pixel in framebuffer.pixels() {
        if is_background(pixel, background) {
            out.push(None);
        } else {
            out.push(classify_pixel(pixel, classes));
        }
    }
    out
}

fn is_background(pixel: Rgb, background: Rgb) -> bool {
    // The software rasterizer writes exact background pixels, but allow a
    // tiny tolerance for GPU readback rounding.
    let close = |a: u8, b: u8| a.abs_diff(b) <= 3;
    close(pixel.r, background.r) && close(pixel.g, background.g) && close(pixel.b, background.b)
}

fn classify_pixel(pixel: Rgb, classes: &[ArtClass]) -> Option<char> {
    let rgb = [f32::from(pixel.r), f32::from(pixel.g), f32::from(pixel.b)];
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    if max < 1.0 {
        return None;
    }
    let min = rgb[0].min(rgb[1]).min(rgb[2]);
    let saturation = (max - min) / max;
    let mut best: Option<(f32, char)> = None;
    for class in classes {
        let proto = class_rgb(class.color);
        let proto_max = proto[0].max(proto[1]).max(proto[2]).max(1.0);
        let proto_sat = (proto_max - proto[0].min(proto[1]).min(proto[2])) / proto_max;
        let hue_distance = normalized_distance(rgb, max, proto, proto_max);
        // Brightness only distinguishes neutral classes (white vs outline),
        // where hue carries no information. Compare against the expected
        // shaded brightness interval instead.
        let shade = if proto_sat < 0.12 {
            brightness_penalty(max, proto_max)
        } else if saturation < 0.12 {
            // A neutral pixel should not snap to a saturated class.
            1.0
        } else {
            0.0
        };
        let score = hue_distance * 4.0 + shade;
        if best.is_none_or(|(current, _)| score < current) {
            best = Some((score, class.symbol));
        }
    }
    best.map(|(_, symbol)| symbol)
}

fn class_rgb(color: Rgb) -> [f32; 3] {
    [f32::from(color.r), f32::from(color.g), f32::from(color.b)]
}

fn normalized_distance(rgb: [f32; 3], max: f32, proto: [f32; 3], proto_max: f32) -> f32 {
    let mut distance = 0.0;
    for channel in 0..3 {
        let a = rgb[channel] / max;
        let b = proto[channel] / proto_max;
        distance += (a - b) * (a - b);
    }
    distance
}

fn brightness_penalty(max: f32, proto_max: f32) -> f32 {
    // The software renderer multiplies colour by a shade in roughly
    // [0.35, 1.32]. Prefer the class whose shaded interval contains `max`.
    let low = proto_max * 0.35;
    let high = proto_max * 1.32;
    if max < low {
        (low - max) / 255.0
    } else if max > high {
        (max - high) / 255.0
    } else {
        0.0
    }
}

fn downsample(
    class_map: &[Option<char>],
    src_w: i32,
    src_h: i32,
    width: i32,
    height: i32,
    classes: &[ArtClass],
) -> Vec<Option<char>> {
    let mut grid = vec![None; (width * height) as usize];
    for y in 0..height {
        for x in 0..width {
            let x0 = x * src_w / width;
            let x1 = (((x + 1) * src_w + width - 1) / width)
                .min(src_w)
                .max(x0 + 1);
            let y0 = y * src_h / height;
            let y1 = (((y + 1) * src_h + height - 1) / height)
                .min(src_h)
                .max(y0 + 1);
            let total = (x1 - x0) * (y1 - y0);
            let mut counts = vec![0_i32; classes.len()];
            let mut transparent = 0_i32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    match class_map[(sy * src_w + sx) as usize] {
                        None => transparent += 1,
                        Some(symbol) => {
                            if let Some(index) =
                                classes.iter().position(|class| class.symbol == symbol)
                            {
                                counts[index] += 1;
                            }
                        }
                    }
                }
            }
            if transparent * 2 > total {
                continue;
            }
            let mut best = None;
            for (index, &count) in counts.iter().enumerate() {
                if count > 0 && best.is_none_or(|(_, best_count)| count > best_count) {
                    best = Some((index, count));
                }
            }
            if let Some((index, _)) = best {
                grid[(y * width + x) as usize] = Some(classes[index].symbol);
            }
        }
    }
    grid
}

fn add_outline(grid: &mut [Option<char>], width: i32, height: i32, outline: char) {
    let source = grid.to_vec();
    let occupied = |x: i32, y: i32| -> bool {
        if x < 0 || y < 0 || x >= width || y >= height {
            return false;
        }
        source[(y * width + x) as usize].is_some()
    };
    for y in 0..height {
        for x in 0..width {
            let index = (y * width + x) as usize;
            if source[index].is_some() {
                continue;
            }
            let touches = occupied(x - 1, y)
                || occupied(x + 1, y)
                || occupied(x, y - 1)
                || occupied(x, y + 1);
            if touches {
                grid[index] = Some(outline);
            }
        }
    }
}

fn grid_to_rows(grid: &[Option<char>], width: i32, height: i32) -> Vec<String> {
    let mut rows = Vec::with_capacity(height as usize);
    for y in 0..height {
        let mut row = String::with_capacity(width as usize);
        for x in 0..width {
            row.push(grid[(y * width + x) as usize].unwrap_or('.'));
        }
        rows.push(row);
    }
    rows
}

fn trim_sprite(sprite: PixelSprite) -> PixelSprite {
    let mut min_x = sprite.width;
    let mut max_x = -1;
    let mut min_y = sprite.height;
    let mut max_y = -1;
    for (y, row) in sprite.rows.iter().enumerate() {
        for (x, cell) in row.chars().enumerate() {
            if cell != '.' {
                min_x = min_x.min(x as i32);
                max_x = max_x.max(x as i32);
                min_y = min_y.min(y as i32);
                max_y = max_y.max(y as i32);
            }
        }
    }
    if max_x < min_x || max_y < min_y {
        return PixelSprite {
            rows: Vec::new(),
            width: 0,
            height: 0,
        };
    }
    let rows = (min_y..=max_y)
        .map(|y| {
            sprite.rows[y as usize]
                .chars()
                .skip(min_x as usize)
                .take((max_x - min_x + 1) as usize)
                .collect()
        })
        .collect();
    PixelSprite {
        rows,
        width: max_x - min_x + 1,
        height: max_y - min_y + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSES: [ArtClass; 4] = [
        ArtClass {
            symbol: 'o',
            color: Rgb::new(15, 15, 15),
        },
        ArtClass {
            symbol: 'b',
            color: Rgb::new(200, 40, 120),
        },
        ArtClass {
            symbol: 'p',
            color: Rgb::new(30, 190, 200),
        },
        ArtClass {
            symbol: 'w',
            color: Rgb::new(220, 220, 220),
        },
    ];

    fn framebuffer(width: i32, height: i32, pixels: &[(i32, i32, Rgb)]) -> Framebuffer {
        let bg = Rgb::new(255, 0, 255);
        let mut fb = Framebuffer::new(width, height, bg);
        for &(x, y, color) in pixels {
            fb.set(x, y, color);
        }
        fb
    }

    #[test]
    fn classifies_shaded_colors_by_hue() {
        for shade in [0.4, 0.8, 1.2] {
            let shaded = Rgb::new(
                (200.0 * shade) as u8,
                (40.0 * shade) as u8,
                (120.0 * shade) as u8,
            );
            assert_eq!(classify_pixel(shaded, &CLASSES), Some('b'));
        }
    }

    #[test]
    fn classifies_black_and_white_by_brightness() {
        assert_eq!(classify_pixel(Rgb::new(15, 15, 15), &CLASSES), Some('o'));
        assert_eq!(classify_pixel(Rgb::new(150, 150, 150), &CLASSES), Some('w'));
    }

    #[test]
    fn downsamples_and_adds_outline() {
        let bg = Rgb::new(255, 0, 255);
        let mut pixels = Vec::new();
        for y in 1..5 {
            for x in 1..5 {
                pixels.push((x, y, Rgb::new(200, 40, 120)));
            }
        }
        let fb = framebuffer(6, 6, &pixels);
        let sprite = quantize_render(
            &fb,
            &CLASSES,
            QuantizeOptions {
                width: 6,
                height: 6,
                background: bg,
                outline: Some('o'),
                trim: true,
            },
        );
        assert_eq!(sprite.width, 6);
        assert_eq!(sprite.height, 6);
        assert_eq!(sprite.rows[0], ".oooo.");
        assert_eq!(sprite.rows[1], "obbbbo");
        assert_eq!(sprite.rows[5], ".oooo.");
    }

    #[test]
    fn trims_transparent_borders() {
        let bg = Rgb::new(255, 0, 255);
        let fb = framebuffer(2, 2, &[(1, 1, Rgb::new(30, 190, 200))]);
        let sprite = quantize_render(
            &fb,
            &CLASSES,
            QuantizeOptions {
                width: 2,
                height: 2,
                background: bg,
                outline: None,
                trim: true,
            },
        );
        assert_eq!(sprite.to_text(), "p\n");
    }
}
