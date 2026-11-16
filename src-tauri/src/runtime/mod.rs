// The runtime: a background loop that samples activity every few seconds, feeds the rules engine
// and the scheduler (through `core`), and tells the webview what to show. The user's answers
// come back through commands and end up in SQLite. All decisions live in `core` (pure, tested);
// this file only does the plumbing: threads, clock, storage, events.

mod core;
mod progress;
mod sustained;

use self::core::{guided_hold_until, Core, LogEntry, ReminderView};
pub use self::core::UiState;
use crate::activity::{self, ActivitySource};
use crate::camera::metrics::{CameraReport, VisionConfig};
use crate::exercises::{self, Exercise};
use crate::overlay::policy::{self, Outcome, Presentation};
use crate::overlay::{self, BreakInfo, Breaks};
use crate::rules::engine::{IntervalOverrides, Response};
use crate::rules::guidelines::Guidelines;
use crate::settings::panel::{self, Change, PanelView};
use crate::settings::{Settings, SettingsStore};
use crate::storage::{EventKind, Storage};
pub use progress::Progress;
use std::path::Path;
// `Mutex` lets the loop thread and the command threads take turns on the shared core.
use std::sync::Mutex;
use std::time::{Duration, Instant};
// `Emitter` and `Manager` are traits: importing them makes `emit` and `state` callable.
use tauri::{AppHandle, Emitter, Manager};

/// How often the loop samples the activity and ticks the engine (spec: every few seconds).
const TICK: Duration = Duration::from_secs(5);

/// The monotonic seconds the engine and scheduler run on. Debug builds can speed it up.
struct Clock {
    start: Instant,
    scale: f64,
}

/// Reads the dev-only speed-up. `1.0` (real time) unless `BUDDY_TIME_SCALE` holds a number above 1.
// `Option<&str>` is "a text, or nothing"; passing it in (instead of reading the environment
// here) keeps the function testable.
fn parse_scale(value: Option<&str>) -> f64 {
    value.and_then(|v| v.trim().parse::<f64>().ok()).filter(|s| s.is_finite() && *s > 1.0).unwrap_or(1.0)
}

/// Whole seconds of engine time after `elapsed` real time at `scale` times real speed.
fn scaled_seconds(elapsed: Duration, scale: f64) -> u64 {
    (elapsed.as_secs_f64() * scale) as u64
}

impl Clock {
    fn new() -> Clock {
        // The speed-up exists only in debug builds: a release build ignores the variable entirely.
        let scale = if cfg!(debug_assertions) { parse_scale(std::env::var("BUDDY_TIME_SCALE").ok().as_deref()) } else { 1.0 };
        if scale > 1.0 {
            eprintln!("[runtime] dev time scale x{scale}: intervals are shortened");
        }
        Clock { start: Instant::now(), scale }
    }

    fn now(&self) -> u64 {
        scaled_seconds(self.start.elapsed(), self.scale)
    }
}

/// What exists only when `guidelines.toml` loaded: without it there are no reminders at all.
struct Live {
    guidelines: Guidelines,
    core: Mutex<Core>,
}

/// Shared state, registered with `app.manage` so commands and the loop can reach it.
pub struct Runtime {
    storage: Storage,
    clock: Clock,
    live: Option<Live>,
    /// The guided-stretching sequence; empty when `exercises.toml` could not be used.
    exercises: Vec<Exercise>,
    /// The strict-mode break in progress, if any.
    breaks: Breaks,
}

/// Turns the text sent by the UI into an engine response.
fn parse_response(text: &str) -> Result<Response, String> {
    match text {
        "done" => Ok(Response::Done),
        "postpone" => Ok(Response::Postpone),
        "ignore" => Ok(Response::Ignore),
        other => Err(format!("unknown response {other:?}")),
    }
}

impl Runtime {
    /// Loads the guidelines and the exercises (logging why if unusable) and opens the database.
    pub fn open(guidelines_path: &Path, exercises_path: &Path, db_path: &Path, overrides: IntervalOverrides) -> Runtime {
        let clock = Clock::new();
        let exercises = exercises::load_or_log(exercises_path);
        let live = Guidelines::load_or_log(guidelines_path).map(|guidelines| {
            let mut core = Core::new(&guidelines, overrides, clock.now());
            core.set_stretch_available(!exercises.is_empty());
            Live { guidelines, core: Mutex::new(core) }
        });
        // The folder may not exist on the very first start.
        if let Some(dir) = db_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Runtime { storage: Storage::open(db_path), clock, live, exercises, breaks: Breaks::default() }
    }

    pub fn breaks(&self) -> &Breaks {
        &self.breaks
    }

    pub fn exercises(&self) -> &[Exercise] {
        &self.exercises
    }

    /// Starts a strict-mode break (overlays on every monitor). False when it could not open.
    fn start_break(&self, app: &AppHandle) -> bool {
        // `begin` stops the camera itself, between marking the break active and building the windows.
        let opened = overlay::begin(app, &self.breaks, &self.exercises);
        if opened {
            // Exercising is not being away: hold the user present for the whole break. `end_break` releases it.
            self.guided_session_started(exercises::total_seconds(&self.exercises));
        }
        opened
    }

    /// A guided session (stretching or eye break in the bubble, or the strict break) starts and lasts
    /// about `seconds`: the idle reset leaves the user alone until then. The hold runs out by itself.
    pub fn guided_session_started(&self, seconds: u64) {
        if let Some(live) = &self.live {
            live.core.lock().unwrap().hold_presence(guided_hold_until(self.clock.now(), seconds));
        }
    }

    /// The guided session is over, however it ended: the input and the camera decide again.
    pub fn guided_session_ended(&self) {
        if let Some(live) = &self.live {
            live.core.lock().unwrap().release_presence();
        }
    }

    /// True when `guidelines.toml` loaded (the camera and the reminders depend on it).
    pub fn has_guidelines(&self) -> bool {
        self.live.is_some()
    }

    /// What the overlay page needs to draw the running break.
    pub fn break_info(&self) -> Option<BreakInfo> {
        self.breaks.info()
    }

    /// A guided stretching session reached its end: answers the open reminder "Fatto", logs the
    /// session, and returns the sprite state to play next.
    pub fn complete_stretch(&self, settings: &Settings) -> Result<&'static str, String> {
        let live = self.live()?;
        let glass = live.guidelines.rules.hydration.glass_ml.effective(settings.glass_ml);
        let answered = live.core.lock().unwrap().complete_stretch(glass, self.clock.now());
        answered.logs.iter().for_each(|entry| self.log(entry));
        Ok(answered.mascot)
    }

    /// Like `complete_stretch`, for a session the mascot's bubble ran for reminder `display`:
    /// the reminder is answered only if it is still the open one. Also returns whether that display
    /// was the open one (and is now closed), so the caller can stop its drink watch.
    pub fn complete_stretch_shown(&self, display: u64, settings: &Settings) -> Result<(&'static str, bool), String> {
        let live = self.live()?;
        let glass = live.guidelines.rules.hydration.glass_ml.effective(settings.glass_ml);
        // Both questions are asked under one lock, so the display cannot change in between.
        let (answered, was_open) = {
            let mut core = live.core.lock().unwrap();
            let was_open = core.is_showing(display);
            (core.complete_stretch_shown(display, glass, self.clock.now()), was_open)
        };
        answered.logs.iter().for_each(|entry| self.log(entry));
        Ok((answered.mascot, was_open))
    }

    /// A guided eye break shown with reminder `display` ran to its end: answers only the eyes part
    /// of that reminder. `None` when that reminder is no longer the open one.
    pub fn complete_eye_break(&self, display: u64, settings: &Settings) -> Result<Option<&'static str>, String> {
        let live = self.live()?;
        let glass = live.guidelines.rules.hydration.glass_ml.effective(settings.glass_ml);
        let answered = live.core.lock().unwrap().complete_eye_break_shown(display, glass, self.clock.now());
        Ok(answered.map(|a| {
            a.logs.iter().for_each(|entry| self.log(entry));
            a.mascot
        }))
    }

    fn live(&self) -> Result<&Live, String> {
        self.live.as_ref().ok_or_else(|| "reminders are unavailable: guidelines.toml could not be loaded".to_string())
    }

    fn log(&self, entry: &LogEntry) {
        self.storage.log_event(chrono::Local::now().timestamp(), entry.kind, entry.rule_id, entry.value, Some(entry.label));
    }

    /// Applies the user's answer to the open reminder. `display` is the token of the reminder the
    /// user saw: an answer for another one is ignored. Returns the sprite state to play next,
    /// or `None` when that reminder is not the open one.
    pub fn respond(&self, display: u64, response: &str, settings: &Settings) -> Result<Option<&'static str>, String> {
        let response = parse_response(response)?;
        let live = self.live()?;
        let glass = live.guidelines.rules.hydration.glass_ml.effective(settings.glass_ml);
        // The lock is held only while the core decides; logging to SQLite happens after it is released.
        let answered = live.core.lock().unwrap().respond_shown(display, response, glass, self.clock.now());
        Ok(answered.map(|a| {
            a.logs.iter().for_each(|entry| self.log(entry));
            a.mascot
        }))
    }

    /// "Ho bevuto": logs one glass and returns the updated progress.
    pub fn drink(&self, settings: &Settings) -> Result<Progress, String> {
        let live = self.live()?;
        let glass = live.guidelines.rules.hydration.glass_ml.effective(settings.glass_ml);
        let entry = live.core.lock().unwrap().drink(glass, self.clock.now());
        self.log(&entry);
        self.progress(settings)
    }

    /// The camera saw the user drink: logged like "Ho bevuto". Returns the updated progress and
    /// whether the open reminder was answered by it (the caller then hides the bubble); `None` when
    /// it was one more sip of a drink already counted.
    pub fn drink_seen(&self, settings: &Settings) -> Result<Option<(Progress, bool)>, String> {
        let live = self.live()?;
        // A seen drink is a few sips, not the user's glass (see guidelines.toml).
        let sips = live.guidelines.rules.hydration.seen_drink_ml.effective(None);
        // `let ... else`: take the counted drink apart, or leave early when it did not count.
        let Some((entry, answered)) = live.core.lock().unwrap().drink_seen(sips, self.clock.now()) else { return Ok(None) };
        self.log(&entry);
        Ok(Some((self.progress(settings)?, answered)))
    }

    /// What a freshly loaded page needs: whether the user is away and any reminder already open.
    pub fn ui_state(&self) -> Result<UiState, String> {
        let mut state = self.live()?.core.lock().unwrap().ui_state();
        // While the overlays cover the screen the reminder belongs to them, not to the mascot's bubble.
        if self.breaks.is_active() {
            state.reminder = None;
        }
        Ok(state)
    }

    /// The thresholds the page needs to decide posture, distance and presence, and the saved baseline.
    pub fn vision_config(&self, settings: &Settings) -> Result<VisionConfig, String> {
        let guidelines = &self.live()?.guidelines;
        Ok(VisionConfig::new(&guidelines.camera, &guidelines.rules.distance.cm, settings.posture_baseline))
    }

    /// A decision from the camera: feeds the rules engine and logs the numbers. `continuous` is
    /// true in "Sempre attiva", where a bad posture must last before it counts.
    pub fn camera_report(&self, report: CameraReport, continuous: bool) -> Result<(), String> {
        let logs = self.live()?.core.lock().unwrap().camera_report(report, continuous, self.clock.now());
        logs.iter().for_each(|entry| self.log(entry));
        Ok(())
    }

    /// The first-use measurement: milliseconds to analyse one frame. Stored as that number only.
    pub fn log_camera_cost(&self, millis: f64) {
        self.log(&LogEntry { kind: EventKind::CameraCost, rule_id: None, value: Some(millis), label: "calibration" });
    }

    /// Forgets every event of the days before today. Buddy only reminds: yesterday's numbers are of
    /// no use to it (the author, 2026-11-10), so the database never holds more than one day.
    pub fn forget_past_days(&self) {
        self.storage.keep_only_today(chrono::Local::now());
    }

    /// Everything the settings window shows (the ranges come from `guidelines.toml`).
    pub fn panel(&self, settings: &Settings) -> Result<PanelView, String> {
        let live = self.live()?;
        Ok(panel::panel_view(settings, &live.guidelines.rules, self.storage.today_stats(chrono::Local::now())))
    }

    /// Checks a change from the settings window against the ranges of `guidelines.toml`.
    pub fn check_change(&self, change: &Change) -> Result<Change, String> {
        change.check(&self.live()?.guidelines.rules)
    }

    /// The reminder intervals changed in the settings window: the running engine uses them from now on.
    pub fn apply_intervals(&self, settings: &Settings) {
        if let Some(live) = &self.live {
            live.core.lock().unwrap().set_overrides(&live.guidelines, settings.interval_overrides());
        }
    }

    /// True when `url` is one of the guidelines' source links (the only addresses the app opens).
    pub fn is_source_url(&self, url: &str) -> bool {
        self.live.as_ref().is_some_and(|live| panel::is_known_source_url(&live.guidelines.rules, url))
    }

    /// Today's water against the daily goal.
    pub fn progress(&self, settings: &Settings) -> Result<Progress, String> {
        let hydration = &self.live()?.guidelines.rules.hydration;
        let stats = self.storage.today_stats(chrono::Local::now());
        let goal = hydration.daily_goal_ml.effective(settings.daily_water_goal_ml);
        Ok(progress::progress(stats.ml, goal, hydration.glass_ml.effective(settings.glass_ml)))
    }
}

/// Ends the running strict break (`id`, or whichever is running for `None`): closes the overlay
/// windows and does what `outcome` calls for. Safe to call from several places (the page, the
/// watcher's exits and failsafe, the pause toggle): only the first caller finds a break to end.
pub fn end_break(app: &AppHandle, id: Option<u64>, outcome: Outcome) {
    let runtime = app.state::<Runtime>();
    if !overlay::end(app, &runtime.breaks, id) {
        return;
    }
    // Whatever the outcome (completed, emergency exit, withdrawn), the break no longer holds the user present.
    runtime.guided_session_ended();
    match outcome {
        Outcome::Completed => {
            let settings = app.state::<SettingsStore>().get();
            match runtime.complete_stretch(&settings) {
                Ok(mascot) => {
                    let _ = app.emit("mascot-play", mascot);
                }
                Err(e) => eprintln!("runtime: could not log the stretch session: {e}"),
            }
        }
        Outcome::EmergencyExit => {
            // The reminder is still open in the core but nothing shows it: offer it again as the
            // normal bubble, so the user answers it (or not) there.
            // `reshow` carries the core's wish for a drink watch again; `show_bubble` asks the camera.
            let view = runtime.live().ok().and_then(|live| live.core.lock().unwrap().reshow());
            if let Some(view) = view {
                // The camera learns that the break ended only at its next tick (once a second): sync it now,
                // or the drink watch asked for below is refused as "a break is active". No lock is held here.
                crate::camera::tick(app);
                show_bubble(app, view);
            }
        }
        Outcome::Withdrawn => {}
    }
}

/// The one place that shows a reminder in the bubble. A water reminder asks for the drink watch
/// ("ti guardo"): the camera answers whether it can look, the core is told, and the page only
/// says "watching" when that is true.
fn show_bubble(app: &AppHandle, mut view: ReminderView) {
    let display = view.id;
    // The camera watches for the drink only if the user's camera choice allows it.
    view.watch_drink = view.watch_drink && crate::camera::watch_drink(app);
    let watching = view.watch_drink;
    // `if let Ok(..)`: with no live runtime there is no core to tell, and nothing to show either.
    if let Ok(live) = app.state::<Runtime>().live() {
        live.core.lock().unwrap().confirm_drink_watch(display, watching);
    }
    let _ = app.emit("reminder-show", view);
}

/// The pause toggle changed. Pausing withdraws the open reminder at once, here in the backend, and
/// the page only reacts to the `reminder-hide` event: a pause and resume inside one loop tick can
/// then never leave the scheduler open with nothing on screen.
pub fn pause_changed(app: &AppHandle, paused: bool) {
    // A pause also closes any open camera window right now.
    crate::camera::tick(app);
    if !paused {
        return;
    }
    let runtime = app.state::<Runtime>();
    let Some(live) = &runtime.live else { return };
    if live.core.lock().unwrap().withdraw() {
        let _ = app.emit("reminder-hide", ());
    }
    end_break(app, None, Outcome::Withdrawn);
}

/// Debug builds only: `BUDDY_DEV_BREAK_SECS=N` opens a strict break N seconds after start, through
/// the real overlay path, so it can be checked without waiting for a movement reminder.
#[cfg(debug_assertions)]
fn dev_trigger(app: &AppHandle) {
    let Some(secs) = std::env::var("BUDDY_DEV_BREAK_SECS").ok().and_then(|v| v.trim().parse::<u64>().ok()) else { return };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs));
        eprintln!("[runtime] dev trigger: opening a strict break");
        let runtime = app.state::<Runtime>();
        if !runtime.start_break(&app) {
            eprintln!("[runtime] dev trigger: the break could not open");
        }
    });
}

/// Starts the background loop.
pub fn start(app: &AppHandle) {
    #[cfg(debug_assertions)]
    dev_trigger(app);
    // The thread outlives this function, so it gets its own clonable handle (`move` below).
    let app = app.clone();
    std::thread::spawn(move || {
        let source = activity::system_source();
        // Only changes are sent to the UI; `None` forces the first value out.
        let mut last_idle: Option<bool> = None;
        // The day the old events were last cleared on; `None` clears at the first tick after start.
        let mut cleared_on: Option<chrono::NaiveDate> = None;
        loop {
            std::thread::sleep(TICK);
            let runtime = app.state::<Runtime>();
            let today = chrono::Local::now().date_naive();
            if cleared_on != Some(today) {
                runtime.forget_past_days();
                cleared_on = Some(today);
            }
            let Some(live) = &runtime.live else { return };
            let settings = app.state::<SettingsStore>().get();
            let snapshot = source.sample(&settings.call_apps);
            let out = live.core.lock().unwrap().tick(runtime.clock.now(), &snapshot, settings.paused);
            // Whatever happens next, a drink watch belongs to the reminder that asked for it.
            if out.show.is_some() || out.hide {
                crate::camera::end_drink_watch(&app);
            }
            if let Some(view) = out.show {
                // Strict mode covers the screen only for a stretch break with nothing big in front;
                // otherwise (or if the overlays cannot open) it is the normal bubble.
                // `paused` is read again here: the user may have paused since the tick began, and a paused app opens no overlay.
                let paused_now = app.state::<SettingsStore>().get().paused;
                let strict = policy::presentation(settings.strict_mode, paused_now, view.bubble_only, view.offers_stretch, overlay::monitor_count(&app))
                    == Presentation::Overlay;
                if !(strict && runtime.start_break(&app)) {
                    show_bubble(&app, view);
                }
            } else if out.hide {
                let _ = app.emit("reminder-hide", ());
                // A reminder withdrawn while the overlays are up (the engine reset): close them too.
                end_break(&app, None, Outcome::Withdrawn);
            }
            if last_idle != Some(out.user_idle) {
                last_idle = Some(out.user_idle);
                let _ = app.emit("user-idle", out.user_idle);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speed_up_is_off_unless_the_value_is_a_number_above_one() {
        assert_eq!(parse_scale(None), 1.0);
        assert_eq!(parse_scale(Some("")), 1.0);
        assert_eq!(parse_scale(Some("fast")), 1.0);
        assert_eq!(parse_scale(Some("1")), 1.0);
        assert_eq!(parse_scale(Some("0.5")), 1.0);
        assert_eq!(parse_scale(Some("NaN")), 1.0);
        assert_eq!(parse_scale(Some("inf")), 1.0);
        assert_eq!(parse_scale(Some(" 60 ")), 60.0);
    }

    #[test]
    fn scaled_time_counts_faster_and_rounds_down() {
        assert_eq!(scaled_seconds(Duration::from_secs(10), 1.0), 10);
        assert_eq!(scaled_seconds(Duration::from_secs(10), 60.0), 600);
        assert_eq!(scaled_seconds(Duration::from_millis(1900), 1.0), 1);
    }

    #[test]
    fn answers_from_the_ui_map_to_engine_responses() {
        assert_eq!(parse_response("done"), Ok(Response::Done));
        assert_eq!(parse_response("postpone"), Ok(Response::Postpone));
        assert_eq!(parse_response("ignore"), Ok(Response::Ignore));
        assert!(parse_response("later").is_err());
    }
}
