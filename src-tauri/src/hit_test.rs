// Pure click-through logic: where is the cursor inside the window, is it over an interactive
// region, and should the window ignore mouse events right now. No OS calls here, so it is testable.

use serde::Deserialize;

/// A rectangle in the window's logical (CSS) pixels, origin at the top-left of the client area.
// `Deserialize` lets Tauri build this struct from the JSON the UI sends.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.x + self.width && py >= self.y && py < self.y + self.height
    }
}

/// Converts a cursor position on the virtual desktop (physical pixels) to window-local logical
/// pixels. `origin` is the top-left of the window's client area on the same desktop, `scale` the
/// scale factor of the monitor the window is on (1.0 = 100 %). Both come from the OS on every
/// poll, so a window dragged to a monitor with another scaling or to negative coordinates
/// (a monitor left of or above the primary one) is handled without special cases.
pub fn to_local(cursor: (f64, f64), origin: (i32, i32), scale: f64) -> (f64, f64) {
    ((cursor.0 - f64::from(origin.0)) / scale, (cursor.1 - f64::from(origin.1)) / scale)
}

/// Decides whether the window should ignore mouse events.
/// While the left button is held the current state is kept: a press that started on Buddy must
/// not lose the window if the cursor briefly outruns it during a drag, and a press that started
/// on another app must not be stolen when the cursor slides over Buddy.
// `&[Rect]` borrows a list owned by the caller: a read-only view, nothing is copied or moved.
pub fn should_ignore(local: (f64, f64), regions: &[Rect], currently_ignoring: bool, button_down: bool) -> bool {
    if button_down {
        return currently_ignoring;
    }
    !regions.iter().any(|r| r.contains(local.0, local.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASCOT: Rect = Rect { x: 160.0, y: 200.0, width: 200.0, height: 220.0 };

    #[test]
    fn local_at_100_percent() {
        assert_eq!(to_local((1700.0, 900.0), (1500, 700), 1.0), (200.0, 200.0));
    }

    #[test]
    fn local_at_125_percent_divides_by_scale() {
        assert_eq!(to_local((1600.0, 800.0), (1100, 300), 1.25), (400.0, 400.0));
    }

    #[test]
    fn local_at_150_and_200_percent() {
        assert_eq!(to_local((300.0, 300.0), (0, 0), 1.5), (200.0, 200.0));
        assert_eq!(to_local((400.0, 600.0), (0, 0), 2.0), (200.0, 300.0));
    }

    #[test]
    fn local_on_a_monitor_left_of_the_primary() {
        // Second monitor at x = -1920: the window sits at (-500, 100), the cursor 250 px into it.
        assert_eq!(to_local((-250.0, 400.0), (-500, 100), 1.0), (250.0, 300.0));
    }

    #[test]
    fn local_on_a_monitor_above_the_primary_with_scaling() {
        assert_eq!(to_local((100.0, -900.0), (0, -1080), 1.5), (66.66666666666667, 120.0));
    }

    #[test]
    fn inside_a_region_is_not_ignored() {
        assert!(!should_ignore((200.0, 300.0), &[MASCOT], true, false));
    }

    #[test]
    fn outside_every_region_is_ignored() {
        assert!(should_ignore((10.0, 10.0), &[MASCOT], false, false));
    }

    #[test]
    fn no_regions_means_everything_passes_through() {
        assert!(should_ignore((200.0, 300.0), &[], false, false));
    }

    #[test]
    fn second_region_counts() {
        let bubble = Rect { x: 20.0, y: 20.0, width: 100.0, height: 50.0 };
        assert!(!should_ignore((30.0, 30.0), &[MASCOT, bubble], true, false));
    }

    #[test]
    fn edges_are_inclusive_at_the_start_and_exclusive_at_the_end() {
        assert!(!should_ignore((160.0, 200.0), &[MASCOT], true, false));
        assert!(should_ignore((360.0, 420.0), &[MASCOT], false, false));
    }

    #[test]
    fn button_held_keeps_the_window_interactive_during_a_fast_drag() {
        // Cursor far outside every region, but the drag started on Buddy: stay interactive.
        assert!(!should_ignore((-300.0, -300.0), &[MASCOT], false, true));
    }

    #[test]
    fn button_held_keeps_pass_through_when_the_press_started_elsewhere() {
        assert!(should_ignore((200.0, 300.0), &[MASCOT], true, true));
    }
}
