// Hold-to-exit timing for the strict-mode emergency exits (hold a button, or hold Esc, for 3 s).
// Pure: the caller passes the time and whether the control is down right now.

/// How long an emergency exit must be held (spec: 3 seconds).
pub const HOLD_MS: u64 = 3000;

/// Tracks one control that must be held down for `threshold_ms` without interruption.
pub struct HoldTracker {
    threshold_ms: u64,
    /// When the current uninterrupted hold started, if the control is down.
    since: Option<u64>,
}

impl HoldTracker {
    pub fn new(threshold_ms: u64) -> HoldTracker {
        HoldTracker { threshold_ms, since: None }
    }

    /// Feeds one sample. True once the control has been down for the whole threshold.
    pub fn update(&mut self, now_ms: u64, pressed: bool) -> bool {
        if !pressed {
            self.since = None;
            return false;
        }
        // The first sample of a hold starts the count; later samples keep that start.
        let start = *self.since.get_or_insert(now_ms);
        // `saturating_sub` gives 0 instead of wrapping if the clock ever went backwards.
        now_ms.saturating_sub(start) >= self.threshold_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fires_exactly_at_the_threshold_not_before() {
        let mut hold = HoldTracker::new(3000);
        assert!(!hold.update(1000, true));
        assert!(!hold.update(3999, true));
        assert!(hold.update(4000, true));
    }

    #[test]
    fn releasing_restarts_the_count() {
        let mut hold = HoldTracker::new(3000);
        assert!(!hold.update(0, true));
        assert!(!hold.update(2900, true));
        assert!(!hold.update(2950, false)); // let go just before the end
        assert!(!hold.update(3000, true)); // pressing again starts from zero
        assert!(!hold.update(5999, true));
        assert!(hold.update(6000, true));
    }

    #[test]
    fn never_pressed_never_fires() {
        let mut hold = HoldTracker::new(3000);
        assert!(!hold.update(0, false));
        assert!(!hold.update(1_000_000, false));
    }

    #[test]
    fn a_clock_that_goes_backwards_cannot_fire_early() {
        let mut hold = HoldTracker::new(3000);
        assert!(!hold.update(5000, true));
        assert!(!hold.update(1000, true));
    }
}
