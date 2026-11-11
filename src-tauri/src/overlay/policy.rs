// Strict-mode decisions, pure: whether a break takes over the screen or stays a bubble, which
// overlay window goes on which monitor, and when the failsafe closes them.

use crate::placement::Area;

/// Overlay windows are labelled `overlay-0`, `overlay-1`, ... (the capability file matches `overlay-*`).
const OVERLAY_LABEL_PREFIX: &str = "overlay-";

/// Extra seconds the page gets to end the break itself before the backend does.
const FAILSAFE_GRACE_SECS: u64 = 3;

/// How a stretch break is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presentation {
    /// Full-screen overlay windows, one per monitor.
    Overlay,
    /// The normal speech bubble.
    Bubble,
}

/// How a strict break ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The sequence ran to its end (or the failsafe closed it at the deadline).
    Completed,
    /// The user held the emergency button or Esc.
    EmergencyExit,
    /// The reminder was withdrawn (paused): nothing to answer.
    Withdrawn,
}

/// Strict mode only takes over the screen for a stretch break, when nothing big is
/// going on. `bubble_only` is the scheduler's verdict that a fullscreen app or a call is in
/// front: then Buddy degrades to the bubble instead of covering it. A paused app never covers the screen.
pub fn presentation(strict_mode: bool, paused: bool, bubble_only: bool, offers_stretch: bool, monitors: usize) -> Presentation {
    if strict_mode && !paused && offers_stretch && !bubble_only && monitors > 0 { Presentation::Overlay } else { Presentation::Bubble }
}

/// One overlay window to create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayPlan {
    pub label: String,
    pub area: Area,
}

/// One overlay per real monitor, each covering exactly that monitor. A monitor reported with no
/// size is skipped (nothing to cover).
pub fn plan_overlays(monitors: &[Area]) -> Vec<OverlayPlan> {
    monitors
        .iter()
        .filter(|m| m.width > 0 && m.height > 0)
        .enumerate()
        .map(|(i, m)| OverlayPlan { label: format!("{OVERLAY_LABEL_PREFIX}{i}"), area: *m })
        .collect()
}

/// Seconds after the break starts at which the backend closes the overlay by itself, whatever the
/// page does: the exercises' length plus a short grace for the page to finish normally first.
pub fn failsafe_secs(exercises_total_secs: u64) -> u64 {
    exercises_total_secs + FAILSAFE_GRACE_SECS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
        Area { x, y, width, height }
    }

    #[test]
    fn strict_off_is_always_the_bubble() {
        assert_eq!(presentation(false, false, false, true, 2), Presentation::Bubble);
    }

    #[test]
    fn a_paused_app_never_covers_the_screen() {
        assert_eq!(presentation(true, true, false, true, 2), Presentation::Bubble);
        assert_eq!(presentation(true, false, false, true, 2), Presentation::Overlay);
    }

    #[test]
    fn strict_on_with_a_stretch_break_covers_the_screen() {
        assert_eq!(presentation(true, false, false, true, 1), Presentation::Overlay);
        assert_eq!(presentation(true, false, false, true, 3), Presentation::Overlay);
    }

    #[test]
    fn a_fullscreen_game_or_call_degrades_to_the_bubble() {
        assert_eq!(presentation(true, false, true, true, 2), Presentation::Bubble);
    }

    #[test]
    fn only_a_stretch_break_is_strict() {
        // A water or eyes reminder never takes over the screen.
        assert_eq!(presentation(true, false, false, false, 2), Presentation::Bubble);
    }

    #[test]
    fn no_monitor_means_no_overlay() {
        assert_eq!(presentation(true, false, false, true, 0), Presentation::Bubble);
    }

    #[test]
    fn one_overlay_per_monitor_at_its_own_position() {
        let plans = plan_overlays(&[area(0, 0, 1920, 1080), area(-1280, 100, 1280, 1024)]);
        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0].area, area(0, 0, 1920, 1080));
        assert_eq!(plans[1].area, area(-1280, 100, 1280, 1024));
        assert_ne!(plans[0].label, plans[1].label, "windows need distinct labels");
    }

    #[test]
    fn one_monitor_gives_one_overlay_and_none_gives_none() {
        assert_eq!(plan_overlays(&[area(0, 0, 2560, 1440)]).len(), 1);
        assert!(plan_overlays(&[]).is_empty());
    }

    #[test]
    fn a_zero_sized_monitor_is_skipped() {
        let plans = plan_overlays(&[area(0, 0, 0, 1080), area(0, 0, 1920, 1080)]);
        assert_eq!(plans.len(), 1);
    }

    #[test]
    fn the_failsafe_comes_after_the_exercises() {
        assert!(failsafe_secs(75) > 75);
        assert!(failsafe_secs(0) > 0);
    }
}
