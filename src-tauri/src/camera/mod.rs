// The camera, backend side. This module never touches the camera itself (the webview does, in
// src/vision/): it decides *when* the page may open it, tells the page to stop, and answers the
// WebView2 permission request. The rules live in `state` (pure, tested); this file is the glue.
//
// How the browser camera permission works here (read from the wry 0.57 and tauri 2.12 sources):
// - Tauri lets the app answer the WebView2 `PermissionRequested` event (`Builder::on_permission_request`).
//   Buddy answers `Deny` for every camera request outside an open, consented window, `Deny` for the
//   microphone and for every other permission kind, and `Default` (WebView2's own prompt) only for a
//   camera request inside a window. It never answers `Allow`.
// - With `Default`, WebView2 shows its own Allow/Block prompt the first time. If the user ticks
//   "remember", WebView2 stores the choice in its profile folder and later requests are *not* shown to
//   Buddy's handler at all. That is why the stream is also gated by `confirm_open`, a call to this module.
// - Revoking a remembered grant: delete the WebView2 profile folder (`%LOCALAPPDATA%\thund3rr.buddy\EBWebView`)
//   while Buddy is closed. Windows also has its own switch: Settings > Privacy > Camera.

pub mod metrics;
pub mod state;

use crate::settings::{Settings, SettingsStore};
use state::{Action, CalibrationRefusal, CameraState, Mode, Outcome, Status};
use crate::diary::Diary;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// How often the backend checks whether a window must open or close.
const TICK: Duration = Duration::from_secs(1);

/// The camera state shared between the tick thread and the commands.
pub struct Camera {
    state: Mutex<CameraState>,
    start: Instant,
    /// `camera.log` in Buddy's data folder: when camera windows open, close and fail, and why the
    /// camera is not allowed. Words and counts only, never anything the camera saw.
    diary: Diary,
    /// The last "why (not) allowed" line written, so it is written only when it changes.
    last_gate: Mutex<String>,
    /// Windows in a row that failed or saw nothing.
    failures: Mutex<u32>,
}

/// After this many failed windows in a row the user is told that the webcam does not open.
const FAILURES_BEFORE_TELLING: u32 = 3;

impl Camera {
    /// Starts from the saved mode and consent (default: off, no consent).
    pub fn new(settings: &Settings, diary: Diary) -> Camera {
        let camera = Camera {
            state: Mutex::new(CameraState::new(settings.camera_mode, settings.camera_consent, settings.camera_suggestion)),
            start: Instant::now(),
            diary,
            last_gate: Mutex::new(String::new()),
            failures: Mutex::new(0),
        };
        camera.note("--- Buddy started ---");
        camera
    }

    /// Adds one line to the camera diary.
    pub fn note(&self, text: &str) {
        self.diary.note(text);
    }

    /// Writes down what decides whether the camera may open, when it differs from the last time.
    fn note_gate(&self, gate: String) {
        let mut last = self.last_gate.lock().unwrap();
        if *last != gate {
            self.note(&gate);
            *last = gate;
        }
    }

    fn now(&self) -> u64 {
        self.start.elapsed().as_secs()
    }

    pub fn status(&self) -> Status {
        self.state.lock().unwrap().status()
    }

    pub fn confirm_open(&self, id: u64) -> bool {
        self.state.lock().unwrap().confirm_open(id)
    }

    /// The page's stream for window `id` is open: the window's own time starts now (see `CameraState::stream_started`).
    pub fn stream_started(&self, id: u64) -> bool {
        let now = self.now();
        self.state.lock().unwrap().stream_started(id, now)
    }

    /// Whether the WebView2 camera request may be passed on to WebView2's own prompt.
    pub fn permission_ok(&self) -> bool {
        self.state.lock().unwrap().permission_ok()
    }

    /// Whether camera decisions from the page may be accepted right now (see `CameraState::accepts_reports`).
    pub fn accepts_reports(&self) -> bool {
        self.state.lock().unwrap().accepts_reports()
    }

    /// Whether the open window samples for as long as it lasts (see `CameraState::reports_continuously`).
    pub fn reports_continuously(&self) -> bool {
        self.state.lock().unwrap().reports_continuously()
    }

    /// Whether a calibration result may be accepted right now.
    pub fn accepts_calibration(&self) -> bool {
        self.state.lock().unwrap().accepts_calibration()
    }

    pub fn set_mode(&self, mode: Mode) {
        self.state.lock().unwrap().set_mode(mode);
    }

    pub fn set_consent(&self, consent: bool) {
        self.state.lock().unwrap().set_consent(consent);
    }

    pub fn set_available(&self, available: bool) {
        self.state.lock().unwrap().set_available(available);
    }

    /// Asks for the next window to be a calibration one. It still goes through the same gate as any
    /// window (consent, pause, break; the mode may be "Spenta"): this only changes what the next window is for.
    pub fn request_calibration(&self, samples: u32) -> Result<(), CalibrationRefusal> {
        let now = self.now();
        self.state.lock().unwrap().request_calibration(now, samples)
    }

    /// Whether a drink may be reported right now (a drink-watch window is open and allowed).
    pub fn accepts_drink(&self) -> bool {
        self.state.lock().unwrap().accepts_drink()
    }

    pub fn test_succeeded(&self, suggested: Mode) {
        self.state.lock().unwrap().test_succeeded(suggested);
    }

    /// Returns true when the user should now be told that the webcam does not open: exactly once,
    /// at the third failed window in a row (a good window starts the count again).
    pub fn window_ended(&self, id: u64, outcome: Outcome) -> bool {
        self.note(&format!("window {id} ended by the page: samples={} failed={}", outcome.samples, outcome.failed));
        let now = self.now();
        self.state.lock().unwrap().window_ended(id, now, jitter(), outcome);
        let mut failures = self.failures.lock().unwrap();
        *failures = if outcome.failed { *failures + 1 } else { 0 };
        *failures == FAILURES_BEFORE_TELLING
    }
}

/// A random number in [0, 1) for spacing windows. The clock's sub-second part is plenty: nothing
/// here is security-relevant, and it avoids a dependency.
fn jitter() -> f64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    (nanos % 10_000) as f64 / 10_000.0
}

/// Applies a camera setting change. A change that *revokes* camera use (consent off, mode off)
/// is applied first and saved second, and a failed save is still reported afterwards: the camera
/// must stop even when the disk is full. A change that *enables* camera use is saved first and
/// applied only if saving worked, so memory never allows more than the file does.
// `impl FnOnce`: any closure that can be called once; `save` and `apply` are closures built by the caller.
pub fn change_setting(revokes: bool, save: impl FnOnce() -> std::io::Result<()>, apply: impl FnOnce()) -> Result<(), String> {
    if revokes {
        apply();
        save().map_err(|e| e.to_string())
    } else {
        save().map_err(|e| e.to_string())?;
        apply();
        Ok(())
    }
}

/// Runs one decision step now and tells the page what to do. Called every second, and at once
/// whenever the mode, the consent or the pause changes, so a stop never waits for the next second.
pub fn tick(app: &AppHandle) {
    let camera = app.state::<Camera>();
    let paused = app.state::<SettingsStore>().get().paused;
    // While a strict-break overlay covers the screen the camera stays off (decided for the MVP: the
    // user is away from the desk, stretching).
    let runtime = app.state::<crate::runtime::Runtime>();
    let break_active = runtime.breaks().is_active();
    // Without guidelines.toml there are no rules and no camera section to revoke from: stay off.
    let guidelines_loaded = runtime.has_guidelines();
    let (action, gate) = {
        let mut state = camera.state.lock().unwrap();
        state.set_paused(paused);
        state.set_break_active(break_active);
        state.set_guidelines_loaded(guidelines_loaded);
        let action = state.tick(camera.now(), jitter());
        (action, state.gate())
    };
    camera.note_gate(gate);
    // The lock is released before emitting: events can call back into commands.
    match action {
        Action::Start(grant) => {
            // Only one page owns the camera: the mascot, or the dev-only debug window while it is open.
            let target = crate::vision_debug::route(grant.purpose);
            camera.note(&format!("window {} granted to '{target}': {:?}, watch_drink={}", grant.id, grant.purpose, grant.watch_drink));
            let _ = app.emit_to(target, "camera-window", grant);
        }
        Action::Stop(id) => {
            camera.note(&format!("window {id} stopped by the backend"));
            let _ = app.emit("camera-stop", id);
        }
        Action::Nothing => {}
    }
}

/// A water reminder is on screen: ask for a drink-watch window. Returns whether the camera will look
/// (false with the camera "Spenta", no consent, paused, ...).
pub fn watch_drink(app: &AppHandle) -> bool {
    let camera = app.state::<Camera>();
    let accepted = camera.state.lock().unwrap().request_drink_watch(camera.now());
    if accepted {
        tick(app);
    }
    accepted
}

/// Stops watching for a drink (seen, or the reminder is gone). Regular windows go on as scheduled.
pub fn end_drink_watch(app: &AppHandle) {
    let camera = app.state::<Camera>();
    let id = camera.state.lock().unwrap().end_drink_watch(camera.now(), jitter());
    if let Some(id) = id {
        let _ = app.emit("camera-stop", id);
    }
}

/// Ends the open window now (the page is told to stop) and lets the next one start at once.
pub fn restart(app: &AppHandle) {
    let camera = app.state::<Camera>();
    let id = camera.state.lock().unwrap().restart(camera.now());
    if let Some(id) = id {
        // Every page hears the stop; only the one running window `id` acts on it.
        let _ = app.emit("camera-stop", id);
    }
    tick(app);
}

/// Starts the once-a-second loop.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(TICK);
            tick(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn failing_save() -> std::io::Result<()> {
        Err(std::io::Error::other("disk full"))
    }

    #[test]
    fn revoking_stops_the_camera_even_when_the_save_fails() {
        let applied = Cell::new(false);
        let result = change_setting(true, failing_save, || applied.set(true));
        assert!(applied.get(), "the camera was stopped");
        assert_eq!(result, Err("disk full".to_string()), "and the error is still reported");
    }

    #[test]
    fn revoking_with_a_good_save_applies_and_succeeds() {
        let applied = Cell::new(false);
        assert_eq!(change_setting(true, || Ok(()), || applied.set(true)), Ok(()));
        assert!(applied.get());
    }

    #[test]
    fn enabling_is_applied_only_if_the_save_worked() {
        let applied = Cell::new(false);
        assert!(change_setting(false, failing_save, || applied.set(true)).is_err());
        assert!(!applied.get(), "a failed save must not enable the camera");
        assert_eq!(change_setting(false, || Ok(()), || applied.set(true)), Ok(()));
        assert!(applied.get());
    }
}
