// Carrying the mascot with the mouse. The page only says "started", "step" and "ended"; this file
// reads the cursor, moves the window after it and keeps the mascot on the screens. It does not use
// the OS's own window drag: that one hides the motion from the page (no animation while carried)
// and lets the window be dropped anywhere, even off every screen.

use crate::hit_test::Rect;
use crate::placement::{self, Area};
use crate::settings::{BodyRect, SettingsStore, WindowPosition};
use serde::Serialize;
use std::sync::Mutex;
use std::time::Instant;
use tauri::{PhysicalPosition, State, WebviewWindow};

/// The drag in progress, if any. Registered with `app.manage`.
#[derive(Default)]
pub struct DragState(Mutex<Option<Drag>>);

pub struct Drag {
    /// Where the cursor holds the window: cursor minus the window's top-left corner, physical pixels.
    grab: (f64, f64),
    /// The mascot's body inside the window (logical pixels): the part that must stay on a screen.
    body: Rect,
    /// The screens, read once when the drag starts.
    monitors: Vec<Area>,
    last_position: (i32, i32),
    last_step: Instant,
    /// Smoothed speed of the window, logical pixels per second.
    speed: (f64, f64),
}

/// What one step tells the page, so it can animate the mascot. Lengths are logical (CSS) pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DragStep {
    pub vx: f64,
    pub vy: f64,
    /// How far past a screen edge the cursor is pulling (0 when the mascot is free to follow).
    pub push_x: f64,
    pub push_y: f64,
    /// The mouse button is no longer down: the page must end the drag (it may have missed the release).
    pub released: bool,
}

/// The body rectangle on the desktop (physical pixels) for a window whose corner is at `origin`.
fn body_on_desktop(origin: (i32, i32), body: Rect, scale: f64) -> Area {
    Area {
        x: origin.0 + (body.x * scale).round() as i32,
        y: origin.1 + (body.y * scale).round() as i32,
        width: (body.width * scale).round().max(1.0) as u32,
        height: (body.height * scale).round().max(1.0) as u32,
    }
}

/// Pure: where the window goes when the cursor asks for `wanted` (its top-left corner), and how far
/// short of that it stops because the body would leave the screens. Physical pixels.
fn follow(wanted: (i32, i32), body: Rect, scale: f64, monitors: &[Area]) -> ((i32, i32), (i32, i32)) {
    let asked = body_on_desktop(wanted, body, scale);
    let (x, y) = placement::keep_on_screens(asked, monitors);
    let position = (wanted.0 + (x - asked.x), wanted.1 + (y - asked.y));
    (position, (wanted.0 - position.0, wanted.1 - position.1))
}

/// The user pressed on the mascot and moved: from now on `drag_step` makes the window follow the cursor.
/// `body` is the mascot's body inside the window, in CSS pixels.
#[tauri::command]
pub fn drag_start(body: Rect, window: WebviewWindow, state: State<DragState>) -> Result<(), String> {
    // `map_err(|e| e.to_string())?`: a failed OS call becomes the error text the page receives.
    let cursor = window.cursor_position().map_err(|e| e.to_string())?;
    let origin = window.outer_position().map_err(|e| e.to_string())?;
    let monitors = window
        .available_monitors()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|m| Area { x: m.position().x, y: m.position().y, width: m.size().width, height: m.size().height })
        .collect();
    *state.0.lock().unwrap() = Some(Drag {
        grab: (cursor.x - f64::from(origin.x), cursor.y - f64::from(origin.y)),
        body,
        monitors,
        last_position: (origin.x, origin.y),
        last_step: Instant::now(),
        speed: (0.0, 0.0),
    });
    Ok(())
}

/// One step of the drag (the page calls it every animation frame): moves the window to the cursor,
/// stopping at the edge of the screens, and reports the motion.
#[tauri::command]
pub fn drag_step(window: WebviewWindow, state: State<DragState>) -> Result<DragStep, String> {
    let mut guard = state.0.lock().unwrap();
    // `as_mut()` borrows the drag inside the Option so it can be updated in place.
    let Some(drag) = guard.as_mut() else {
        return Ok(DragStep { vx: 0.0, vy: 0.0, push_x: 0.0, push_y: 0.0, released: true });
    };
    let cursor = window.cursor_position().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let wanted = ((cursor.x - drag.grab.0).round() as i32, (cursor.y - drag.grab.1).round() as i32);
    let (position, short) = follow(wanted, drag.body, scale, &drag.monitors);
    if position != drag.last_position {
        window.set_position(PhysicalPosition::new(position.0, position.1)).map_err(|e| e.to_string())?;
    }
    let now = Instant::now();
    let dt = now.duration_since(drag.last_step).as_secs_f64();
    // Two steps in the same millisecond would divide by almost nothing: keep the old speed then.
    if dt >= 0.002 {
        let moved = (f64::from(position.0 - drag.last_position.0) / scale / dt, f64::from(position.1 - drag.last_position.1) / scale / dt);
        // Smoothed, so one late frame does not read as a jerk.
        drag.speed = (drag.speed.0 * 0.6 + moved.0 * 0.4, drag.speed.1 * 0.6 + moved.1 * 0.4);
        drag.last_step = now;
        drag.last_position = position;
    }
    Ok(DragStep {
        vx: drag.speed.0,
        vy: drag.speed.1,
        push_x: f64::from(short.0) / scale,
        push_y: f64::from(short.1) / scale,
        released: !crate::click_through::primary_button_down(),
    })
}

/// The mascot was put down: remember where, for the next start.
#[tauri::command]
pub fn drag_end(window: WebviewWindow, state: State<DragState>, store: State<SettingsStore>) -> Result<(), String> {
    // `take()` empties the Option: a second `drag_end` for the same drag finds nothing and saves nothing.
    // `let ... else` leaves early when the pattern does not match; `drag` keeps the body the page gave at the start.
    let Some(drag) = state.0.lock().unwrap().take() else {
        return Ok(());
    };
    let origin = window.outer_position().map_err(|e| e.to_string())?;
    let body = BodyRect { x: drag.body.x, y: drag.body.y, width: drag.body.width, height: drag.body.height };
    // Position and body are saved together: the body is what the next start checks against the screens.
    store
        .update(|s| {
            s.window_position = Some(WindowPosition { x: origin.x, y: origin.y });
            s.window_body = Some(body);
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area { x: 0, y: 0, width: 1920, height: 1080 };
    // The mascot in the bottom-right of a 360x420 window.
    const BODY: Rect = Rect { x: 182.0, y: 256.0, width: 156.0, height: 154.0 };

    #[test]
    fn in_the_open_the_window_goes_where_the_cursor_asks() {
        assert_eq!(follow((500, 300), BODY, 1.0, &[SCREEN]), ((500, 300), (0, 0)));
    }

    #[test]
    fn the_empty_part_of_the_window_may_leave_the_screen_but_the_body_may_not() {
        // The body starts 182 px into the window: the window's corner can go that far off the left edge.
        assert_eq!(follow((-182, 300), BODY, 1.0, &[SCREEN]), ((-182, 300), (0, 0)));
        let (position, short) = follow((-240, 300), BODY, 1.0, &[SCREEN]);
        assert_eq!(position, (-182, 300));
        assert_eq!(short, (-58, 0), "the cursor pulls 58 px further left than the mascot can go");
    }

    #[test]
    fn the_scale_factor_sizes_the_body_in_physical_pixels() {
        // At 150 % the body is 234 px wide and starts 273 px into the window.
        let (position, short) = follow((1500, 0), BODY, 1.5, &[SCREEN]);
        assert_eq!(position.0, 1920 - 273 - 234);
        assert_eq!(short.0, 1500 - position.0);
    }
}
