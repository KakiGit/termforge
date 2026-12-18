//! Concurrent directional key handling for terminals with and without key-up events.
//!
//! Modern terminals using the Kitty keyboard protocol report key releases, so
//! directional holds are completely independent and true diagonals work
//! naturally. Legacy terminals send auto-repeat presses but no key-up events.
//! For those, simultaneous orthogonal presses are formed into a chord that
//! stays alive while either key auto-repeats, while a new direction pressed
//! after the chord window takes exclusive control instead of leaving a ghost
//! hold behind.

use crossterm::event::KeyCode;

const LEGACY_INITIAL_GRACE: f64 = 0.85;
const LEGACY_REPEAT_GRACE: f64 = 0.20;
const LEGACY_CHORD_GRACE: f64 = 0.24;
const CHORD_PRESS_WINDOW: f64 = 0.18;
const CHORD_REPEAT_WINDOW: f64 = 0.12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub fn from_key(code: &KeyCode) -> Option<Self> {
        match code {
            KeyCode::Left | KeyCode::Char('a' | 'A') => Some(Self::Left),
            KeyCode::Right | KeyCode::Char('d' | 'D') => Some(Self::Right),
            KeyCode::Up | KeyCode::Char('w' | 'W') => Some(Self::Up),
            KeyCode::Down | KeyCode::Char('s' | 'S') => Some(Self::Down),
            _ => None,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
            Self::Up => 2,
            Self::Down => 3,
        }
    }

    fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
        }
    }

    fn orthogonals(self) -> [Self; 2] {
        match self {
            Self::Left | Self::Right => [Self::Up, Self::Down],
            Self::Up | Self::Down => [Self::Left, Self::Right],
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Hold {
    held: bool,
    repeating: bool,
    chord: bool,
    age: f64,
}

impl Hold {
    fn press(&mut self, repeated: bool) {
        if self.held || repeated {
            self.repeating = true;
        }
        self.held = true;
        self.age = 0.0;
    }

    fn release(&mut self) {
        *self = Self::default();
    }

    fn advance(
        &mut self,
        dt: f64,
        reliable_release: bool,
        allow_grace: bool,
        chord_repeating: bool,
    ) -> bool {
        if !self.held {
            return false;
        }
        self.age += dt;
        if reliable_release {
            if self.age > 5.0 {
                self.release();
                return false;
            }
            return true;
        }
        if self.chord {
            let grace = if chord_repeating {
                LEGACY_CHORD_GRACE
            } else {
                LEGACY_INITIAL_GRACE
            };
            if self.age > grace {
                self.release();
                false
            } else {
                true
            }
        } else if self.repeating {
            if self.age > LEGACY_REPEAT_GRACE {
                self.release();
                false
            } else {
                true
            }
        } else if allow_grace {
            // Legacy terminals send auto-repeat presses but no key-up event.
            // Keep a fresh single hold alive long enough to bridge the OS
            // repeat delay.
            if self.age > LEGACY_INITIAL_GRACE {
                self.release();
                false
            } else {
                true
            }
        } else {
            false
        }
    }
}

/// Tracks up/down/left/right holds for one game session.
#[derive(Debug, Clone, Copy, Default)]
pub struct DirectionInput {
    holds: [Hold; 4],
    chord_repeating: bool,
}

impl DirectionInput {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Register a directional key press.
    ///
    /// `legacy` is true when the terminal does not report key releases.
    /// Returns true for a fresh press (not an auto-repeat).
    pub fn press(&mut self, code: &KeyCode, repeated: bool, legacy: bool) -> bool {
        let Some(direction) = Direction::from_key(code) else {
            return false;
        };
        let index = direction.index();
        let was_held = self.holds[index].held;
        let is_repeat = repeated || was_held;
        let fresh = !was_held && !repeated;
        self.holds[direction.opposite().index()].release();
        if !legacy {
            self.holds[index].press(is_repeat);
            return fresh;
        }

        if self.holds[index].chord && was_held {
            self.chord_repeating = true;
            self.refresh_chord();
            self.holds[index].press(is_repeat);
            return false;
        }

        if !is_repeat && let Some(partner) = self.chord_partner(direction) {
            self.release_except(&[index, partner]);
            self.holds[partner].chord = true;
            self.holds[partner].age = 0.0;
            self.holds[index].press(false);
            self.holds[index].chord = true;
            self.chord_repeating = false;
            return fresh;
        }

        self.release_except(&[index]);
        self.chord_repeating = false;
        self.holds[index].press(is_repeat);
        fresh
    }

    pub fn release(&mut self, code: &KeyCode) {
        if let Some(direction) = Direction::from_key(code) {
            self.holds[direction.index()].release();
            if !self.holds.iter().any(|hold| hold.held && hold.chord) {
                self.chord_repeating = false;
            }
        }
    }

    /// Advance hold timers and return normalized `(x, y)` input axes.
    pub fn axes(&mut self, dt: f64, reliable_release: bool, allow_grace: bool) -> (f64, f64) {
        let chord_repeating = self.chord_repeating;
        let mut active = [false; 4];
        for (index, hold) in self.holds.iter_mut().enumerate() {
            active[index] = hold.advance(dt, reliable_release, allow_grace, chord_repeating);
        }
        if !self.holds.iter().any(|hold| hold.held && hold.chord) {
            self.chord_repeating = false;
        }
        (
            f64::from(active[1]) - f64::from(active[0]),
            f64::from(active[3]) - f64::from(active[2]),
        )
    }

    fn chord_partner(&self, direction: Direction) -> Option<usize> {
        for other in direction.orthogonals() {
            let index = other.index();
            let hold = self.holds[index];
            if !hold.held {
                continue;
            }
            let recent_press = hold.age <= CHORD_PRESS_WINDOW;
            let recent_repeat = hold.repeating && hold.age <= CHORD_REPEAT_WINDOW;
            if recent_press || recent_repeat {
                return Some(index);
            }
        }
        None
    }

    fn refresh_chord(&mut self) {
        for hold in &mut self.holds {
            if hold.held && hold.chord {
                hold.age = 0.0;
            }
        }
    }

    fn release_except(&mut self, keep: &[usize]) {
        for (index, hold) in self.holds.iter_mut().enumerate() {
            if !keep.contains(&index) {
                hold.release();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(ch: char) -> KeyCode {
        KeyCode::Char(ch)
    }

    #[test]
    fn release_reporting_terminals_keep_independent_holds() {
        let mut input = DirectionInput::new();
        input.press(&key('d'), false, false);
        input.press(&key('w'), false, false);
        let (dx, dy) = input.axes(0.05, true, true);
        assert_eq!((dx, dy), (1.0, -1.0));
        input.release(&key('d'));
        let (dx, dy) = input.axes(0.05, true, true);
        assert_eq!((dx, dy), (0.0, -1.0));
    }

    #[test]
    fn legacy_simultaneous_keys_form_a_sustained_diagonal_chord() {
        let mut input = DirectionInput::new();
        input.press(&key('d'), false, true);
        input.press(&key('w'), false, true);
        let (dx, dy) = input.axes(0.05, false, true);
        assert_eq!((dx, dy), (1.0, -1.0));

        // Only the newest key auto-repeats; chord refresh keeps W alive too.
        for _ in 0..20 {
            input.press(&key('w'), false, true);
            let (dx, dy) = input.axes(0.05, false, true);
            assert_eq!((dx, dy), (1.0, -1.0));
        }
        // Once repeats stop, the chord expires promptly.
        for _ in 0..8 {
            input.axes(0.05, false, true);
        }
        assert_eq!(input.axes(0.05, false, true), (0.0, 0.0));
    }

    #[test]
    fn legacy_direction_change_does_not_leave_ghost_orthogonal_hold() {
        let mut input = DirectionInput::new();
        input.press(&key('d'), false, true);
        let _ = input.axes(0.3, false, true);
        input.press(&key('w'), false, true);
        let (dx, dy) = input.axes(0.05, false, true);
        assert_eq!((dx, dy), (0.0, -1.0));
    }

    #[test]
    fn legacy_opposite_press_replaces_direction() {
        let mut input = DirectionInput::new();
        input.press(&key('d'), false, true);
        let _ = input.axes(0.05, false, true);
        input.press(&key('a'), false, true);
        let (dx, dy) = input.axes(0.05, false, true);
        assert_eq!((dx, dy), (-1.0, 0.0));
    }
}
