// Strict mode: full-screen overlay windows, one per monitor, that cover the desktop during a
// stretch break. This is the OS glue (windows, key state, a watcher thread); the decisions it
// follows are pure and tested in `policy.rs` and `hold.rs`.
//
// Safety rules (spec, non-negotiable): the screen block always has a way out and never really
// blocks the OS. So this module NEVER locks the workstation, hooks the keyboard or mouse,
// blocks input or grabs the cursor. The overlays are ordinary borderless always-on-top
// windows: Alt-Tab and Task Manager keep working. The exits are always armed:
//   1. hold the on-screen button for 3 s,
//   2. hold Esc for 3 s (read by polling the key state here, so it works even if the page is stuck),
//   3. the failsafe timer closes everything when the break ends, even if the page never reports back.

mod hold;
pub mod policy;

use crate::exercises::{self, Exercise};
use crate::placement::Area;
use crate::runtime;
use hold::{HoldTracker, HOLD_MS};
use policy::Outcome;
use serde::Serialize;
// `Mutex` lets the watcher thread and the command threads take turns on the break state.
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

/// How often the watcher looks at the exit controls and the deadline.
const WATCH_INTERVAL: Duration = Duration::from_millis(50);

/// What the overlay page needs to draw the break.
#[derive(Debug, Clone, Serialize)]
pub struct BreakInfo {
    pub exercises: Vec<Exercise>,
    /// Seconds since the break started, so a page that loads late joins the sequence in the right place.
    pub elapsed_secs: f64,
    /// How long the emergency button must be held (shown as a filling bar).
    pub hold_ms: u64,
}

struct Active {
    id: u64,
    labels: Vec<String>,
    started: Instant,
    exercises: Vec<Exercise>,
    /// Set by the page while the emergency button is pressed.
    button_down: bool,
}

/// The break in progress, if any. Lives inside `Runtime`.
#[derive(Default)]
pub struct Breaks {
    active: Mutex<Option<Active>>,
    next_id: AtomicU64,
}

impl Breaks {
    pub fn is_active(&self) -> bool {
        self.active.lock().unwrap().is_some()
    }

    pub fn info(&self) -> Option<BreakInfo> {
        // `as_ref().map(...)` borrows the value inside the Option instead of moving it out.
        self.active.lock().unwrap().as_ref().map(|a| BreakInfo {
            exercises: a.exercises.clone(),
            elapsed_secs: a.started.elapsed().as_secs_f64(),
            hold_ms: HOLD_MS,
        })
    }

    /// The page reports whether the emergency button is down right now.
    pub fn set_button_down(&self, down: bool) {
        if let Some(active) = self.active.lock().unwrap().as_mut() {
            active.button_down = down;
        }
    }

    /// Clears the break and returns its window labels, if it is the one asked for (`id`) or any
    /// break (`None`). Whoever gets `Some` owns closing the windows, so only one caller ever does.
    fn take(&self, id: Option<u64>) -> Option<Vec<String>> {
        let mut guard = self.active.lock().unwrap();
        if guard.as_ref().is_some_and(|a| id.is_none_or(|wanted| wanted == a.id)) {
            guard.take().map(|a| a.labels)
        } else {
            None
        }
    }

    /// The button state of break `id`, or `None` once that break is over.
    fn button_down_of(&self, id: u64) -> Option<bool> {
        self.active.lock().unwrap().as_ref().filter(|a| a.id == id).map(|a| a.button_down)
    }
}

/// How many monitors the system reports.
pub fn monitor_count(app: &AppHandle) -> usize {
    app.available_monitors().map(|m| m.len()).unwrap_or(0)
}

/// Opens one overlay per monitor and starts the watcher. False (nothing left open) when it cannot:
/// the caller then falls back to the plain bubble.
pub fn begin(app: &AppHandle, breaks: &Breaks, exercises: &[Exercise]) -> bool {
    if exercises.is_empty() {
        return false;
    }
    let monitors = match app.available_monitors() {
        Ok(list) => list,
        Err(e) => {
            eprintln!("overlay: could not list the monitors: {e}");
            return false;
        }
    };
    let areas: Vec<Area> =
        monitors.iter().map(|m| Area { x: m.position().x, y: m.position().y, width: m.size().width, height: m.size().height }).collect();
    let plans = policy::plan_overlays(&areas);
    if plans.is_empty() {
        return false;
    }

    let id = breaks.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    let started = Instant::now();
    {
        let mut active = breaks.active.lock().unwrap();
        if active.is_some() {
            return false; // a break is already running
        }
        // Registered before the windows exist, so a page that loads quickly can already ask for it.
        *active = Some(Active {
            id,
            labels: plans.iter().map(|p| p.label.clone()).collect(),
            started,
            exercises: exercises.to_vec(),
            button_down: false,
        });
    } // the lock is released here: building windows below must not hold it
    // The break is marked active: close any camera window now, before the overlays are built.
    crate::camera::tick(app);

    for plan in &plans {
        if let Err(e) = open_window(app, plan) {
            eprintln!("overlay: could not open {}: {e}", plan.label);
            // Close what was opened and clear the state, so nothing half-covers the screen.
            if let Some(labels) = breaks.take(Some(id)) {
                close_windows(app, &labels);
            }
            return false;
        }
    }
    watch(app.clone(), id, started, Duration::from_secs(policy::failsafe_secs(exercises::total_seconds(exercises))));
    true
}

fn open_window(app: &AppHandle, plan: &policy::OverlayPlan) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, &plan.label, WebviewUrl::App("overlay.html".into()))
        .title("Buddy overlay")
        .decorations(false)
        .resizable(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // Hidden until it sits on its monitor, so it never flashes at the default size and place.
        .visible(false)
        .build()?;
    // Physical pixels: the plan holds the monitor's own rectangle.
    window.set_position(PhysicalPosition::new(plan.area.x, plan.area.y))?;
    window.set_size(PhysicalSize::new(plan.area.width, plan.area.height))?;
    window.show()
}

/// Closes the overlay windows with these labels.
pub fn close_windows(app: &AppHandle, labels: &[String]) {
    for label in labels {
        if let Some(window) = app.get_webview_window(label) {
            // `destroy` closes the window at once, without asking the page.
            if let Err(e) = window.destroy() {
                eprintln!("overlay: could not close {label}: {e}");
            }
        }
    }
}

/// Ends the break (`id`, or whichever is running for `None`) and closes its windows.
/// True if there was one: only that caller goes on to log and answer.
pub fn end(app: &AppHandle, breaks: &Breaks, id: Option<u64>) -> bool {
    match breaks.take(id) {
        Some(labels) => {
            close_windows(app, &labels);
            true
        }
        None => false,
    }
}

/// The watcher: arms the Esc exit and the page's button exit, and closes the break at the
/// failsafe deadline. It only reads key state; it never blocks or intercepts input.
fn watch(app: AppHandle, id: u64, started: Instant, failsafe: Duration) {
    // `move` hands `app` to the new thread, which outlives this function.
    std::thread::spawn(move || {
        let mut esc = HoldTracker::new(HOLD_MS);
        let mut button = HoldTracker::new(HOLD_MS);
        loop {
            std::thread::sleep(WATCH_INTERVAL);
            let Some(button_down) = app.state::<runtime::Runtime>().breaks().button_down_of(id) else {
                return; // the break ended some other way (finished, paused)
            };
            let elapsed = started.elapsed();
            let now_ms = elapsed.as_millis() as u64;
            // Both trackers are fed on every pass, even if the first already fired, so neither goes stale.
            let esc_held = esc.update(now_ms, escape_down());
            let button_held = button.update(now_ms, button_down);
            if esc_held || button_held {
                runtime::end_break(&app, Some(id), Outcome::EmergencyExit);
                return;
            }
            if elapsed >= failsafe {
                runtime::end_break(&app, Some(id), Outcome::Completed);
                return;
            }
        }
    });
}

// `#[cfg(windows)]` compiles the item only on Windows; the twin below is used everywhere else.
#[cfg(windows)]
fn escape_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
    // `unsafe`: a call into the Windows C API. It only READS whether the key is down right now (the
    // high bit of the result); it does not hook, block or consume any input.
    unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE)) < 0 }
}

#[cfg(not(windows))]
fn escape_down() -> bool {
    false
}
