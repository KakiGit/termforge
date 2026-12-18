use crossterm::style::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: Color::Reset,
            bg: Color::Reset,
            bold: false,
        }
    }
}

/// A fixed-size character grid. Rendering logic only writes cells; the terminal
/// layer decides how to put them on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    width: i32,
    height: i32,
    use_color: bool,
    cells: Vec<Cell>,
}

impl Canvas {
    pub fn new(width: u16, height: u16) -> Self {
        let width = i32::from(width);
        let height = i32::from(height);
        let area = (width.max(0) as usize) * (height.max(0) as usize);
        Self {
            width,
            height,
            use_color: true,
            cells: vec![Cell::default(); area],
        }
    }

    pub fn without_color(mut self) -> Self {
        self.use_color = false;
        for cell in &mut self.cells {
            cell.fg = Color::Reset;
            cell.bg = Color::Reset;
        }
        self
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    pub fn get(&self, x: i32, y: i32) -> Option<&Cell> {
        self.index(x, y).map(|idx| &self.cells[idx])
    }

    pub fn put(&mut self, x: i32, y: i32, ch: char, fg: Color) {
        self.put_styled(x, y, ch, fg, Color::Reset, false);
    }

    pub fn put_bold(&mut self, x: i32, y: i32, ch: char, fg: Color) {
        self.put_styled(x, y, ch, fg, Color::Reset, true);
    }

    /// Write one styled cell, including its background color.
    pub fn paint(&mut self, x: i32, y: i32, ch: char, fg: Color, bg: Color, bold: bool) {
        self.put_styled(x, y, ch, fg, bg, bold);
    }

    pub fn text(&mut self, x: i32, y: i32, text: &str, fg: Color) -> i32 {
        self.write(x, y, text, fg, Color::Reset, false)
    }

    pub fn bold(&mut self, x: i32, y: i32, text: &str, fg: Color) -> i32 {
        self.write(x, y, text, fg, Color::Reset, true)
    }

    pub fn text_on(&mut self, x: i32, y: i32, text: &str, fg: Color, bg: Color, bold: bool) -> i32 {
        self.write(x, y, text, fg, bg, bold)
    }

    pub fn center(&mut self, left: i32, width: i32, y: i32, text: &str, fg: Color, bold: bool) {
        self.center_on(left, width, y, text, fg, Color::Reset, bold);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn center_on(
        &mut self,
        left: i32,
        width: i32,
        y: i32,
        text: &str,
        fg: Color,
        bg: Color,
        bold: bool,
    ) {
        let start = left + (width - text.chars().count() as i32) / 2;
        self.write(start, y, text, fg, bg, bold);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_rect(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        ch: char,
        fg: Color,
        bg: Color,
    ) {
        for row in y..y + height {
            for col in x..x + width {
                self.put_styled(col, row, ch, fg, bg, false);
            }
        }
    }

    pub fn rule(&mut self, x: i32, y: i32, width: i32, fg: Color) {
        for offset in 0..width {
            self.put(x + offset, y, '-', fg);
        }
    }

    fn write(&mut self, x: i32, y: i32, text: &str, fg: Color, bg: Color, bold: bool) -> i32 {
        let mut cursor = x;
        for ch in text.chars() {
            self.put_styled(cursor, y, ch, fg, bg, bold);
            cursor += 1;
        }
        cursor
    }

    fn put_styled(&mut self, x: i32, y: i32, ch: char, fg: Color, bg: Color, bold: bool) {
        let Some(idx) = self.index(x, y) else {
            return;
        };
        self.cells[idx] = Cell {
            ch,
            fg: self.color(fg),
            bg: self.color(bg),
            bold,
        };
    }

    fn color(&self, fg: Color) -> Color {
        if self.use_color { fg } else { Color::Reset }
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return None;
        }
        Some((y * self.width + x) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_outside_the_canvas_is_clipped() {
        let mut canvas = Canvas::new(5, 2);
        canvas.text(-2, 0, "abcdef", Color::Red);
        canvas.text(3, 1, "xyz", Color::Red);
        canvas.text(0, 5, "hidden", Color::Red);

        assert_eq!(canvas.get(0, 0).unwrap().ch, 'c');
        assert_eq!(canvas.get(3, 0).unwrap().ch, 'f');
        assert_eq!(canvas.get(4, 0).unwrap().ch, ' ');
        assert_eq!(canvas.get(3, 1).unwrap().ch, 'x');
        assert_eq!(canvas.get(4, 1).unwrap().ch, 'y');
    }

    #[test]
    fn centering_uses_character_width() {
        let mut canvas = Canvas::new(10, 1);
        canvas.center(0, 10, 0, "abc", Color::Reset, false);
        assert_eq!(canvas.get(3, 0).unwrap().ch, 'a');
        assert_eq!(canvas.get(5, 0).unwrap().ch, 'c');
    }

    #[test]
    fn color_can_be_disabled() {
        let mut canvas = Canvas::new(3, 1).without_color();
        canvas.bold(0, 0, "hi", Color::Cyan);
        let cell = canvas.get(0, 0).unwrap();
        assert_eq!(cell.fg, Color::Reset);
        assert!(cell.bold);
    }
}
