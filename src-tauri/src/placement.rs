// Decides whether a saved window position is still usable. Pure logic: monitors are passed in.

use crate::settings::{BodyRect, WindowPosition};

/// A monitor's area in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// True when the centre of a window placed at `pos` lies on one of `monitors`.
/// Used at start-up: a monitor may have been unplugged since the position was saved.
// `&[Area]` is a borrowed slice: a read-only view of a list owned by the caller.
pub fn is_on_screen(pos: WindowPosition, window_width: u32, window_height: u32, monitors: &[Area]) -> bool {
    let cx = i64::from(pos.x) + i64::from(window_width) / 2;
    let cy = i64::from(pos.y) + i64::from(window_height) / 2;
    // `any` is true as soon as one monitor satisfies the test.
    monitors.iter().any(|m| {
        cx >= i64::from(m.x)
            && cx < i64::from(m.x) + i64::from(m.width)
            && cy >= i64::from(m.y)
            && cy < i64::from(m.y) + i64::from(m.height)
    })
}

/// True when the point lies on one of `monitors`.
fn on_a_monitor(x: i64, y: i64, monitors: &[Area]) -> bool {
    monitors.iter().any(|m| x >= i64::from(m.x) && x < i64::from(m.x) + i64::from(m.width) && y >= i64::from(m.y) && y < i64::from(m.y) + i64::from(m.height))
}

/// Where `body` (the mascot, while it is carried) may be: its top-left corner, moved as little as
/// possible so that the whole body is on the screens. Straddling two screens that touch is fine
/// (the border between them is no wall); only the outer edge of the desktop stops it.
/// With no screen the body fits on, the position is returned unchanged.
pub fn keep_on_screens(body: Area, monitors: &[Area]) -> (i32, i32) {
    let (left, top) = (i64::from(body.x), i64::from(body.y));
    let (right, bottom) = (left + i64::from(body.width) - 1, top + i64::from(body.height) - 1);
    // A body smaller than every screen is fully on the screens exactly when its four corners are.
    if [(left, top), (right, top), (left, bottom), (right, bottom)].iter().all(|&(x, y)| on_a_monitor(x, y, monitors)) {
        return (body.x, body.y);
    }
    // Otherwise: the nearest position that lies entirely on one screen.
    monitors
        .iter()
        .filter(|m| m.width >= body.width && m.height >= body.height)
        .map(|m| {
            let x = body.x.clamp(m.x, m.x + (m.width - body.width) as i32);
            let y = body.y.clamp(m.y, m.y + (m.height - body.height) as i32);
            (x, y)
        })
        // `min_by_key` keeps the candidate with the smallest key: here the squared distance moved.
        .min_by_key(|&(x, y)| (i64::from(x) - left).pow(2) + (i64::from(y) - top).pow(2))
        .unwrap_or((body.x, body.y))
}

/// The mascot's body in physical pixels, still relative to the window's top-left corner.
/// This is the one place where the saved CSS pixels become physical ones: `scale` is the
/// window's `scale_factor()` (1.5 for a 150 % display).
pub fn body_in_physical(body: BodyRect, scale: f64) -> Area {
    Area {
        x: (body.x * scale).round() as i32,
        y: (body.y * scale).round() as i32,
        width: (body.width * scale).round().max(1.0) as u32,
        height: (body.height * scale).round().max(1.0) as u32,
    }
}

/// Where the window should start, given the position saved at the last drag; `None` means "use the
/// default corner". `pos` is the window's top-left corner and `window` its size, both physical
/// pixels on the desktop; `body` is the mascot's body in physical pixels relative to the window
/// (see `body_in_physical`); `monitors` are physical pixels on the desktop.
/// With a body: the window moves by the least that brings the whole body onto the screens, so a
/// body already on a screen keeps the saved position even if the empty part of the window is off it.
/// Without one (a settings file from before the body was saved): the old centre rule.
// `Option<Area>` is "a body, or nothing": `match` forces both cases to be handled.
pub fn restore(pos: WindowPosition, window: (u32, u32), body: Option<Area>, monitors: &[Area]) -> Option<WindowPosition> {
    match body {
        Some(body) => restore_by_body(pos, body, monitors),
        None => restore_by_centre(pos, window, monitors),
    }
}

/// The rule used before the body was saved: the position stands if the window's centre is on a screen.
fn restore_by_centre(pos: WindowPosition, window: (u32, u32), monitors: &[Area]) -> Option<WindowPosition> {
    is_on_screen(pos, window.0, window.1, monitors).then_some(pos)
}

/// The body rule: the body, placed on the desktop by the window's corner, is brought onto the screens.
fn restore_by_body(pos: WindowPosition, body: Area, monitors: &[Area]) -> Option<WindowPosition> {
    let on_desktop = Area { x: pos.x + body.x, y: pos.y + body.y, ..body };
    let (x, y) = keep_on_screens(on_desktop, monitors);
    // `keep_on_screens` leaves the body alone when no screen can hold it: that is not a place to restore to.
    let (right, bottom) = (i64::from(x) + i64::from(body.width) - 1, i64::from(y) + i64::from(body.height) - 1);
    let (left, top) = (i64::from(x), i64::from(y));
    let fits = [(left, top), (right, top), (left, bottom), (right, bottom)].iter().all(|&(cx, cy)| on_a_monitor(cx, cy, monitors));
    // The window moves by the same amount the body did.
    fits.then(|| WindowPosition { x: pos.x + (x - on_desktop.x), y: pos.y + (y - on_desktop.y) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Area = Area { x: 0, y: 0, width: 1920, height: 1080 };
    const RIGHT: Area = Area { x: 1920, y: 0, width: 1920, height: 1080 };

    fn at(x: i32, y: i32) -> WindowPosition {
        WindowPosition { x, y }
    }

    #[test]
    fn inside_the_only_monitor() {
        assert!(is_on_screen(at(1500, 600), 360, 420, &[MAIN]));
    }

    #[test]
    fn on_a_second_monitor() {
        assert!(is_on_screen(at(2500, 100), 360, 420, &[MAIN, RIGHT]));
    }

    #[test]
    fn saved_on_a_monitor_that_is_gone() {
        assert!(!is_on_screen(at(2500, 100), 360, 420, &[MAIN]));
    }

    #[test]
    fn far_off_every_monitor() {
        assert!(!is_on_screen(at(-5000, -5000), 360, 420, &[MAIN, RIGHT]));
    }

    #[test]
    fn no_monitors_means_not_on_screen() {
        assert!(!is_on_screen(at(0, 0), 360, 420, &[]));
    }

    fn body(x: i32, y: i32) -> Area {
        Area { x, y, width: 150, height: 160 }
    }

    #[test]
    fn a_body_on_one_screen_stays_where_it_is() {
        assert_eq!(keep_on_screens(body(800, 400), &[MAIN]), (800, 400));
        assert_eq!(keep_on_screens(body(0, 0), &[MAIN]), (0, 0));
        assert_eq!(keep_on_screens(body(1920 - 150, 1080 - 160), &[MAIN]), (1770, 920));
    }

    #[test]
    fn the_outer_edges_of_the_desktop_stop_the_body() {
        assert_eq!(keep_on_screens(body(-40, 400), &[MAIN]), (0, 400));
        assert_eq!(keep_on_screens(body(1900, 400), &[MAIN]), (1770, 400));
        assert_eq!(keep_on_screens(body(800, -30), &[MAIN]), (800, 0));
        assert_eq!(keep_on_screens(body(800, 2000), &[MAIN]), (800, 920));
        assert_eq!(keep_on_screens(body(5000, 5000), &[MAIN]), (1770, 920), "a corner");
    }

    #[test]
    fn the_border_between_two_screens_is_not_a_wall() {
        // Half on the main screen, half on the right one: allowed, nothing is moved.
        assert_eq!(keep_on_screens(body(1850, 400), &[MAIN, RIGHT]), (1850, 400));
        assert_eq!(keep_on_screens(body(2500, 400), &[MAIN, RIGHT]), (2500, 400));
        // The far edge of the second screen is the wall.
        assert_eq!(keep_on_screens(body(3800, 400), &[MAIN, RIGHT]), (3840 - 150, 400));
    }

    #[test]
    fn a_screen_to_the_left_has_negative_coordinates() {
        let left = Area { x: -1920, y: 0, width: 1920, height: 1080 };
        assert_eq!(keep_on_screens(body(-100, 400), &[MAIN, left]), (-100, 400));
        assert_eq!(keep_on_screens(body(-2000, 400), &[MAIN, left]), (-1920, 400));
    }

    #[test]
    fn where_a_lower_screen_ends_the_body_slides_onto_the_nearest_screen() {
        // The right screen is shorter (starts 300 px lower): above it there is nothing.
        let low = Area { x: 1920, y: 300, width: 1920, height: 780 };
        // Straddling the border above the right screen's top: pushed back to the nearest whole position.
        assert_eq!(keep_on_screens(body(1850, 100), &[MAIN, low]), (1770, 100));
        // Lower down the two screens touch: free to cross.
        assert_eq!(keep_on_screens(body(1850, 500), &[MAIN, low]), (1850, 500));
    }

    #[test]
    fn with_no_screen_to_fit_on_the_position_is_left_alone() {
        assert_eq!(keep_on_screens(body(10, 10), &[]), (10, 10));
        let tiny = Area { x: 0, y: 0, width: 100, height: 100 };
        assert_eq!(keep_on_screens(body(500, 500), &[tiny]), (500, 500));
    }
    // The mascot of the drag tests, in a 360x420 window: CSS pixels, relative to the window.
    const SAVED_BODY: BodyRect = BodyRect { x: 182.0, y: 256.0, width: 156.0, height: 154.0 };
    const WINDOW: (u32, u32) = (360, 420);

    /// The saved body in physical pixels at scale 1, as `place_window` hands it to `restore`.
    fn body_at_1() -> Option<Area> {
        Some(body_in_physical(SAVED_BODY, 1.0))
    }

    #[test]
    fn a_window_pushed_against_the_left_edge_is_restored_where_it_was() {
        // The window's corner is 182 px off the screen, the body starts exactly at the edge.
        assert_eq!(restore(at(-182, 300), WINDOW, body_at_1(), &[MAIN]), Some(at(-182, 300)));
    }

    #[test]
    fn a_window_pushed_against_the_top_edge_is_restored_where_it_was() {
        assert_eq!(restore(at(500, -256), WINDOW, body_at_1(), &[MAIN]), Some(at(500, -256)));
    }

    #[test]
    fn a_window_left_on_a_disconnected_monitor_comes_back_on_a_screen() {
        // Saved on the right-hand screen; only the main one is connected now.
        let back = restore(at(2500, 100), WINDOW, body_at_1(), &[MAIN]).expect("the mascot must come back");
        let body = body_in_physical(SAVED_BODY, 1.0);
        let moved = Area { x: back.x + body.x, y: back.y + body.y, ..body };
        assert!(moved.x >= 0 && moved.x + moved.width as i32 <= 1920, "body {moved:?} is off the main screen");
        assert!(moved.y >= 0 && moved.y + moved.height as i32 <= 1080, "body {moved:?} is off the main screen");
        // Moved by the minimum: only the horizontal axis changes.
        assert_eq!(back, at(1920 - 156 - 182, 100));
    }

    #[test]
    fn a_body_that_fits_no_screen_gives_none() {
        assert_eq!(restore(at(10, 10), WINDOW, body_at_1(), &[]), None);
        let tiny = Area { x: 0, y: 0, width: 100, height: 100 };
        assert_eq!(restore(at(10, 10), WINDOW, body_at_1(), &[tiny]), None);
    }

    #[test]
    fn without_a_saved_body_the_centre_rule_still_applies() {
        assert_eq!(restore(at(1500, 600), WINDOW, None, &[MAIN]), Some(at(1500, 600)));
        assert_eq!(restore(at(2500, 100), WINDOW, None, &[MAIN]), None);
        // The old rule's weakness is kept on purpose for old files: centre off the screen = discarded.
        assert_eq!(restore(at(-182, 300), WINDOW, None, &[MAIN]), None);
    }

    #[test]
    fn the_saved_body_is_converted_to_physical_pixels_before_it_is_checked() {
        // At 150 % the body is 234x231 and starts 273 px into the window (which is 540x630).
        let body = body_in_physical(SAVED_BODY, 1.5);
        assert_eq!(body, Area { x: 273, y: 384, width: 234, height: 231 });
        let window = (540, 630);
        // Against the left edge: the body starts at the edge only with the converted offset.
        assert_eq!(restore(at(-273, 100), window, Some(body), &[MAIN]), Some(at(-273, 100)));
        // The same position with the unconverted CSS numbers would read the body as sticking out
        // by 91 px and move the window: this is the bug the conversion prevents.
        let unconverted = Area { x: 182, y: 256, width: 156, height: 154 };
        assert_ne!(restore(at(-273, 100), window, Some(unconverted), &[MAIN]), Some(at(-273, 100)));
        // Past the right edge the converted width (234, not 156) decides where the body stops.
        assert_eq!(restore(at(1800, 100), window, Some(body), &[MAIN]), Some(at(1920 - 234 - 273, 100)));
    }
}
