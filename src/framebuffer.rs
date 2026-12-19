//! CPU RGBA framebuffer used by software and GPU renderers.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn hex(value: u32) -> Self {
        Self {
            r: ((value >> 16) & 0xff) as u8,
            g: ((value >> 8) & 0xff) as u8,
            b: (value & 0xff) as u8,
        }
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| -> u8 {
            (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8
        };
        Self::new(
            mix(self.r, other.r),
            mix(self.g, other.g),
            mix(self.b, other.b),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Framebuffer {
    width: i32,
    height: i32,
    pixels: Vec<Rgb>,
}

impl Framebuffer {
    pub fn new(width: i32, height: i32, background: Rgb) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        Self {
            width,
            height,
            pixels: vec![background; (width * height) as usize],
        }
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn pixels(&self) -> &[Rgb] {
        &self.pixels
    }

    pub fn clear(&mut self, background: Rgb) {
        self.pixels.fill(background);
    }

    /// Copy the framebuffer to top-down packed RGB8 bytes.
    pub fn to_rgb(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 3);
        for pixel in &self.pixels {
            out.extend_from_slice(&[pixel.r, pixel.g, pixel.b]);
        }
        out
    }

    /// Copy the framebuffer to top-down RGBA8 bytes.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for pixel in &self.pixels {
            out.extend_from_slice(&[pixel.r, pixel.g, pixel.b, 255]);
        }
        out
    }

    /// Replace the framebuffer with top-down RGBA8 pixels.
    pub fn write_rgba(&mut self, rgba: &[u8]) {
        if rgba.len() != self.pixels.len() * 4 {
            return;
        }
        for (pixel, bytes) in self.pixels.iter_mut().zip(rgba.as_chunks::<4>().0) {
            *pixel = Rgb::new(bytes[0], bytes[1], bytes[2]);
        }
    }

    pub fn resize(&mut self, width: i32, height: i32, background: Rgb) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.pixels
            .resize((self.width * self.height) as usize, background);
        self.clear(background);
    }

    pub fn get(&self, x: i32, y: i32) -> Option<Rgb> {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return None;
        }
        Some(self.pixels[(y * self.width + x) as usize])
    }

    pub fn set(&mut self, x: i32, y: i32, color: Rgb) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let index = (y * self.width + x) as usize;
        self.pixels[index] = color;
    }

    pub fn blend(&mut self, x: i32, y: i32, color: Rgb, amount: f32) {
        if let Some(base) = self.get(x, y) {
            self.set(x, y, base.lerp(color, amount));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framebuffer_clips_writes_and_resizes() {
        let mut fb = Framebuffer::new(3, 2, Rgb::hex(0x102030));
        fb.set(-1, 0, Rgb::new(255, 0, 0));
        fb.set(1, 1, Rgb::new(0, 255, 0));
        assert_eq!(fb.get(1, 1), Some(Rgb::new(0, 255, 0)));
        assert_eq!(fb.get(0, 0), Some(Rgb::hex(0x102030)));
        fb.resize(4, 4, Rgb::new(1, 2, 3));
        assert_eq!(fb.get(3, 3), Some(Rgb::new(1, 2, 3)));
    }
}
