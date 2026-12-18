use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long a gap between frames may be before it is treated as time away.
/// This catches laptop suspend and wall-clock jumps without slowing normal play.
const ABSENCE_GAP: Duration = Duration::from_secs(5);

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn seed_from_clock(now: u64) -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos() as u64);
    now.rotate_left(17) ^ nanos ^ (u64::from(std::process::id()) << 32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delta {
    Active(Duration),
    Away(Duration),
}

/// Converts two clocks into either a normal frame delta or an absence.
///
/// Wall time notices suspend and clock changes. Monotonic time keeps ordinary
/// frames accurate even if the wall clock is adjusted backwards.
pub struct Ticker {
    last_wall: SystemTime,
    last_instant: Instant,
}

impl Ticker {
    pub fn new() -> Self {
        Self {
            last_wall: SystemTime::now(),
            last_instant: Instant::now(),
        }
    }

    pub fn sample(&mut self) -> Delta {
        let wall = SystemTime::now();
        let wall_gap = wall
            .duration_since(self.last_wall)
            .unwrap_or(Duration::ZERO);
        let active_gap = self.last_instant.elapsed();
        self.last_wall = wall;
        self.last_instant = Instant::now();

        if wall_gap >= ABSENCE_GAP {
            Delta::Away(wall_gap)
        } else {
            Delta::Active(active_gap.min(Duration::from_secs(2)))
        }
    }
}

impl Default for Ticker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_delta_is_active() {
        let mut ticker = Ticker::new();
        std::thread::sleep(Duration::from_millis(15));
        assert!(matches!(ticker.sample(), Delta::Active(_)));
    }

    #[test]
    fn seed_is_nonzero() {
        assert_ne!(seed_from_clock(unix_now()), 0);
    }
}
