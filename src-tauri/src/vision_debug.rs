// Dev-only: the camera debug window (page `vision-debug.html`, never part of the release build).
// While it is open the backend sends the camera windows to it instead of the mascot, so the live
// picture and the MediaPipe points can be watched. It goes through exactly the same gate as the
// mascot (consent, mode, `confirm_open`, the one `getUserMedia` in src/vision/stream.ts) and, like
// the mascot, keeps every frame in memory only: nothing is ever written to disk.

use crate::camera::state::Purpose;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub const LABEL: &str = "vision-debug";

// `AtomicBool`: a bool that several threads may read and write without a Mutex. Only a debug build
// ever sets it, so in release the camera windows always go to the mascot.
static OPEN: AtomicBool = AtomicBool::new(false);
/// True when the camera window handed out last went to the debug window (so it alone may use the camera).
static DEBUG_HOLDS: AtomicBool = AtomicBool::new(false);

/// Picks the page that gets a new camera window and remembers it. A calibration always goes to the
/// mascot, which asked for it and saves the result; everything else goes to the debug window while it is open.
pub fn route(purpose: Purpose) -> &'static str {
    let debug = OPEN.load(Ordering::SeqCst) && purpose != Purpose::Calibration;
    DEBUG_HOLDS.store(debug, Ordering::SeqCst);
    if debug { LABEL } else { "main" }
}

/// The page holding the current camera window: the only one whose WebView2 camera prompt is let through.
pub fn holder() -> &'static str {
    if DEBUG_HOLDS.load(Ordering::SeqCst) { LABEL } else { "main" }
}

/// The debug page finished loading and listens: hand it the camera now (a window granted while it
/// was still loading went to nobody).
pub fn page_ready(app: &AppHandle) {
    if cfg!(debug_assertions) && OPEN.load(Ordering::SeqCst) {
        crate::camera::restart(app);
    }
}

/// Opens the debug window (or focuses it). Does nothing in a release build.
pub fn open(app: &AppHandle) {
    if !cfg!(debug_assertions) {
        return;
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("vision-debug.html".into()))
        .title("Buddy - camera (debug)")
        .inner_size(900.0, 760.0)
        .center()
        .build();
    match built {
        Ok(window) => {
            // The camera moves here once the page says it is ready (`page_ready`).
            OPEN.store(true, Ordering::SeqCst);
            let app = app.clone();
            // Closing the window hands the camera back to the mascot.
            window.on_window_event(move |event| {
                if matches!(event, WindowEvent::Destroyed) {
                    OPEN.store(false, Ordering::SeqCst);
                    crate::camera::restart(&app);
                }
            });
        }
        Err(e) => eprintln!("vision debug: could not open the window: {e}"),
    }
}
