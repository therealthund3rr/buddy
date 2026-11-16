// Commands the UI can call with `invoke(...)`. Keep them thin: real logic lives elsewhere.

use crate::camera::metrics::{CameraReport, PostureBaseline, VisionConfig};
use crate::camera::state::{CalibrationRefusal, Mode as CameraMode, Outcome as CameraOutcome, Status as CameraStatus};
use crate::camera::{self, Camera};
use crate::exercises::Exercise;
use crate::overlay::policy::Outcome;
use crate::overlay::BreakInfo;
use crate::runtime::{self, Progress, Runtime, UiState};
use crate::settings::panel::{Change, PanelView};
use crate::settings::SettingsStore;
// `Emitter` is a trait: importing it makes `emit` callable on the app handle.
use tauri::{AppHandle, Emitter, State};

// `#[tauri::command]` generates the glue that lets JavaScript call this function.
// `State<SettingsStore>` is injected by Tauri: it hands us the value registered with `app.manage(...)`.
#[tauri::command]
pub fn get_paused(store: State<SettingsStore>) -> bool {
    store.get().paused
}

/// The user answered a reminder: `"done"`, `"postpone"` or `"ignore"`. `id` is the token of the
/// reminder the page showed. Returns the sprite state to play next (`None` if that reminder is no
/// longer the open one, e.g. a late click).
#[tauri::command]
pub fn respond_reminder(id: u64, response: String, app: AppHandle, runtime: State<Runtime>, store: State<SettingsStore>) -> Result<Option<&'static str>, String> {
    let answered = runtime.respond(id, &response, &store.get())?;
    if answered.is_some() {
        // The reminder is answered: nothing left to watch for.
        camera::end_drink_watch(&app);
    }
    Ok(answered)
}

/// The camera saw the user drink, in a window that looks for drinks (a drink watch, or any window of
/// "Sempre attiva"). Refused outside such a window: the page cannot log drinks on its own. Logs it
/// like "Ho bevuto", stops a drink watch, and closes the reminder if it asked only for water. Returns
/// today's progress for the "bravo" bubble, or `None` for one more sip of a drink already counted.
#[tauri::command]
pub fn camera_report_drink(app: AppHandle, camera: State<Camera>, runtime: State<Runtime>, store: State<SettingsStore>) -> Result<Option<Progress>, String> {
    if !camera.accepts_drink() {
        return Err("no approved window that looks for drinks is open".to_string());
    }
    let Some((progress, answered)) = runtime.drink_seen(&store.get())? else {
        camera.note("drink seen again: same drink, not counted twice");
        return Ok(None);
    };
    camera.note("drink seen: counted");
    // The mascot says "bravo" whichever page saw the drink (the debug view too).
    let _ = app.emit_to("main", "drink-seen", &progress);
    camera::end_drink_watch(&app);
    if answered {
        let _ = app.emit("reminder-hide", ());
    }
    Ok(Some(progress))
}

/// "Ho bevuto": logs one glass and returns today's updated progress. Stops a drink watch too: with
/// the water counted there is nothing left to look for, and the camera must not stay on without a reason.
#[tauri::command]
pub fn drink_now(app: AppHandle, runtime: State<Runtime>, store: State<SettingsStore>) -> Result<Progress, String> {
    let progress = runtime.drink(&store.get())?;
    camera::end_drink_watch(&app);
    Ok(progress)
}

/// Today's water against the daily goal (shown when the mascot is clicked).
#[tauri::command]
pub fn get_progress(runtime: State<Runtime>, store: State<SettingsStore>) -> Result<Progress, String> {
    runtime.progress(&store.get())
}

/// The state a freshly loaded page needs; the page may have missed the events emitted while it loaded.
#[tauri::command]
pub fn get_ui_state(runtime: State<Runtime>) -> Result<UiState, String> {
    runtime.ui_state()
}

/// The guided-stretching sequence (empty if `exercises.toml` could not be used).
#[tauri::command]
pub fn get_exercises(runtime: State<Runtime>) -> Vec<Exercise> {
    runtime.exercises().to_vec()
}

/// A guided session in the bubble ran to its end: logs the session and answers the reminder `id`
/// "Fatto" if it is still the open one. Returns the sprite state to play next.
#[tauri::command]
pub fn complete_stretch(id: u64, app: AppHandle, runtime: State<Runtime>, store: State<SettingsStore>) -> Result<&'static str, String> {
    let (mascot, was_open) = runtime.complete_stretch_shown(id, &store.get())?;
    if was_open {
        // The display is closed: nothing left to watch for. A water part that comes back is a new display with its own watch.
        camera::end_drink_watch(&app);
    }
    Ok(mascot)
}

/// A guided eye break in the bubble ran to its end: answers only the eyes part of reminder `id`
/// "Fatto" if it is still the open one. Returns the sprite state to play next (`None` for a stale `id`).
#[tauri::command]
pub fn complete_eye_break(id: u64, app: AppHandle, runtime: State<Runtime>, store: State<SettingsStore>) -> Result<Option<&'static str>, String> {
    let answered = runtime.complete_eye_break(id, &store.get())?;
    if answered.is_some() {
        // The display is closed: nothing left to watch for. A water part that comes back is a new display with its own watch.
        camera::end_drink_watch(&app);
    }
    Ok(answered)
}

/// A guided session in the bubble starts and lasts about `seconds`: the user counts as present for
/// that long. The hold runs out by itself, so a page that reloads mid-session cannot leave it on.
#[tauri::command]
pub fn guided_session_started(seconds: u32, runtime: State<Runtime>) {
    runtime.guided_session_started(u64::from(seconds));
}

/// The guided session in the bubble is over, however it ended (finished, stopped, replaced, withdrawn).
#[tauri::command]
pub fn guided_session_ended(runtime: State<Runtime>) {
    runtime.guided_session_ended();
}

/// What an overlay page draws; `None` once the break is over (the page is about to be closed).
#[tauri::command]
pub fn get_break(runtime: State<Runtime>) -> Option<BreakInfo> {
    runtime.break_info()
}

/// The overlay page reports whether the emergency button is held down right now.
#[tauri::command]
pub fn break_exit_hold(down: bool, runtime: State<Runtime>) {
    runtime.breaks().set_button_down(down);
}

/// The overlay page reached the end of the sequence.
#[tauri::command]
pub fn break_finished(app: AppHandle) {
    runtime::end_break(&app, None, Outcome::Completed);
}

/// The camera state the UI draws from: effective mode, consent, whether a camera exists, whether a window is open.
#[tauri::command]
pub fn camera_status(camera: State<Camera>) -> CameraStatus {
    camera.status()
}

/// The user picked a camera mode. Choosing `Off` takes effect before it is saved (see `camera::change_setting`).
#[tauri::command]
pub fn camera_set_mode(mode: CameraMode, app: AppHandle, camera: State<Camera>, store: State<SettingsStore>) -> Result<CameraStatus, String> {
    camera::change_setting(
        mode == CameraMode::Off,
        || store.update(|s| s.camera_mode = mode).map(|_| ()),
        || {
            camera.set_mode(mode);
            camera::tick(&app);
        },
    )?;
    Ok(camera.status())
}

/// The user gave or withdrew consent. Withdrawing closes any open window at once, even if saving fails.
#[tauri::command]
pub fn camera_set_consent(consent: bool, app: AppHandle, camera: State<Camera>, store: State<SettingsStore>) -> Result<CameraStatus, String> {
    camera::change_setting(
        !consent,
        || store.update(|s| s.camera_consent = consent).map(|_| ()),
        || {
            camera.set_consent(consent);
            camera::tick(&app);
        },
    )?;
    Ok(camera.status())
}

/// The page reports whether a camera device exists (found without opening it).
#[tauri::command]
pub fn camera_report_available(available: bool, app: AppHandle, camera: State<Camera>) -> CameraStatus {
    camera.set_available(available);
    camera::tick(&app);
    camera.status()
}

/// The page is about to ask for the stream of window `id`. False means: do not ask.
#[tauri::command]
pub fn camera_confirm_open(id: u64, camera: State<Camera>) -> bool {
    camera.confirm_open(id)
}

/// The stream of window `id` is open: the window's own time starts now. False means: stop every track at once.
#[tauri::command]
pub fn camera_stream_started(id: u64, camera: State<Camera>) -> bool {
    camera.stream_started(id)
}

/// The thresholds and the saved baseline the page needs to turn camera numbers into decisions.
#[tauri::command]
pub fn get_vision_config(runtime: State<Runtime>, store: State<SettingsStore>) -> Result<VisionConfig, String> {
    runtime.vision_config(&store.get())
}

/// A decision from the camera (taken by majority over a group of samples): numbers only. Refused
/// unless the backend itself has a camera window open (which also needs consent): a page cannot
/// feed the rules engine with numbers while the camera is supposed to be off.
#[tauri::command]
pub fn camera_report_metrics(report: CameraReport, camera: State<Camera>, runtime: State<Runtime>) -> Result<(), String> {
    if !camera.accepts_reports() {
        return Err("no approved camera window is open".to_string());
    }
    runtime.camera_report(report, camera.reports_continuously())
}

/// Italian text for the user when a calibration cannot start.
fn refusal_text(why: CalibrationRefusal) -> &'static str {
    match why {
        CalibrationRefusal::NoConsent => "Per calibrare serve il tuo consenso all'uso della camera.",
        CalibrationRefusal::NoCamera => "Non trovo nessuna camera su questo PC.",
        CalibrationRefusal::Paused => "Buddy è in pausa: riprendi e riprova.",
        CalibrationRefusal::BreakActive => "C'è una pausa a schermo intero in corso: riprova dopo.",
    }
}

/// The user pressed OK on "siediti bene": the next camera window will be a calibration one. This
/// does not open the camera; the backend does, through its normal gate, and the page follows.
#[tauri::command]
pub fn camera_request_calibration(app: AppHandle, camera: State<Camera>, runtime: State<Runtime>, store: State<SettingsStore>) -> Result<(), String> {
    let samples = runtime.vision_config(&store.get())?.calibration_samples;
    camera.request_calibration(samples).map_err(|why| refusal_text(why).to_string())?;
    // Start the window now instead of waiting for the next second.
    camera::tick(&app);
    Ok(())
}

/// Saves the result of a calibration: the baseline (three numbers) and the mode suggested by the
/// measured analysis cost in the settings, and the cost (one number) in the event log. Returns the
/// suggested mode; it is only shown, never applied.
#[tauri::command]
pub fn camera_save_calibration(baseline: PostureBaseline, cost_ms: f64, camera: State<Camera>, runtime: State<Runtime>, store: State<SettingsStore>) -> Result<CameraMode, String> {
    // Only the calibration window the backend granted may deliver a baseline.
    if !camera.accepts_calibration() {
        return Err("no approved calibration window is open".to_string());
    }
    if !baseline.is_usable() || !cost_ms.is_finite() || cost_ms < 0.0 {
        return Err("the calibration numbers are not usable".to_string());
    }
    let max_ms = runtime.vision_config(&store.get())?.always_max_ms_per_frame;
    let suggested = suggest_mode(cost_ms, max_ms);
    store
        .update(|s| {
            s.posture_baseline = Some(baseline);
            s.camera_suggestion = Some(suggested);
        })
        .map_err(|e| e.to_string())?;
    camera.test_succeeded(suggested);
    runtime.log_camera_cost(cost_ms);
    Ok(suggested)
}

/// "Sempre attiva" only when one frame is analysed fast enough (limit in guidelines.toml), else "Ogni tanto".
fn suggest_mode(cost_ms: f64, always_max_ms: u32) -> CameraMode {
    if cost_ms <= f64::from(always_max_ms) { CameraMode::Always } else { CameraMode::Sometimes }
}

/// Everything the settings window shows. Fails (with a sentence for the user) when `guidelines.toml`
/// could not be loaded, because the ranges come from it.
#[tauri::command]
pub fn get_panel(runtime: State<Runtime>, store: State<SettingsStore>) -> Result<PanelView, String> {
    runtime.panel(&store.get())
}

/// One change from the settings window. It is checked against the ranges of `guidelines.toml`
/// here, not only in the page; a refused or unsaved change leaves everything as it was.
#[tauri::command]
pub fn change_setting(change: Change, runtime: State<Runtime>, store: State<SettingsStore>) -> Result<PanelView, String> {
    let checked = runtime.check_change(&change)?;
    let updated = store.update(|s| checked.apply(s)).map_err(|e| format!("Non sono riuscito a salvare l'impostazione: {e}"))?;
    // The running engine takes the new intervals now (the other settings are read on every tick).
    runtime.apply_intervals(&updated);
    runtime.panel(&updated)
}

/// The first-run guide was finished or skipped: remember it and close the window.
#[tauri::command]
pub fn finish_onboarding(app: AppHandle, store: State<SettingsStore>) -> Result<(), String> {
    store.update(|s| s.onboarding_done = true).map_err(|e| format!("Non sono riuscito a salvare la scelta: {e}"))?;
    crate::settings_window::close(&app);
    Ok(())
}

/// "Ricalibra" in the settings: asks the mascot window to show "siediti bene e premi OK". Nothing
/// opens the camera here; the mascot window and the backend's normal gate decide, after the OK.
#[tauri::command]
pub fn start_calibration_prompt(app: AppHandle) {
    let _ = app.emit("calibration-prompt", ());
}

/// The user just gave consent in the settings: the mascot window runs the calibration at once (it is
/// also the speed test that suggests a mode). Nothing opens the camera here; the backend's gate decides.
#[tauri::command]
pub fn start_camera_test(app: AppHandle) {
    let _ = app.emit_to("main", "calibration-run", ());
}

/// Opens one of the guidelines' source links in the user's browser. Called only from a click on
/// that link; any other address is refused.
#[tauri::command]
pub fn open_rule_source(url: String, runtime: State<Runtime>) -> Result<(), String> {
    if !runtime.is_source_url(&url) {
        return Err("indirizzo non riconosciuto".to_string());
    }
    crate::settings_window::open_in_browser(&url)
}

/// The page stopped every track of window `id`, after analysing `samples` frames; `failed` if it hit an error.
#[tauri::command]
pub fn camera_window_ended(id: u64, samples: u32, failed: bool, app: AppHandle, camera: State<Camera>) {
    if camera.window_ended(id, CameraOutcome { samples, failed }) {
        // The webcam keeps failing: the mascot says so, instead of going on without it in silence.
        let _ = app.emit_to("main", "camera-trouble", ());
    }
}

/// A line from the page for the camera diary (`camera.log`): why a window failed, what the page
/// found when it looked for a camera. Text about the camera's working, never what it saw.
#[tauri::command]
pub fn camera_note(text: String, camera: State<Camera>) {
    camera.note(&format!("page: {text}"));
}

/// Right-click on the mascot: shows Buddy's menu instead of the browser's.
// `async` so Tauri runs it off the main thread; the menu itself is shown on the main thread by Tauri.
#[tauri::command]
pub async fn show_mascot_menu(app: AppHandle, window: tauri::Window) -> Result<(), String> {
    crate::mascot_menu::show(&app, &window).map_err(|e| e.to_string())
}

/// Debug builds only (the camera debug window): starts a drink watch as if a water reminder were
/// on screen, to try the drink detection without waiting for the reminder.
#[tauri::command]
pub fn vision_debug_watch_drink(app: AppHandle) -> Result<bool, String> {
    if !cfg!(debug_assertions) {
        return Err("only in a debug build".to_string());
    }
    Ok(camera::watch_drink(&app))
}

/// Dev-only: one line of the debug page's log (numbers only, never pixels), printed to the dev terminal.
#[tauri::command]
pub fn vision_debug_log(text: String) {
    if cfg!(debug_assertions) {
        eprintln!("[vision-debug] {text}");
    }
}

/// Dev-only: the camera debug page is loaded and listening, so the camera can be handed to it.
#[tauri::command]
pub fn vision_debug_ready(app: AppHandle) {
    crate::vision_debug::page_ready(&app);
}
