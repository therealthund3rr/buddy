// Decides whether a saved window position is still usable. Pure logic: monitors are passed in.

use crate::settings::WindowPosition;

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
}
