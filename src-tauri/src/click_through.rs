// Click-through glue: keeps the window transparent to the mouse except over the regions the UI
// reports. A webview cannot see the mouse once the window ignores it, so Rust polls the cursor.

use crate::hit_test::{self, Rect};
// `Mutex` allows one thread at a time to touch the data inside; it is how the polling thread and
// the command (running on another thread) share the region list safely.
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, State};

const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Interactive regions last reported by the UI, in logical pixels.
// `derive(Default)` generates `HitRegions::default()` (an empty list) so we need not write it.
#[derive(Default)]
pub struct HitRegions(Mutex<Vec<Rect>>);

/// Called by the UI whenever the mascot or bubble moves, resizes, appears or disappears.
#[tauri::command]
pub fn set_hit_regions(regions: Vec<Rect>, state: State<HitRegions>) {
    // `lock()` waits for its turn and returns a guard; `unwrap` only fails if another thread
    // panicked while holding the lock, which would already be fatal (panic = abort).
    *state.0.lock().unwrap() = regions;
}

// `#[cfg(windows)]` compiles the item only on Windows; the twin below is used everywhere else.
/// True while the button the user clicks with is held: the left one, or the right one for a
/// left-handed mouse (the "swap buttons" setting; the key state below is about the physical button).
#[cfg(windows)]
pub fn primary_button_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    // `unsafe`: calling into the Windows C API, which Rust cannot check. These calls only read
    // state. The high bit of the key state means "currently down".
    unsafe {
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(i32::from(button)) < 0
    }
}

#[cfg(not(windows))]
pub fn primary_button_down() -> bool {
    false
}

/// Starts the polling thread. It calls `set_ignore_cursor_events` only when the answer changes.
pub fn start(app: &AppHandle) {
    // `AppHandle` is a cheap clonable handle; the thread needs its own copy because it outlives this function.
    let app = app.clone();
    // `move` transfers `app` into the closure, which runs on the new thread.
    std::thread::spawn(move || {
        // `let ... else`: bind the value if it matches the pattern, otherwise run the `else` block (which must leave).
        let Some(window) = app.get_webview_window("main") else { return };
        // Window state is unknown at start (the OS default is "not ignoring"), so force the first call.
        let mut ignoring: Option<bool> = None;
        loop {
            std::thread::sleep(POLL_INTERVAL);
            // Position, scale and cursor are re-read each poll: the window may have been dragged
            // to another monitor with different scaling.
            let (Ok(cursor), Ok(origin), Ok(scale)) =
                (window.cursor_position(), window.inner_position(), window.scale_factor())
            else {
                continue;
            };
            let local = hit_test::to_local((cursor.x, cursor.y), (origin.x, origin.y), scale);
            // `.clone()` copies the list so the lock is released at once instead of being held while we call the OS.
            let regions = app.state::<HitRegions>().0.lock().unwrap().clone();
            let want = hit_test::should_ignore(local, &regions, ignoring.unwrap_or(false), primary_button_down());
            if ignoring != Some(want) && window.set_ignore_cursor_events(want).is_ok() {
                ignoring = Some(want);
            }
        }
    });
}
