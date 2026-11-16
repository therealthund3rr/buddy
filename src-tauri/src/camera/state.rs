// The camera state machine, pure: which windows of camera time may open and when. It never reads
// the clock or a random source (both are parameters) and never touches the OS, so every rule
// below is covered by unit tests. The one promise it keeps: no consent, no camera.

use serde::{Deserialize, Serialize};

// `#[derive(Default)]` plus `#[default]` on a variant: `Mode::default()` is `Off`, the safe choice.
// `rename_all` makes the JSON/settings text "off" / "sometimes" / "always".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// "Spenta": no camera at all.
    #[default]
    Off,
    /// "Ogni tanto": at random intervals, three samples in about ten seconds, then off.
    Sometimes,
    /// "Sempre attiva": a continuous low-rate stream (1-2 fps), in windows renewed by the backend.
    Always,
}

/// Longest a "Ogni tanto" window may keep the camera on: 3 samples fit in ~10 s plus warm-up.
const SOMETIMES_MAX_SECS: u64 = 12;
/// Longest a "Sempre attiva" window may last; the backend then closes it and opens the next.
/// Long on purpose: every new window closes and reopens the webcam, and reopening it every two
/// minutes left the test webcam stuck after two hours (2026-11-10: no program could open it any more).
/// A pause, a revoked consent or a change of mode still stop the window at once.
const ALWAYS_MAX_SECS: u64 = 30 * 60;
/// A granted window stays open this long while the page loads the models, opens the webcam and the
/// user answers the permission prompt. Its own limit (`max_ms`) only starts once the stream is open.
const STARTUP_MAX_SECS: u64 = 60;
/// "Ogni tanto": 3 samples, 3.5 s apart, after a 1 s warm-up in the page: about 8 s of camera.
// `pub(crate)`: visible inside this program but not to other crates; the guidelines test needs to read it.
pub(crate) const SOMETIMES_SAMPLES: u32 = 3;
const SOMETIMES_SAMPLE_GAP_MS: u64 = 3500;
/// "Sempre attiva": a sample every 700 ms is about 1.4 fps (the spec asks for 1-2).
const ALWAYS_SAMPLE_GAP_MS: u64 = 700;
/// After a failed or empty window the next one waits at least this long, doubling each time up to the cap.
const BACKOFF_START_SECS: u64 = 30;
const BACKOFF_MAX_SECS: u64 = 600;
/// "Ogni tanto" waits this long before the first window after being switched on.
const FIRST_DELAY_SECS: u64 = 30;
/// Random gap between two "Ogni tanto" windows.
const GAP_MIN_SECS: u64 = 10 * 60;
const GAP_MAX_SECS: u64 = 30 * 60;

/// A calibration window is short: a second of warm-up and a sample a second.
const CALIBRATION_MAX_SECS: u64 = 15;
const CALIBRATION_SAMPLE_GAP_MS: u64 = 1000;
/// A calibration request that no window serves within this time is dropped.
const CALIBRATION_REQUEST_SECS: u64 = 30;

/// "Guardo se bevi": after a water reminder the camera watches for a drink for this long, a frame
/// every 400 ms (a sip lasts a couple of seconds, so a few frames land on it).
const DRINK_MAX_SECS: u64 = 90;
const DRINK_SAMPLE_GAP_MS: u64 = 400;
/// A drink watch that no window serves within this time is dropped.
const DRINK_REQUEST_SECS: u64 = 30;

/// What a window is for: the regular posture, distance and presence checks, or the user's calibration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Monitoring,
    Calibration,
    /// After a water reminder: watch for the user drinking (and keep the regular checks going).
    Drink,
}

/// Why a calibration cannot start now (the commands turn these into Italian messages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalibrationRefusal {
    NoConsent,
    NoCamera,
    Paused,
    BreakActive,
}

/// What the page is allowed to do for one window of camera time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Grant {
    pub id: u64,
    /// The hard limit: the backend tells the page to stop when it passes, whatever the page does.
    pub max_ms: u64,
    /// Time between two samples (analysed frames).
    pub sample_interval_ms: u64,
    /// How many samples to take before ending the window; `None` for a continuous stream.
    pub sample_count: Option<u32>,
    pub purpose: Purpose,
    /// The page also looks for a drink in this window: always in a drink watch, and in the regular
    /// windows of "Sempre attiva" (the camera is on anyway, so a sip is noticed without a reminder).
    pub watch_drink: bool,
}

/// How a window ended, as reported by the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// Samples analysed before the window ended.
    pub samples: u32,
    /// The page hit an error (permission refused, device busy, model failed to load, ...).
    pub failed: bool,
}

/// What the caller must do after a tick.
// An enum whose variants carry data: `Start` holds the grant, `Stop` holds the window id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Nothing,
    Start(Grant),
    Stop(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    /// No window open. `next_at` is when the next one opens (`None` = not scheduled yet).
    Idle { next_at: Option<u64> },
    /// A window was granted. `opened` is set once the page has been allowed to ask for the stream;
    /// `started` once the stream is really open, and only then does the window's own time run.
    Active { grant: Grant, mode: Mode, deadline: u64, opened: bool, started: bool },
}

/// The state shown to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    /// The mode in force: `Off` whenever there is no camera, whatever the user chose.
    pub mode: Mode,
    pub consent: bool,
    /// False until the page has reported a camera; the camera UI is hidden while false.
    pub available: bool,
    /// A window is open right now (the page may be streaming).
    pub active: bool,
    /// A calibration (which is also the speed test) was asked for or is running.
    pub testing: bool,
    /// The mode the last speed test suggested; `None` until one has succeeded.
    pub suggested: Option<Mode>,
    /// How many tests succeeded since start: the page sees its own test end by this number changing.
    pub tests_done: u64,
}

#[derive(Debug)]
pub struct CameraState {
    mode: Mode,
    consent: bool,
    available: bool,
    paused: bool,
    /// A strict-break overlay covers the screen: no camera during a break.
    break_active: bool,
    /// `guidelines.toml` loaded. Without it the app has no rules and the settings window cannot
    /// explain the camera, so the camera stays off (false until the runtime says otherwise).
    guidelines_loaded: bool,
    /// Minimum wait after a failed or empty window; 0 after a good one.
    backoff_secs: u64,
    phase: Phase,
    last_id: u64,
    /// A calibration was asked for: how many samples it takes, and the time after which the request is dropped.
    calibration: Option<(u32, u64)>,
    /// A drink watch was asked for: the time after which the request is dropped.
    drink: Option<u64>,
    suggested: Option<Mode>,
    tests_done: u64,
}

impl CameraState {
    /// Starts with the user's saved choices. `available` starts false: a camera exists only once
    /// the page has reported one.
    pub fn new(mode: Mode, consent: bool, suggested: Option<Mode>) -> CameraState {
        CameraState { mode, consent, available: false, paused: false, break_active: false, guidelines_loaded: false, backoff_secs: 0, phase: Phase::Idle { next_at: None }, last_id: 0, calibration: None, drink: None, suggested, tests_done: 0 }
    }

    /// The single gate: every path to a camera window goes through this. With the mode "Spenta"
    /// only a calibration the user asked for (it is also the speed test after giving consent) may run.
    fn allowed(&self) -> bool {
        self.consent && self.available && self.guidelines_loaded && !self.paused && !self.break_active && (self.mode != Mode::Off || self.calibrating())
    }

    /// Everything `allowed` looks at, as one line for the camera diary.
    pub fn gate(&self) -> String {
        format!(
            "camera {}: mode={:?} consent={} available={} paused={} break={} guidelines={}",
            if self.allowed() { "allowed" } else { "NOT allowed" },
            self.mode,
            self.consent,
            self.available,
            self.paused,
            self.break_active,
            self.guidelines_loaded
        )
    }

    /// A calibration is waiting for its window, or its window is open.
    fn calibrating(&self) -> bool {
        self.calibration.is_some() || matches!(&self.phase, Phase::Active { grant, .. } if grant.purpose == Purpose::Calibration)
    }

    /// A calibration was saved: remember the mode its measured cost suggests.
    pub fn test_succeeded(&mut self, suggested: Mode) {
        self.suggested = Some(suggested);
        self.tests_done += 1;
    }

    pub fn status(&self) -> Status {
        Status {
            mode: if self.available { self.mode } else { Mode::Off },
            consent: self.consent,
            available: self.available,
            // `matches!` is a one-line `match` that answers true/false: is the phase `Active` (whatever its fields)?
            active: matches!(self.phase, Phase::Active { .. }),
            testing: self.calibrating(),
            suggested: self.suggested,
            tests_done: self.tests_done,
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    pub fn set_consent(&mut self, consent: bool) {
        self.consent = consent;
    }

    pub fn set_available(&mut self, available: bool) {
        self.available = available;
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn set_break_active(&mut self, active: bool) {
        self.break_active = active;
    }

    pub fn set_guidelines_loaded(&mut self, loaded: bool) {
        self.guidelines_loaded = loaded;
    }

    /// The user asked to calibrate. Needs everything a window needs except a mode other than "Spenta":
    /// with consent, an explicit request is enough (the test right after consent runs with the camera
    /// still "Spenta"). It only asks for the next window to be a calibration one. Returns why not, when it cannot.
    pub fn request_calibration(&mut self, now: u64, samples: u32) -> Result<(), CalibrationRefusal> {
        if !self.consent {
            return Err(CalibrationRefusal::NoConsent);
        }
        if !self.available {
            return Err(CalibrationRefusal::NoCamera);
        }
        if self.paused {
            return Err(CalibrationRefusal::Paused);
        }
        if self.break_active {
            return Err(CalibrationRefusal::BreakActive);
        }
        // A calibration window already running is the answer to this request: queue nothing more.
        if !matches!(&self.phase, Phase::Active { grant, .. } if grant.purpose == Purpose::Calibration) {
            self.calibration = Some((samples, now + CALIBRATION_REQUEST_SECS));
        }
        Ok(())
    }

    /// A water reminder is on screen: the next window watches for a drink. Only where a regular
    /// window could open anyway (consent, a mode other than "Spenta", not paused, no break): this
    /// never turns the camera on for someone who chose "Spenta". Returns whether the camera will look.
    pub fn request_drink_watch(&mut self, now: u64) -> bool {
        if !self.allowed() || self.mode == Mode::Off {
            return false;
        }
        if !matches!(&self.phase, Phase::Active { grant, .. } if grant.purpose == Purpose::Drink) {
            self.drink = Some(now + DRINK_REQUEST_SECS);
        }
        true
    }

    /// The drink was seen, or the reminder was answered or withdrawn: stop watching. The regular
    /// schedule resumes; returns the id of the drink window to stop, if one is open.
    pub fn end_drink_watch(&mut self, now: u64, jitter: f64) -> Option<u64> {
        self.drink = None;
        match &self.phase {
            Phase::Active { grant, mode, .. } if grant.purpose == Purpose::Drink => {
                let id = grant.id;
                self.phase = Phase::Idle { next_at: after_window(*mode, now, jitter) };
                Some(id)
            }
            _ => None,
        }
    }

    /// Like `accepts_reports`, and the open window looks for drinks: only then may a drink be reported.
    pub fn accepts_drink(&self) -> bool {
        self.accepts_reports() && matches!(&self.phase, Phase::Active { grant, .. } if grant.watch_drink)
    }

    /// Decides what to do at `now` (seconds on any monotonic clock). `jitter` is a random number
    /// in [0, 1] used only to space "Ogni tanto" windows.
    pub fn tick(&mut self, now: u64, jitter: f64) -> Action {
        // An expired request is dropped first: with the mode "Spenta" it is what allows a window at all.
        if self.calibration.is_some_and(|(_, until)| now >= until) {
            self.calibration = None;
        }
        if self.drink.is_some_and(|until| now >= until) {
            self.drink = None;
        }
        if !self.allowed() {
            self.calibration = None;
            self.drink = None;
            return self.stop_open_window();
        }
        // A drink watch needs a real mode: with "Spenta" (a calibration running) it is dropped.
        if self.mode == Mode::Off {
            self.drink = None;
        }
        // `&self.phase` borrows the phase to look at it; the borrow must end before we assign a
        // new phase below, so the needed values are copied out first.
        let due = match &self.phase {
            Phase::Active { grant, mode, deadline, .. } => {
                // A calibration waits for nothing: a regular window (or a drink watch) in its way is closed,
                // and the calibration starts on the next tick. A drink watch likewise replaces a regular window.
                let make_room = (self.calibration.is_some() && grant.purpose != Purpose::Calibration) || (self.drink.is_some() && grant.purpose == Purpose::Monitoring);
                if make_room {
                    let id = grant.id;
                    self.phase = Phase::Idle { next_at: Some(now) };
                    return Action::Stop(id);
                }
                if *mode != self.mode || now >= *deadline {
                    let id = grant.id;
                    let next_at = if *mode == self.mode { after_window(*mode, now, jitter) } else { None };
                    self.phase = Phase::Idle { next_at };
                    return Action::Stop(id);
                }
                return Action::Nothing;
            }
            Phase::Idle { next_at: Some(at) } => *at,
            Phase::Idle { next_at: None } => first_start(self.mode, now),
        };
        // `take()` empties the request and hands it over: it is served exactly once.
        let calibration = self.calibration.take();
        // A calibration goes first; a waiting drink watch then gets the next window.
        let drink = if calibration.is_none() { self.drink.take() } else { None };
        if now < due && calibration.is_none() && drink.is_none() {
            self.phase = Phase::Idle { next_at: Some(due) };
            return Action::Nothing;
        }
        self.last_id += 1;
        let (max_secs, sample_interval_ms, sample_count, purpose) = match (calibration, self.mode) {
            (Some((samples, _)), _) => (CALIBRATION_MAX_SECS, CALIBRATION_SAMPLE_GAP_MS, Some(samples), Purpose::Calibration),
            (None, _) if drink.is_some() => (DRINK_MAX_SECS, DRINK_SAMPLE_GAP_MS, None, Purpose::Drink),
            (None, Mode::Sometimes) => (SOMETIMES_MAX_SECS, SOMETIMES_SAMPLE_GAP_MS, Some(SOMETIMES_SAMPLES), Purpose::Monitoring),
            // `Off` cannot get here without a calibration (`allowed` is false); it shares the continuous arm only to keep the match complete.
            (None, Mode::Always | Mode::Off) => (ALWAYS_MAX_SECS, ALWAYS_SAMPLE_GAP_MS, None, Purpose::Monitoring),
        };
        let watch_drink = purpose == Purpose::Drink || (purpose == Purpose::Monitoring && self.mode == Mode::Always);
        let grant = Grant { id: self.last_id, max_ms: max_secs * 1000, sample_interval_ms, sample_count, purpose, watch_drink };
        self.phase = Phase::Active { grant: grant.clone(), mode: self.mode, deadline: now + STARTUP_MAX_SECS, opened: false, started: false };
        Action::Start(grant)
    }

    /// Ends the open window (if any) so the next one starts at once, e.g. for another page (the
    /// dev-only debug window). Returns the id to stop.
    pub fn restart(&mut self, now: u64) -> Option<u64> {
        let previous = std::mem::replace(&mut self.phase, Phase::Idle { next_at: Some(now) });
        match previous {
            Phase::Active { grant, .. } => Some(grant.id),
            Phase::Idle { next_at } => {
                self.phase = Phase::Idle { next_at };
                None
            }
        }
    }

    /// Closes the open window (if any) because something is no longer allowed, and forgets the schedule.
    fn stop_open_window(&mut self) -> Action {
        // `std::mem::replace` puts the new value in place and hands back the old one, so we can
        // look at the old phase without keeping a borrow of `self` alive.
        let previous = std::mem::replace(&mut self.phase, Phase::Idle { next_at: None });
        match previous {
            Phase::Active { grant, .. } => Action::Stop(grant.id),
            Phase::Idle { .. } => Action::Nothing,
        }
    }

    /// The page asks to open the stream for window `id`. True at most once per window, and only
    /// while everything is still allowed.
    pub fn confirm_open(&mut self, id: u64) -> bool {
        if !self.allowed() {
            return false;
        }
        match &mut self.phase {
            // `&mut` borrows the phase mutably so `opened` can be flipped in place.
            Phase::Active { grant, opened, .. } if grant.id == id && !*opened => {
                *opened = true;
                true
            }
            _ => false,
        }
    }

    /// The page reports that the stream of window `id` is open (the camera is on). True once per
    /// window, only for the open window that was allowed to ask for its stream, and only while the
    /// startup time has not run out: a page that gets `false` must stop every track at once. From
    /// here the window lasts its own limit.
    pub fn stream_started(&mut self, id: u64, now: u64) -> bool {
        if !self.allowed() {
            return false;
        }
        match &mut self.phase {
            Phase::Active { grant, deadline, opened: true, started, .. } if grant.id == id && !*started && now < *deadline => {
                *started = true;
                *deadline = now + grant.max_ms / 1000;
                true
            }
            _ => false,
        }
    }

    /// True while the WebView2 camera permission request may be answered: a window is open and
    /// the page was already allowed to ask for it.
    pub fn permission_ok(&self) -> bool {
        self.allowed() && matches!(self.phase, Phase::Active { opened: true, .. })
    }

    /// True while the numbers the page sends (camera decisions) may be believed: a window the
    /// backend granted is open, the page was allowed to ask for its stream, and everything is still
    /// allowed. Outside a window the camera is off, so there is nothing legitimate to report.
    pub fn accepts_reports(&self) -> bool {
        self.permission_ok()
    }

    /// True when the open window samples for as long as it lasts (`sample_count` is `None`): a
    /// "Sempre attiva" window or a drink watch, in any mode. Its decisions come every couple of
    /// seconds, so one of them is noise. A window that takes a few samples and ends, a calibration
    /// or no window at all is not continuous. The window decides, not the mode.
    pub fn reports_continuously(&self) -> bool {
        // `matches!` with an `if` guard: is the phase `Active` and does its grant have no sample count?
        matches!(&self.phase, Phase::Active { grant, .. } if grant.sample_count.is_none())
    }

    /// Like `accepts_reports`, and the open window is a calibration one: only then may a baseline be saved.
    pub fn accepts_calibration(&self) -> bool {
        self.accepts_reports() && matches!(&self.phase, Phase::Active { grant, .. } if grant.purpose == Purpose::Calibration)
    }

    /// The page reports that window `id` is over (every track stopped).
    pub fn window_ended(&mut self, id: u64, now: u64, jitter: f64, outcome: Outcome) {
        let _ = outcome;
        // `if let ... && ...` (a "let chain"): match the phase and test the id in one condition.
        if let Phase::Active { grant, mode, .. } = &self.phase
            && grant.id == id
        {
            let mut next_at = after_window(*mode, now, jitter);
            if outcome.failed || outcome.samples == 0 {
                // A failed or empty window must not be retried at once: wait longer each time.
                self.backoff_secs = if self.backoff_secs == 0 { BACKOFF_START_SECS } else { (self.backoff_secs * 2).min(BACKOFF_MAX_SECS) };
                next_at = next_at.map(|at| at.max(now + self.backoff_secs));
            } else {
                self.backoff_secs = 0;
            }
            self.phase = Phase::Idle { next_at };
        }
    }
}

/// When the first window opens after the camera became allowed: "Sempre attiva" at once,
/// "Ogni tanto" after a short delay.
fn first_start(mode: Mode, now: u64) -> u64 {
    match mode {
        Mode::Sometimes => now + FIRST_DELAY_SECS,
        Mode::Always | Mode::Off => now,
    }
}

/// When the next window opens after one ended at `now`.
fn after_window(mode: Mode, now: u64, jitter: f64) -> Option<u64> {
    match mode {
        Mode::Sometimes => Some(now + GAP_MIN_SECS + ((GAP_MAX_SECS - GAP_MIN_SECS) as f64 * jitter.clamp(0.0, 1.0)) as u64),
        Mode::Always => Some(now),
        Mode::Off => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: Outcome = Outcome { samples: 3, failed: false };
    const BAD: Outcome = Outcome { samples: 0, failed: true };
    const EMPTY: Outcome = Outcome { samples: 0, failed: false };

    /// A state with everything granted: consent, a camera, not paused.
    fn ready(mode: Mode) -> CameraState {
        let mut s = CameraState::new(mode, true, None);
        s.set_available(true);
        s.set_guidelines_loaded(true);
        s
    }

    fn started(action: Action) -> Grant {
        match action {
            Action::Start(grant) => grant,
            other => panic!("expected a start, got {other:?}"),
        }
    }

    #[test]
    fn calibration_is_refused_unless_everything_is_allowed() {
        let mut no_consent = CameraState::new(Mode::Sometimes, false, None);
        no_consent.set_available(true);
        assert_eq!(no_consent.request_calibration(0, 5), Err(CalibrationRefusal::NoConsent));
        let mut no_camera = CameraState::new(Mode::Sometimes, true, None);
        assert_eq!(no_camera.request_calibration(0, 5), Err(CalibrationRefusal::NoCamera));
        let mut paused = ready(Mode::Always);
        paused.set_paused(true);
        assert_eq!(paused.request_calibration(0, 5), Err(CalibrationRefusal::Paused));
        let mut on_break = ready(Mode::Always);
        on_break.set_break_active(true);
        assert_eq!(on_break.request_calibration(0, 5), Err(CalibrationRefusal::BreakActive));
        // A refused request leaves nothing pending: when things are allowed later, no window opens by itself.
        no_consent.set_consent(true);
        assert_eq!(no_consent.tick(0, 0.0), Action::Nothing);
    }

    #[test]
    fn with_the_mode_off_a_requested_calibration_runs_and_nothing_else_follows() {
        let mut s = ready(Mode::Off);
        assert_eq!(s.tick(0, 0.0), Action::Nothing);
        assert_eq!(s.request_calibration(0, 5), Ok(()));
        assert!(s.status().testing);
        let grant = started(s.tick(1, 0.0));
        assert_eq!(grant.purpose, Purpose::Calibration);
        assert!(s.confirm_open(grant.id));
        assert!(s.accepts_calibration());
        s.window_ended(grant.id, 9, 0.0, Outcome { samples: 5, failed: false });
        assert!(!s.status().testing);
        assert!(!s.permission_ok());
        for t in 10..10_000 {
            assert_eq!(s.tick(t, 0.5), Action::Nothing, "no monitoring window with the mode off");
        }
    }

    #[test]
    fn with_the_mode_off_an_expired_request_opens_nothing() {
        let mut s = ready(Mode::Off);
        s.request_calibration(0, 5).unwrap();
        assert_eq!(s.tick(CALIBRATION_REQUEST_SECS, 0.0), Action::Nothing);
        assert!(!s.status().testing);
        assert_eq!(s.tick(CALIBRATION_REQUEST_SECS + 1, 0.0), Action::Nothing);
    }

    #[test]
    fn a_restart_ends_the_open_window_and_the_next_one_starts_at_once() {
        let mut s = ready(Mode::Always);
        let first = started(s.tick(0, 0.0));
        s.confirm_open(first.id);
        assert_eq!(s.restart(5), Some(first.id));
        assert!(!s.permission_ok(), "the old window is closed");
        let second = started(s.tick(5, 0.0));
        assert!(second.id > first.id);
        let mut idle = ready(Mode::Sometimes);
        assert_eq!(idle.restart(0), None, "nothing open: nothing to stop, and the schedule is kept");
    }

    #[test]
    fn a_drink_watch_replaces_a_regular_window_and_the_schedule_resumes_after_it() {
        let mut s = ready(Mode::Always);
        let regular = started(s.tick(0, 0.0));
        s.confirm_open(regular.id);
        assert!(s.request_drink_watch(5));
        assert_eq!(s.tick(5, 0.0), Action::Stop(regular.id));
        let watch = started(s.tick(6, 0.0));
        assert_eq!(watch.purpose, Purpose::Drink);
        assert_eq!(watch.sample_count, None);
        assert!(watch.max_ms <= 120_000);
        assert!(s.confirm_open(watch.id));
        assert!(s.accepts_drink());
        assert_eq!(s.end_drink_watch(20, 0.0), Some(watch.id));
        assert!(!s.accepts_drink());
        assert_eq!(started(s.tick(20, 0.0)).purpose, Purpose::Monitoring, "Sempre attiva goes on");
    }

    #[test]
    fn sempre_attiva_looks_for_drinks_in_its_regular_windows_and_ogni_tanto_does_not() {
        let mut always = ready(Mode::Always);
        let grant = started(always.tick(0, 0.0));
        assert_eq!(grant.purpose, Purpose::Monitoring);
        assert!(grant.watch_drink);
        assert!(!always.accepts_drink(), "not before the page opened the window");
        assert!(always.confirm_open(grant.id));
        assert!(always.accepts_drink(), "a sip is noticed without any reminder");

        let mut sometimes = ready(Mode::Sometimes);
        sometimes.tick(0, 0.0);
        let grant = started(sometimes.tick(FIRST_DELAY_SECS, 0.0));
        assert!(!grant.watch_drink, "three samples in ten seconds cannot catch a sip");
        assert!(sometimes.confirm_open(grant.id));
        assert!(!sometimes.accepts_drink());

        let mut calibrating = ready(Mode::Always);
        calibrating.request_calibration(0, 5).unwrap();
        let grant = started(calibrating.tick(0, 0.0));
        assert!(!grant.watch_drink, "a calibration looks for nothing else");
    }

    #[test]
    fn a_drink_watch_waits_for_nothing_in_sometimes_mode() {
        let mut s = ready(Mode::Sometimes);
        assert_eq!(s.tick(0, 0.0), Action::Nothing, "first regular window is 30 s away");
        assert!(s.request_drink_watch(1));
        assert_eq!(started(s.tick(1, 0.0)).purpose, Purpose::Drink);
    }

    #[test]
    fn no_drink_watch_with_the_camera_off_or_without_consent_or_paused() {
        let mut off = ready(Mode::Off);
        assert!(!off.request_drink_watch(0));
        assert_eq!(off.tick(0, 0.0), Action::Nothing);
        let mut no_consent = CameraState::new(Mode::Always, false, None);
        no_consent.set_available(true);
        no_consent.set_guidelines_loaded(true);
        assert!(!no_consent.request_drink_watch(0));
        let mut paused = ready(Mode::Sometimes);
        paused.set_paused(true);
        assert!(!paused.request_drink_watch(0));
    }

    #[test]
    fn a_drink_watch_is_refused_while_a_break_covers_the_screen_and_served_once_it_ended() {
        let mut s = ready(Mode::Always);
        s.set_break_active(true);
        assert!(!s.request_drink_watch(0), "refused during a break: the camera is off");
        // The flag must be synced before the request: right after an emergency exit it is the caller's job.
        s.set_break_active(false);
        assert!(s.request_drink_watch(1));
        assert_eq!(started(s.tick(1, 0.0)).purpose, Purpose::Drink);
    }

    #[test]
    fn a_drink_watch_ends_at_its_deadline_and_an_unserved_request_expires() {
        let mut s = ready(Mode::Sometimes);
        s.request_drink_watch(0);
        let watch = started(s.tick(0, 0.0));
        s.confirm_open(watch.id);
        s.stream_started(watch.id, 0);
        assert_eq!(s.tick(DRINK_MAX_SECS - 1, 0.0), Action::Nothing);
        assert_eq!(s.tick(DRINK_MAX_SECS, 0.0), Action::Stop(watch.id));
        let mut late = ready(Mode::Sometimes);
        late.drink = Some(DRINK_REQUEST_SECS);
        assert_eq!(late.tick(DRINK_REQUEST_SECS, 0.0), Action::Nothing, "expired");
    }

    #[test]
    fn a_calibration_takes_the_place_of_a_drink_watch() {
        let mut s = ready(Mode::Always);
        s.request_drink_watch(0);
        let watch = started(s.tick(0, 0.0));
        s.request_calibration(1, 5).unwrap();
        assert_eq!(s.tick(1, 0.0), Action::Stop(watch.id));
        assert_eq!(started(s.tick(2, 0.0)).purpose, Purpose::Calibration);
    }

    #[test]
    fn a_saved_test_updates_the_suggestion_and_the_counter() {
        let mut s = ready(Mode::Off);
        assert_eq!(s.status().suggested, None);
        s.test_succeeded(Mode::Always);
        assert_eq!(s.status().suggested, Some(Mode::Always));
        assert_eq!(s.status().tests_done, 1);
    }

    #[test]
    fn a_calibration_window_opens_at_once_even_before_the_first_delay_of_sometimes() {
        let mut s = ready(Mode::Sometimes);
        assert_eq!(s.request_calibration(0, 5), Ok(()));
        let grant = started(s.tick(0, 0.0));
        assert_eq!(grant.purpose, Purpose::Calibration);
        assert_eq!(grant.sample_count, Some(5));
        assert!(grant.max_ms <= 20_000, "a calibration window is short");
        // It is a normal window: the page must still ask for it, once.
        assert!(s.confirm_open(grant.id));
        assert!(!s.confirm_open(grant.id));
    }

    #[test]
    fn the_request_is_served_once_then_the_normal_schedule_resumes() {
        let mut s = ready(Mode::Sometimes);
        s.request_calibration(0, 5).unwrap();
        let grant = started(s.tick(0, 0.0));
        s.window_ended(grant.id, 8, 0.0, Outcome { samples: 5, failed: false });
        // The normal gap follows; no second calibration window.
        assert_eq!(s.tick(9, 0.0), Action::Nothing);
        let next = started(s.tick(8 + GAP_MIN_SECS, 0.0));
        assert_eq!(next.purpose, Purpose::Monitoring);
    }

    #[test]
    fn a_calibration_request_closes_a_running_monitoring_window_first() {
        let mut s = ready(Mode::Always);
        let running = started(s.tick(0, 0.0));
        assert_eq!(running.purpose, Purpose::Monitoring);
        s.confirm_open(running.id);
        s.request_calibration(5, 5).unwrap();
        assert_eq!(s.tick(5, 0.0), Action::Stop(running.id));
        assert!(!s.permission_ok(), "the old window is closed");
        let grant = started(s.tick(6, 0.0));
        assert_eq!(grant.purpose, Purpose::Calibration);
    }

    #[test]
    fn a_calibration_window_is_not_cut_short_by_another_request() {
        let mut s = ready(Mode::Always);
        s.request_calibration(0, 5).unwrap();
        let grant = started(s.tick(0, 0.0));
        s.request_calibration(1, 5).unwrap();
        assert_eq!(s.tick(1, 0.0), Action::Nothing);
        assert_eq!(s.tick(2, 0.0), Action::Nothing);
        s.window_ended(grant.id, 3, 0.0, GOOD);
        // A request made while the calibration was running is the same request: no second one is queued.
        assert_eq!(started(s.tick(3, 0.0)).purpose, Purpose::Monitoring);
    }

    #[test]
    fn an_unserved_request_expires() {
        let mut s = ready(Mode::Always);
        s.request_calibration(0, 5).unwrap();
        s.set_break_active(true);
        assert_eq!(s.tick(1, 0.0), Action::Nothing, "no window while a break covers the screen");
        s.set_break_active(false);
        // The request died with the blocked tick: nothing opens a calibration window on its own later.
        assert_eq!(started(s.tick(2, 0.0)).purpose, Purpose::Monitoring);
    }

    #[test]
    fn withdrawing_consent_cancels_a_pending_calibration() {
        let mut s = ready(Mode::Sometimes);
        s.request_calibration(0, 5).unwrap();
        s.set_consent(false);
        assert_eq!(s.tick(0, 0.0), Action::Nothing);
        s.set_consent(true);
        assert_eq!(s.tick(1, 0.0), Action::Nothing, "the old request is gone; Sometimes waits its first delay");
    }

    #[test]
    fn numbers_from_the_page_are_accepted_only_inside_an_approved_open_window() {
        let mut s = ready(Mode::Always);
        assert!(!s.accepts_reports(), "no window yet");
        let grant = started(s.tick(0, 0.0));
        assert!(!s.accepts_reports(), "granted, but the page has not been allowed to ask for the stream yet");
        assert!(s.confirm_open(grant.id));
        assert!(s.accepts_reports());
        s.window_ended(grant.id, 5, 0.0, GOOD);
        assert!(!s.accepts_reports(), "the window is over");
    }

    #[test]
    fn reports_stop_being_accepted_the_moment_anything_stops_being_allowed() {
        let open = |mode| {
            let mut s = ready(mode);
            let grant = started(s.tick(0, 0.0));
            assert!(s.confirm_open(grant.id));
            (s, grant)
        };
        let (mut s, _) = open(Mode::Always);
        s.set_consent(false);
        assert!(!s.accepts_reports(), "consent withdrawn");
        let (mut s, _) = open(Mode::Always);
        s.set_paused(true);
        assert!(!s.accepts_reports(), "paused");
        let (mut s, _) = open(Mode::Always);
        s.set_break_active(true);
        assert!(!s.accepts_reports(), "a strict break covers the screen");
        let (mut s, grant) = open(Mode::Always);
        s.set_mode(Mode::Off);
        assert_eq!(s.tick(1, 0.0), Action::Stop(grant.id));
        assert!(!s.accepts_reports(), "mode switched off");
    }

    #[test]
    fn a_window_reports_continuously_when_it_samples_for_as_long_as_it_lasts() {
        let opened = |s: &mut CameraState, now: u64| {
            let grant = started(s.tick(now, 0.0));
            assert!(s.confirm_open(grant.id));
        };
        // A drink watch in "Ogni tanto" has no sample count: it is continuous, whatever the mode.
        let mut watch = ready(Mode::Sometimes);
        assert!(watch.request_drink_watch(0));
        opened(&mut watch, 1);
        assert!(watch.reports_continuously(), "drink watch in Ogni tanto");
        // A normal "Ogni tanto" window takes a few samples and ends: not continuous.
        let mut sometimes = ready(Mode::Sometimes);
        sometimes.tick(0, 0.0);
        opened(&mut sometimes, FIRST_DELAY_SECS);
        assert!(!sometimes.reports_continuously(), "regular Ogni tanto window");
        let mut always = ready(Mode::Always);
        opened(&mut always, 0);
        assert!(always.reports_continuously(), "Sempre attiva");
        let mut calibrating = ready(Mode::Always);
        calibrating.request_calibration(0, 5).unwrap();
        opened(&mut calibrating, 1);
        assert!(!calibrating.reports_continuously(), "calibration takes a fixed number of samples");
        assert!(!ready(Mode::Always).reports_continuously(), "no window open");
    }

    #[test]
    fn a_calibration_result_is_accepted_only_inside_an_approved_calibration_window() {
        let mut s = ready(Mode::Always);
        assert!(!s.accepts_calibration(), "no window at all");
        let monitoring = started(s.tick(0, 0.0));
        s.confirm_open(monitoring.id);
        assert!(!s.accepts_calibration(), "a monitoring window is not a calibration");
        s.request_calibration(1, 5).unwrap();
        assert_eq!(s.tick(1, 0.0), Action::Stop(monitoring.id));
        let grant = started(s.tick(2, 0.0));
        assert_eq!(grant.purpose, Purpose::Calibration);
        assert!(!s.accepts_calibration(), "served, but not opened by the page yet");
        s.confirm_open(grant.id);
        assert!(s.accepts_calibration());
        s.window_ended(grant.id, 6, 0.0, GOOD);
        assert!(!s.accepts_calibration(), "the window is over");
    }

    #[test]
    fn the_samples_per_decision_of_the_guidelines_match_the_sometimes_window() {
        let guidelines = crate::rules::guidelines::Guidelines::from_toml(include_str!("../../resources/guidelines.toml")).unwrap();
        assert_eq!(SOMETIMES_SAMPLES, guidelines.camera.samples_per_decision);
    }

    #[test]
    fn the_default_mode_is_off_and_the_default_state_never_starts() {
        assert_eq!(Mode::default(), Mode::Off);
        let mut s = CameraState::new(Mode::default(), false, None);
        for t in 0..10_000 {
            assert_eq!(s.tick(t, 0.0), Action::Nothing);
        }
    }

    #[test]
    fn no_consent_means_never_start_in_any_mode() {
        for mode in [Mode::Off, Mode::Sometimes, Mode::Always] {
            let mut s = CameraState::new(mode, false, None);
            s.set_available(true);
            for t in (0..100_000).step_by(7) {
                assert_eq!(s.tick(t, 0.5), Action::Nothing, "{mode:?} at {t}");
            }
            assert!(!s.confirm_open(1));
            assert!(!s.permission_ok());
        }
    }

    #[test]
    fn no_camera_means_never_start_and_the_status_reads_off() {
        let mut s = CameraState::new(Mode::Always, true, None); // available is still false
        assert_eq!(s.tick(0, 0.0), Action::Nothing);
        assert_eq!(s.tick(1000, 0.0), Action::Nothing);
        assert_eq!(s.status().mode, Mode::Off);
        assert!(!s.status().available);
    }

    #[test]
    fn off_mode_never_starts_even_with_consent_and_a_camera() {
        let mut s = ready(Mode::Off);
        for t in 0..5000 {
            assert_eq!(s.tick(t, 0.0), Action::Nothing);
        }
    }

    #[test]
    fn paused_never_starts() {
        let mut s = ready(Mode::Always);
        s.set_paused(true);
        assert_eq!(s.tick(0, 0.0), Action::Nothing);
        assert_eq!(s.tick(500, 0.0), Action::Nothing);
        s.set_paused(false);
        assert!(matches!(s.tick(501, 0.0), Action::Start(_)));
    }

    #[test]
    fn always_starts_at_once_with_a_continuous_low_rate_window() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        assert_eq!(grant.sample_count, None);
        // 1-2 fps means a sample every 500-1000 ms.
        assert!((500..=1000).contains(&grant.sample_interval_ms));
        assert_eq!(grant.max_ms, ALWAYS_MAX_SECS * 1000);
    }

    #[test]
    fn sometimes_waits_then_takes_three_samples_inside_about_ten_seconds() {
        let mut s = ready(Mode::Sometimes);
        assert_eq!(s.tick(0, 0.0), Action::Nothing);
        assert_eq!(s.tick(FIRST_DELAY_SECS - 1, 0.0), Action::Nothing);
        let grant = started(s.tick(FIRST_DELAY_SECS, 0.0));
        assert_eq!(grant.sample_count, Some(3));
        assert_eq!(grant.max_ms, SOMETIMES_MAX_SECS * 1000);
        // Warm-up (1 s in the page) + 2 gaps between 3 samples must fit in about 10 s.
        assert!(1000 + 2 * grant.sample_interval_ms <= 10_000);
    }

    #[test]
    fn sometimes_gaps_are_random_within_the_range() {
        for (jitter, expected) in [(0.0, GAP_MIN_SECS), (1.0, GAP_MAX_SECS), (0.5, (GAP_MIN_SECS + GAP_MAX_SECS) / 2)] {
            let mut s = ready(Mode::Sometimes);
            s.tick(0, 0.0);
            let grant = started(s.tick(FIRST_DELAY_SECS, 0.0));
            s.confirm_open(grant.id);
            s.window_ended(grant.id, 100, jitter, GOOD);
            assert_eq!(s.tick(100 + expected - 1, 0.0), Action::Nothing, "jitter {jitter}");
            assert!(matches!(s.tick(100 + expected, 0.0), Action::Start(_)), "jitter {jitter}");
        }
    }

    #[test]
    fn a_jitter_outside_zero_to_one_is_clamped() {
        let mut s = ready(Mode::Sometimes);
        s.tick(0, 0.0);
        let grant = started(s.tick(FIRST_DELAY_SECS, 0.0));
        s.window_ended(grant.id, 100, 50.0, GOOD);
        assert!(matches!(s.tick(100 + GAP_MAX_SECS, 0.0), Action::Start(_)));
    }

    #[test]
    fn the_backend_stops_a_window_at_its_deadline_even_if_the_page_says_nothing() {
        let mut s = ready(Mode::Sometimes);
        s.tick(0, 0.0);
        let grant = started(s.tick(FIRST_DELAY_SECS, 0.0));
        s.confirm_open(grant.id);
        s.stream_started(grant.id, FIRST_DELAY_SECS);
        let end = FIRST_DELAY_SECS + SOMETIMES_MAX_SECS;
        assert_eq!(s.tick(end - 1, 0.0), Action::Nothing);
        assert_eq!(s.tick(end, 0.0), Action::Stop(grant.id));
        assert!(!s.status().active);
        assert!(!s.permission_ok());
    }

    #[test]
    fn always_renews_the_window_after_the_deadline() {
        let mut s = ready(Mode::Always);
        let first = started(s.tick(0, 0.0));
        s.confirm_open(first.id);
        s.stream_started(first.id, 0);
        assert_eq!(s.tick(ALWAYS_MAX_SECS, 0.0), Action::Stop(first.id));
        let second = started(s.tick(ALWAYS_MAX_SECS + 1, 0.0));
        assert_ne!(first.id, second.id);
    }

    #[test]
    fn the_window_time_starts_when_the_stream_does() {
        let mut s = ready(Mode::Off);
        s.request_calibration(0, 3).unwrap();
        let grant = started(s.tick(0, 0.0));
        assert!(s.confirm_open(grant.id));
        // The page took 20 s to load the models and answer the permission prompt: still open.
        assert_eq!(s.tick(20, 0.0), Action::Nothing);
        assert!(s.stream_started(grant.id, 20));
        // From the start of the stream the window lasts its own limit (15 s), not the startup one.
        assert_eq!(s.tick(34, 0.0), Action::Nothing);
        assert_eq!(s.tick(35, 0.0), Action::Stop(grant.id));
    }

    #[test]
    fn a_window_that_never_starts_is_stopped_after_the_startup_limit() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        assert!(s.confirm_open(grant.id));
        assert_eq!(s.tick(STARTUP_MAX_SECS - 1, 0.0), Action::Nothing);
        assert_eq!(s.tick(STARTUP_MAX_SECS, 0.0), Action::Stop(grant.id));
        assert!(!s.permission_ok());
    }

    #[test]
    fn stream_started_counts_once_and_only_for_the_open_window() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        assert!(!s.stream_started(grant.id, 1), "not before the page was allowed to open it");
        assert!(s.confirm_open(grant.id));
        assert!(!s.stream_started(grant.id + 1, 1), "wrong id");
        assert!(s.stream_started(grant.id, 1));
        assert!(!s.stream_started(grant.id, 2), "second start of the same window");
        // A window the backend already closed (the permission prompt stayed open past the limit).
        let mut late = ready(Mode::Always);
        let slow = started(late.tick(0, 0.0));
        assert!(late.confirm_open(slow.id));
        assert!(!late.stream_started(slow.id, STARTUP_MAX_SECS), "the startup limit has passed");
        assert_eq!(late.tick(STARTUP_MAX_SECS, 0.0), Action::Stop(slow.id));
        assert!(!late.stream_started(slow.id, STARTUP_MAX_SECS + 1), "the window is closed");
        // No longer allowed: refused.
        let mut paused = ready(Mode::Always);
        let g = started(paused.tick(0, 0.0));
        assert!(paused.confirm_open(g.id));
        paused.set_paused(true);
        assert!(!paused.stream_started(g.id, 1));
    }

    #[test]
    fn a_renewed_always_window_goes_through_the_same_start() {
        let mut s = ready(Mode::Always);
        let first = started(s.tick(0, 0.0));
        assert!(s.confirm_open(first.id));
        assert!(s.stream_started(first.id, 0));
        assert_eq!(s.tick(ALWAYS_MAX_SECS, 0.0), Action::Stop(first.id));
        let second = started(s.tick(ALWAYS_MAX_SECS + 1, 0.0));
        assert!(s.confirm_open(second.id));
        // Not started: the renewed window is held to the startup limit too.
        assert_eq!(s.tick(ALWAYS_MAX_SECS + 1 + STARTUP_MAX_SECS, 0.0), Action::Stop(second.id));
    }

    #[test]
    fn a_window_can_be_opened_once_only() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        assert!(!s.permission_ok(), "not before the page asks");
        assert!(!s.confirm_open(grant.id + 1), "wrong id");
        assert!(s.confirm_open(grant.id));
        assert!(s.permission_ok());
        assert!(!s.confirm_open(grant.id), "second open of the same window");
    }

    #[test]
    fn withdrawing_consent_stops_the_open_window_at_once() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        s.confirm_open(grant.id);
        s.set_consent(false);
        assert!(!s.confirm_open(grant.id));
        assert!(!s.permission_ok());
        assert_eq!(s.tick(1, 0.0), Action::Stop(grant.id));
        assert_eq!(s.tick(2, 0.0), Action::Nothing);
    }

    #[test]
    fn changing_the_mode_stops_the_open_window() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        s.set_mode(Mode::Off);
        assert_eq!(s.tick(1, 0.0), Action::Stop(grant.id));

        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        s.set_mode(Mode::Sometimes);
        assert_eq!(s.tick(1, 0.0), Action::Stop(grant.id));
        assert_eq!(s.tick(2, 0.0), Action::Nothing, "the new mode waits for its own first delay");
    }

    #[test]
    fn pausing_or_losing_the_camera_stops_the_open_window() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        s.set_paused(true);
        assert_eq!(s.tick(1, 0.0), Action::Stop(grant.id));

        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        s.set_available(false);
        assert_eq!(s.tick(1, 0.0), Action::Stop(grant.id));
    }

    #[test]
    fn a_late_report_for_an_old_window_changes_nothing() {
        let mut s = ready(Mode::Always);
        let first = started(s.tick(0, 0.0));
        s.confirm_open(first.id);
        s.stream_started(first.id, 0);
        assert_eq!(s.tick(ALWAYS_MAX_SECS - 1, 0.0), Action::Nothing);
        assert_eq!(s.tick(ALWAYS_MAX_SECS, 0.0), Action::Stop(first.id));
        let second = started(s.tick(ALWAYS_MAX_SECS + 1, 0.0));
        s.window_ended(first.id, ALWAYS_MAX_SECS + 2, 0.0, GOOD);
        assert!(s.status().active, "the new window is untouched");
        assert!(s.confirm_open(second.id));
    }

    #[test]
    fn the_page_reporting_the_end_closes_the_window_without_a_stop() {
        let mut s = ready(Mode::Sometimes);
        s.tick(0, 0.0);
        let grant = started(s.tick(FIRST_DELAY_SECS, 0.0));
        s.confirm_open(grant.id);
        s.window_ended(grant.id, FIRST_DELAY_SECS + 9, 0.0, GOOD);
        assert!(!s.status().active);
        assert_eq!(s.tick(FIRST_DELAY_SECS + 10, 0.0), Action::Nothing);
    }

    #[test]
    fn switching_consent_back_on_waits_for_the_normal_schedule() {
        let mut s = ready(Mode::Sometimes);
        s.set_consent(false);
        assert_eq!(s.tick(1000, 0.0), Action::Nothing);
        s.set_consent(true);
        assert_eq!(s.tick(1001, 0.0), Action::Nothing, "first delay applies again");
        assert!(matches!(s.tick(1001 + FIRST_DELAY_SECS, 0.0), Action::Start(_)));
    }

    #[test]
    fn mode_text_round_trips_through_serde() {
        assert_eq!(serde_json::to_string(&Mode::Sometimes).unwrap(), "\"sometimes\"");
        assert_eq!(serde_json::from_str::<Mode>("\"always\"").unwrap(), Mode::Always);
        assert!(serde_json::from_str::<Mode>("\"loud\"").is_err());
    }

    #[test]
    fn a_strict_break_stops_the_camera_and_refuses_new_windows_until_it_ends() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        s.confirm_open(grant.id);
        s.set_break_active(true);
        assert!(!s.permission_ok());
        assert!(!s.confirm_open(grant.id));
        assert_eq!(s.tick(1, 0.0), Action::Stop(grant.id));
        for t in 2..50 {
            assert_eq!(s.tick(t, 0.0), Action::Nothing, "no window during a break");
        }
        s.set_break_active(false);
        assert!(matches!(s.tick(50, 0.0), Action::Start(_)));
    }

    #[test]
    fn without_loaded_guidelines_the_camera_never_starts_and_an_open_window_is_closed() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        assert!(s.confirm_open(grant.id));
        s.set_guidelines_loaded(false);
        assert!(!s.permission_ok() && !s.accepts_reports());
        assert_eq!(s.tick(1, 0.0), Action::Stop(grant.id));
        for t in 2..50 {
            assert_eq!(s.tick(t, 0.0), Action::Nothing, "no window without guidelines");
        }
        assert_eq!(s.request_calibration(50, 5), Ok(()), "the request itself is allowed, the gate still holds");
        assert_eq!(s.tick(51, 0.0), Action::Nothing);
        s.set_guidelines_loaded(true);
        assert!(matches!(s.tick(52, 0.0), Action::Start(_)));
    }

    #[test]
    fn a_fresh_state_has_no_guidelines_until_told() {
        let mut s = CameraState::new(Mode::Always, true, None);
        s.set_available(true);
        assert_eq!(s.tick(0, 0.0), Action::Nothing);
    }

    #[test]
    fn a_break_that_starts_before_any_window_blocks_the_first_one() {
        let mut s = ready(Mode::Always);
        s.set_break_active(true);
        assert_eq!(s.tick(0, 0.0), Action::Nothing);
    }

    /// Ends the open window `grant` at `now` with `outcome`, then ticks until the next window opens.
    /// Returns that window and the time it opened.
    fn end_and_wait(s: &mut CameraState, grant: &Grant, now: u64, outcome: Outcome) -> (Grant, u64) {
        s.confirm_open(grant.id);
        s.window_ended(grant.id, now, 0.0, outcome);
        (now..now + 5000)
            .find_map(|t| match s.tick(t, 0.0) {
                Action::Start(next) => Some((next, t)),
                _ => None,
            })
            .expect("a window starts again")
    }

    #[test]
    fn failed_or_empty_windows_back_off_30_60_120_up_to_10_minutes() {
        let mut s = ready(Mode::Always);
        let mut grant = started(s.tick(0, 0.0));
        let mut at = 0;
        for expected in [30, 60, 120, 240, 480, 600, 600] {
            let (next, opened) = end_and_wait(&mut s, &grant, at, BAD);
            assert_eq!(opened - at, expected);
            (grant, at) = (next, opened);
        }
    }

    #[test]
    fn a_window_with_no_samples_counts_as_failed() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        assert_eq!(end_and_wait(&mut s, &grant, 0, EMPTY).1, 30);
    }

    #[test]
    fn a_good_window_resets_the_backoff() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        let (grant, at) = end_and_wait(&mut s, &grant, 0, BAD);
        let (grant, at2) = end_and_wait(&mut s, &grant, at, BAD);
        assert_eq!(at2 - at, 60);
        let (grant, at3) = end_and_wait(&mut s, &grant, at2, GOOD);
        assert_eq!(at3 - at2, 0, "a good window is followed at once");
        assert_eq!(end_and_wait(&mut s, &grant, at3, BAD).1 - at3, 30, "the backoff starts over");
    }

    #[test]
    fn a_stop_from_the_backend_does_not_change_the_backoff() {
        let mut s = ready(Mode::Always);
        let grant = started(s.tick(0, 0.0));
        s.confirm_open(grant.id);
        s.stream_started(grant.id, 0);
        assert_eq!(s.tick(ALWAYS_MAX_SECS - 1, 0.0), Action::Nothing);
        assert_eq!(s.tick(ALWAYS_MAX_SECS, 0.0), Action::Stop(grant.id));
        s.window_ended(grant.id, ALWAYS_MAX_SECS + 1, 0.0, BAD);
        assert!(matches!(s.tick(ALWAYS_MAX_SECS + 1, 0.0), Action::Start(_)));
    }
}
