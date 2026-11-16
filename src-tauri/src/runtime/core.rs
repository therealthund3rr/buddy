// The runtime core: ties the rules engine and the scheduler together. Pure: it never reads the
// clock, the OS, the database or the window. The caller passes `now` and the latest activity
// snapshot, and gets back plain data saying what to show, what to log and how the mascot reacts.
// That keeps the whole reminder cycle testable without Tauri.

use crate::activity::ActivitySnapshot;
use crate::camera::metrics::{CameraReport, Presence};
use crate::rules::engine::{Engine, IntervalOverrides, ReminderKind, Response, Tone};
use crate::rules::guidelines::Guidelines;
use crate::scheduler::Scheduler;
use crate::storage::EventKind;
use serde::Serialize;
use super::sustained::Sustained;

/// The continuous camera mode reports every couple of seconds. An unchanged result is written to
/// the event log at most this often (seconds), so the database does not fill up with repeats.
const CAMERA_LOG_GAP_SECS: u64 = 5 * 60;

/// A guided session holds the user "present" for its length plus this margin (seconds), so a late
/// `guided_session_ended` or a slow last exercise does not let the idle reset in.
const GUIDED_MARGIN_SECS: u64 = 10;
/// The longest a hold can last (seconds), whatever the page asks: a page that reloads mid-session
/// never sends the end, and the hold must run out by itself.
const GUIDED_MAX_SECS: u64 = 15 * 60;

/// When a hold started at `now` for a session of `seconds` ends: the session plus the margin,
/// never more than `GUIDED_MAX_SECS`.
pub fn guided_hold_until(now: u64, seconds: u64) -> u64 {
    now + seconds.saturating_add(GUIDED_MARGIN_SECS).min(GUIDED_MAX_SECS)
}

/// What the interface needs to draw one reminder. Sent to the webview as JSON.
// `Serialize` is serde's "turn me into JSON" trait; `derive` writes the code for it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReminderView {
    /// Token of this display: it changes every time a reminder is shown. The page sends it back
    /// with its answer, so an answer meant for a reminder that was replaced meanwhile is ignored.
    pub id: u64,
    /// Italian text from `guidelines.toml`, chosen by the scheduler.
    pub text: String,
    /// Sprite state to hold while the bubble is open: `look_far`, `drink`, `stretch`, `sad` or `idle`.
    pub mascot: &'static str,
    /// Fullscreen or a call is on: only the speech bubble, nothing that grabs attention.
    pub bubble_only: bool,
    pub insistent: bool,
    /// A movement reminder with exercises available: the bubble offers a guided stretching session.
    pub offers_stretch: bool,
    /// For the "Tra N min" button label.
    pub postpone_minutes: u32,
    /// The camera watches for a drink while this reminder is open ("ti guardo: quando bevi lo
    /// segno io"). The core sets it for a water reminder; the runtime keeps it only if the camera can look.
    pub watch_drink: bool,
    /// For a reminder that includes the eyes: how long the guided "look far" countdown lasts
    /// (`rules.eyes.break_seconds`). `Option` is Rust's "maybe": `None` means no countdown is offered.
    pub break_seconds: Option<u32>,
}

/// What one tick of the loop asks the caller to do.
#[derive(Debug, Clone, PartialEq)]
pub struct TickOutput {
    pub show: Option<ReminderView>,
    /// The open reminder was withdrawn without an answer (paused, or the engine reset): hide the bubble.
    pub hide: bool,
    /// The user has been away long enough that the mascot should sleep.
    pub user_idle: bool,
}

/// One row for the event log.
#[derive(Debug, Clone, PartialEq)]
pub struct LogEntry {
    pub kind: EventKind,
    pub rule_id: Option<u64>,
    pub value: Option<f64>,
    /// Which reminder it was about ("eyes", "hydration", "movement", "posture", "distance").
    pub label: &'static str,
}

/// The result of answering the open reminder.
#[derive(Debug, Clone, PartialEq)]
pub struct Answered {
    pub logs: Vec<LogEntry>,
    /// Sprite state to play next: `happy`, `sad` or `idle`.
    pub mascot: &'static str,
}

/// What a freshly loaded page needs to draw itself (it may have missed the events).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UiState {
    pub user_idle: bool,
    pub reminder: Option<ReminderView>,
}

/// Every reminder kind: `respond` (the user's own answer) covers all of them.
const ALL_KINDS: [ReminderKind; 5] =
    [ReminderKind::Eyes, ReminderKind::Hydration, ReminderKind::Movement, ReminderKind::Posture, ReminderKind::Distance];

/// One engine reminder inside the open display.
struct Entry {
    id: u64,
    kind: ReminderKind,
    postponements: u32,
}

struct Open {
    entries: Vec<Entry>,
    bubble_only: bool,
    /// What the page was told, kept so it can be sent again on request. Its `watch_drink` is
    /// true only once the runtime has confirmed the camera really is watching.
    view: ReminderView,
    /// The core's wish: this is a water reminder, outside a game or a call. Whoever shows the
    /// reminder asks the camera for it and confirms the outcome with `confirm_drink_watch`.
    wants_drink_watch: bool,
}

pub struct Core {
    engine: Engine,
    scheduler: Scheduler,
    idle_reset_secs: u64,
    postpone_minutes: u32,
    postponements_before_tone_change: u32,
    open: Option<Open>,
    /// Counter behind `ReminderView::id`.
    displays: u64,
    user_idle: bool,
    /// True when `exercises.toml` loaded: without exercises there is nothing to guide.
    stretch_available: bool,
    /// The latest "someone is at the desk" result from the camera, and how long it counts.
    presence: Presence,
    presence_valid_secs: u64,
    absence_valid_secs: u64,
    short_idle_secs: u64,
    /// While a guided session runs the user counts as present until this time (seconds), however long
    /// the input is still. `Option` is "maybe": `None` means no hold.
    hold_until: Option<u64>,
    /// The last camera result written to the log and when (see `CAMERA_LOG_GAP_SECS`).
    last_logged: Option<(u64, CameraReport)>,
    /// Length of the guided eye break offered with an eyes reminder.
    eyes_break_secs: u32,
    /// How long the posture and the distance have looked bad (continuous camera only).
    posture: Sustained,
    distance: Sustained,
    /// When the last drink was counted, by a button or by the camera, and how long until the
    /// camera counts another one (more sips of the same glass are not a new drink).
    last_drink: Option<u64>,
    seen_drink_gap_secs: u64,
}

fn label(kind: ReminderKind) -> &'static str {
    match kind {
        ReminderKind::Eyes => "eyes",
        ReminderKind::Hydration => "hydration",
        ReminderKind::Movement => "movement",
        ReminderKind::Posture => "posture",
        ReminderKind::Distance => "distance",
    }
}

fn mascot_for(kind: ReminderKind) -> &'static str {
    match kind {
        ReminderKind::Eyes => "look_far",
        ReminderKind::Hydration => "drink",
        ReminderKind::Movement => "stretch",
        // Design choice: no sprite exists for these two, so they borrow the closest animation.
        ReminderKind::Posture => "stretch",
        ReminderKind::Distance => "look_far",
    }
}

impl Core {
    pub fn new(guidelines: &Guidelines, overrides: IntervalOverrides, now: u64) -> Core {
        Core {
            engine: Engine::new(guidelines, overrides, now),
            scheduler: Scheduler::new(guidelines),
            idle_reset_secs: u64::from(guidelines.general.reset_after_idle_minutes) * 60,
            postpone_minutes: guidelines.general.postpone_minutes,
            postponements_before_tone_change: guidelines.general.postponements_before_tone_change,
            open: None,
            displays: 0,
            user_idle: false,
            stretch_available: false,
            presence: Presence::default(),
            presence_valid_secs: u64::from(guidelines.camera.presence_valid_minutes) * 60,
            absence_valid_secs: u64::from(guidelines.camera.absence_valid_minutes) * 60,
            hold_until: None,
            short_idle_secs: u64::from(guidelines.general.short_idle_seconds),
            last_logged: None,
            eyes_break_secs: guidelines.rules.eyes.break_seconds.default,
            posture: Sustained::new(u64::from(guidelines.camera.posture_sustained_seconds), guidelines.camera.posture_sustained_share),
            distance: Sustained::new(u64::from(guidelines.camera.distance_sustained_seconds), guidelines.camera.distance_sustained_share),
            last_drink: None,
            seen_drink_gap_secs: u64::from(guidelines.rules.hydration.seen_drink_gap_seconds),
        }
    }

    /// The user changed the reminder intervals in the settings panel.
    pub fn set_overrides(&mut self, guidelines: &Guidelines, overrides: IntervalOverrides) {
        self.engine.set_overrides(guidelines, overrides);
    }

    /// Says whether guided stretching can be offered (the exercise file loaded).
    pub fn set_stretch_available(&mut self, available: bool) {
        self.stretch_available = available;
    }

    /// The current reminder and idle flag, for a page that has just loaded.
    pub fn ui_state(&self) -> UiState {
        UiState { user_idle: self.user_idle, reminder: self.open.as_ref().map(|o| o.view.clone()) }
    }

    /// The runtime tells whether the camera is really watching for a drink during display
    /// `display`. Ignored if that display is no longer the open one.
    pub fn confirm_drink_watch(&mut self, display: u64, watching: bool) {
        if let Some(open) = self.open.as_mut().filter(|o| o.view.id == display) {
            open.view.watch_drink = watching;
        }
    }

    /// The open reminder as it should be shown again (the emergency exit of a strict break), with
    /// the core's wish for a drink watch put back. `None` when nothing is open.
    pub fn reshow(&self) -> Option<ReminderView> {
        self.open.as_ref().map(|o| ReminderView { watch_drink: o.wants_drink_watch, ..o.view.clone() })
    }

    /// A guided session (stretching, eye break, strict break) is running until `until`: the user
    /// counts as present, because standing up and exercising is not being away.
    pub fn hold_presence(&mut self, until: u64) {
        self.hold_until = Some(until);
    }

    /// The guided session is over: the input and the camera decide again.
    pub fn release_presence(&mut self) {
        self.hold_until = None;
    }

    /// Advances the engine and the scheduler to `now`.
    pub fn tick(&mut self, now: u64, snapshot: &ActivitySnapshot, paused: bool) -> TickOutput {
        // The camera's latest presence result, if fresh, corrects what the input alone says about being away.
        let mut fused = self.presence.fuse(snapshot, now, self.presence_valid_secs, self.absence_valid_secs, self.idle_reset_secs, self.short_idle_secs);
        // A hold beats the input and an "away" from the camera, and runs out by itself at `until`
        // (a page that reloads mid-session never sends the end).
        if self.hold_until.is_some_and(|until| now < until) {
            fused.idle_seconds = fused.idle_seconds.min(self.idle_reset_secs.saturating_sub(1));
        } else {
            self.hold_until = None;
        }
        let snapshot = &fused;
        let user_idle = snapshot.idle_seconds >= self.idle_reset_secs;
        self.user_idle = user_idle;
        if paused {
            // Paused: the engine restarts every counter and drops what was due, so nothing fires
            // while paused and nothing is waiting the moment the user resumes.
            self.engine.restart(now);
            self.posture.clear();
            self.distance.clear();
            let hide = self.withdraw();
            return TickOutput { show: None, hide, user_idle };
        }

        let due = self.engine.tick(now, snapshot);
        let had_open = self.open.is_some();
        match self.scheduler.poll(now, snapshot, &due) {
            Some(shown) => {
                // Remember which engine reminders this display covers (kind and postponements are
                // needed again when the user answers).
                let entries: Vec<Entry> = shown
                    .ids
                    .iter()
                    .filter_map(|id| due.iter().find(|r| r.id == *id))
                    .map(|r| Entry { id: r.id, kind: r.kind, postponements: r.postponements })
                    .collect();
                // The mascot follows the FIRST kind of a merged reminder: the display is one bubble
                // with one animation, so the others cannot all be shown.
                let first_kind = entries.first().map(|e| e.kind);
                let insistent = shown.tone == Tone::Insistent;
                let mascot = match first_kind {
                    // Fullscreen or a call: no animation that grabs attention, whatever the kind.
                    _ if shown.bubble_only => "idle",
                    _ if insistent => "sad",
                    Some(kind) => mascot_for(kind),
                    None => "idle",
                };
                let offers_stretch = self.stretch_available && entries.iter().any(|e| e.kind == ReminderKind::Movement);
                self.displays += 1;
                // Not during a game or a call: the camera would add load for nothing urgent.
                let wants_drink_watch = !shown.bubble_only && entries.iter().any(|e| e.kind == ReminderKind::Hydration);
                let view = ReminderView {
                    id: self.displays,
                    text: shown.text,
                    mascot,
                    bubble_only: shown.bubble_only,
                    insistent,
                    offers_stretch,
                    postpone_minutes: self.postpone_minutes,
                    watch_drink: wants_drink_watch,
                    break_seconds: entries.iter().any(|e| e.kind == ReminderKind::Eyes).then_some(self.eyes_break_secs),
                };
                // The copy kept for later says "not watching" until the runtime confirms it.
                let saved = ReminderView { watch_drink: false, ..view.clone() };
                self.open = Some(Open { entries, bubble_only: shown.bubble_only, view: saved, wants_drink_watch });
                TickOutput { show: Some(view), hide: false, user_idle }
            }
            None => {
                // The scheduler may have dropped the open display by itself (the engine reset).
                let hide = had_open && !self.scheduler.is_open();
                if hide {
                    self.open = None;
                }
                TickOutput { show: None, hide, user_idle }
            }
        }
    }

    /// Applies the user's answer to every reminder of the open display, then closes it.
    /// `None` when nothing is open (a late or repeated click). `glass_ml` is what a done hydration adds.
    pub fn respond(&mut self, response: Response, glass_ml: u32, now: u64) -> Option<Answered> {
        self.respond_kinds(response, &ALL_KINDS, glass_ml, now)
    }

    /// Like `respond`, but tells the engine only about the entries of the open display whose kind
    /// is in `only`; the display is closed all the same. The other entries are not answered: they
    /// stay due in the engine and come back at the next tick as a new reminder. This is how a
    /// guided session answers only what it did (stretching answers movement, not the water).
    // `&[ReminderKind]` is a borrowed slice: a read-only view of a list that the caller keeps.
    pub fn respond_kinds(&mut self, response: Response, only: &[ReminderKind], glass_ml: u32, now: u64) -> Option<Answered> {
        let open = self.open.take()?;
        let mut logs = Vec::new();
        let mut repeated = false;
        for entry in open.entries.iter().filter(|e| only.contains(&e.kind)) {
            // `None`: the engine no longer knows this id (e.g. "Ho bevuto" already satisfied it): nothing to log.
            let Some(kind) = self.engine.respond(entry.id, response, now) else { continue };
            let (event, value) = match response {
                Response::Done => match kind {
                    ReminderKind::Eyes => (EventKind::EyeBreak, None),
                    ReminderKind::Hydration => (EventKind::Drink, Some(f64::from(glass_ml))),
                    ReminderKind::Movement => (EventKind::MovementBreak, None),
                    ReminderKind::Posture | ReminderKind::Distance => (EventKind::CameraReminderDone, None),
                },
                Response::Postpone => (EventKind::Postponed, None),
                Response::Ignore => (EventKind::Ignored, None),
            };
            if event == EventKind::Drink {
                self.last_drink = Some(now);
            }
            logs.push(LogEntry { kind: event, rule_id: Some(entry.id), value, label: label(kind) });
            repeated |= entry.postponements + 1 >= self.postponements_before_tone_change;
        }
        // Only after the engine has been told, so the next poll cannot see an answered reminder.
        self.scheduler.close();
        let mascot = match response {
            _ if open.bubble_only => "idle",
            Response::Done => "happy",
            Response::Postpone if repeated => "sad",
            Response::Postpone | Response::Ignore => "idle",
        };
        Some(Answered { logs, mascot })
    }

    /// Like `respond`, but only if the display `display` is the one open now. `None` for a stale
    /// answer (the reminder was replaced or withdrawn after the page showed it): the open one is untouched.
    pub fn respond_shown(&mut self, display: u64, response: Response, glass_ml: u32, now: u64) -> Option<Answered> {
        if !self.is_showing(display) {
            return None;
        }
        self.respond(response, glass_ml, now)
    }

    pub fn is_showing(&self, display: u64) -> bool {
        self.open.as_ref().is_some_and(|o| o.view.id == display)
    }

    /// The user drank without being asked ("Ho bevuto"): restarts the hydration interval and
    /// returns the row to log.
    pub fn drink(&mut self, glass_ml: u32, now: u64) -> LogEntry {
        // The camera must not count this same glass again a moment later.
        self.last_drink = Some(now);
        let dropped = self.engine.satisfy(ReminderKind::Hydration, now);
        if let (Some(id), Some(open)) = (dropped, self.open.as_mut()) {
            // The open display no longer owes an answer for hydration (so a later "Fatto" will not log a second drink).
            open.entries.retain(|e| e.id != id);
            // No water left to ask for: the page must not say "Ti guardo" again (a reload), and a
            // re-show after a strict break must not ask the camera to watch for a drink already counted.
            if !open.entries.iter().any(|e| e.kind == ReminderKind::Hydration) {
                open.wants_drink_watch = false;
                open.view.watch_drink = false;
            }
        }
        LogEntry { kind: EventKind::Drink, rule_id: dropped, value: Some(f64::from(glass_ml)), label: label(ReminderKind::Hydration) }
    }

    /// The camera saw the user drink: logged like "Ho bevuto" (label `hydration_seen`). If the open
    /// display asked only for water it is now answered, so it is closed: returns true, and the page
    /// hides the bubble. A merged display ("bevi e guarda lontano") stays open for the rest.
    /// `None` when the last counted drink is too recent: more sips of the same drink, counted already.
    pub fn drink_seen(&mut self, glass_ml: u32, now: u64) -> Option<(LogEntry, bool)> {
        if self.last_drink.is_some_and(|last| now.saturating_sub(last) < self.seen_drink_gap_secs) {
            return None;
        }
        let mut entry = self.drink(glass_ml, now);
        entry.label = "hydration_seen";
        let answered = self.open.as_ref().is_some_and(|o| o.entries.is_empty());
        if answered {
            self.withdraw();
        }
        Some((entry, answered))
    }

    /// A guided stretching session ran to its end: answers the open reminder "Fatto" (if it is
    /// still open) and always logs the session itself, even when the reminder was withdrawn meanwhile.
    pub fn complete_stretch(&mut self, glass_ml: u32, now: u64) -> Answered {
        // Only the movement part: water or eyes merged into the same bubble were not done by stretching.
        let mut logs = self.respond_kinds(Response::Done, &[ReminderKind::Movement], glass_ml, now).map(|a| a.logs).unwrap_or_default();
        logs.push(LogEntry { kind: EventKind::StretchSession, rule_id: None, value: None, label: "stretch" });
        Answered { logs, mascot: "happy" }
    }

    /// A stretching session shown with reminder `display` ran to its end. The session is always
    /// logged; the reminder is answered "Fatto" only if it is still the open one.
    pub fn complete_stretch_shown(&mut self, display: u64, glass_ml: u32, now: u64) -> Answered {
        if self.is_showing(display) {
            return self.complete_stretch(glass_ml, now);
        }
        Answered { logs: vec![LogEntry { kind: EventKind::StretchSession, rule_id: None, value: None, label: "stretch" }], mascot: "happy" }
    }

    /// A guided eye break shown with reminder `display` ran to its end: answers only the eyes part
    /// of that reminder "Fatto". `None` if `display` is not the open one (replaced or withdrawn).
    pub fn complete_eye_break_shown(&mut self, display: u64, glass_ml: u32, now: u64) -> Option<Answered> {
        if !self.is_showing(display) {
            return None;
        }
        self.respond_kinds(Response::Done, &[ReminderKind::Eyes], glass_ml, now)
    }

    /// A decision from the camera. Presence goes into the activity check; posture and distance
    /// either raise their reminder (the normal engine and scheduler decide when it shows) or, when the
    /// measure is fine again, withdraw a waiting one. Returns the rows to log: numbers only.
    /// `continuous`: the camera looks all the time ("Sempre attiva"), so a bad posture or a short distance must last
    /// before it counts; otherwise ("Ogni tanto") each rare decision counts by itself.
    pub fn camera_report(&mut self, report: CameraReport, continuous: bool, now: u64) -> Vec<LogEntry> {
        self.presence.record(now, report.present);
        // The distance in cm moves a little on every report, so "changed" looks at the decisions only;
        // and "could not tell" (`None`) is no news, so it changes nothing either.
        let changed = |last: &CameraReport| {
            last.present != report.present
                || report.posture_bad.is_some_and(|bad| last.posture_bad != Some(bad))
                || report.too_close.is_some_and(|close| last.too_close != Some(close))
        };
        let log_it = self.last_logged.is_none_or(|(at, last)| changed(&last) || now.saturating_sub(at) >= CAMERA_LOG_GAP_SECS);
        if log_it {
            // Remember the last *known* posture and distance, so a later "could not tell" is compared with them.
            let last = self.last_logged.map(|(_, r)| r);
            let known = CameraReport {
                posture_bad: report.posture_bad.or(last.and_then(|r| r.posture_bad)),
                too_close: report.too_close.or(last.and_then(|r| r.too_close)),
                ..report
            };
            self.last_logged = Some((now, known));
        }
        // `u8::from(bool)` is 0 or 1, and `f64::from` widens that to the number the event log stores.
        let entry = |kind, value: f64, label| LogEntry { kind, rule_id: None, value: Some(value), label };
        let mut logs = vec![entry(EventKind::Presence, f64::from(u8::from(report.present)), "presence")];
        // Nobody there: posture and distance numbers mean nothing.
        if report.present {
            if let Some(bad) = report.posture_bad {
                logs.push(entry(EventKind::Posture, f64::from(u8::from(bad)), "posture"));
                // `None` (too early to say either way) changes nothing.
                if let Some(lasting) = self.posture.verdict(bad, continuous, now) {
                    self.apply(ReminderKind::Posture, lasting, now);
                }
            }
            if let Some(close) = report.too_close {
                if let Some(cm) = report.distance_cm {
                    logs.push(entry(EventKind::Distance, cm, "distance"));
                }
                // `None` (too early to say either way) changes nothing.
                if let Some(lasting) = self.distance.verdict(close, continuous, now) {
                    self.apply(ReminderKind::Distance, lasting, now);
                }
            }
        } else {
            // The chair is empty: whatever posture or distance was building up is over.
            self.posture.clear();
            self.distance.clear();
        }
        if log_it { logs } else { Vec::new() }
    }

    /// Raises the reminder of `kind` when its reason holds, withdraws a waiting one when it does not.
    fn apply(&mut self, kind: ReminderKind, reason: bool, now: u64) {
        if reason {
            self.engine.raise(kind, now);
        } else {
            self.engine.resolve(kind);
        }
    }

    /// Withdraws the open display without an answer. True if there was one.
    pub fn withdraw(&mut self) -> bool {
        self.scheduler.close();
        self.open.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60;

    fn guidelines() -> Guidelines {
        Guidelines::from_toml(include_str!("../../resources/guidelines.toml")).expect("bundled guidelines must be valid")
    }
    fn core() -> Core {
        Core::new(&guidelines(), IntervalOverrides::default(), 0)
    }
    fn desk() -> ActivitySnapshot {
        ActivitySnapshot::neutral()
    }
    fn away(seconds: u64) -> ActivitySnapshot {
        ActivitySnapshot { idle_seconds: seconds, ..desk() }
    }
    fn game() -> ActivitySnapshot {
        ActivitySnapshot { is_fullscreen: true, ..desk() }
    }
    fn eyes() -> u64 {
        u64::from(guidelines().rules.eyes.interval_minutes.default) * MIN
    }
    fn water() -> u64 {
        u64::from(guidelines().rules.hydration.interval_minutes.default) * MIN
    }
    fn walk() -> u64 {
        u64::from(guidelines().rules.movement.interval_minutes.default) * MIN
    }
    fn postpone() -> u64 {
        u64::from(guidelines().general.postpone_minutes) * MIN
    }
    const GLASS: u32 = 250;

    fn report(present: bool, posture_bad: Option<bool>, too_close: Option<bool>, distance_cm: Option<f64>) -> CameraReport {
        CameraReport { present, posture_bad, too_close, distance_cm }
    }
    fn cooldown() -> u64 {
        u64::from(guidelines().camera.reminder_cooldown_minutes.default) * MIN
    }

    #[test]
    fn a_bad_posture_report_becomes_a_normal_reminder_through_the_scheduler() {
        let mut c = core();
        let logs = c.camera_report(report(true, Some(true), None, None), false, 100);
        assert!(logs.iter().any(|l| l.kind == EventKind::Posture && l.value == Some(1.0)));
        assert!(logs.iter().any(|l| l.kind == EventKind::Presence && l.value == Some(1.0)));
        let view = c.tick(105, &desk(), false).show.expect("posture is due");
        assert_eq!(view.text, guidelines().texts.posture.normal);
        assert_eq!(view.mascot, "stretch");
        assert!(!view.offers_stretch, "only movement reminders offer the guided session");
        assert_eq!(view.break_seconds, None, "posture alone offers no eye countdown");
    }

    #[test]
    fn too_close_raises_the_distance_reminder_and_logs_the_distance_as_a_number() {
        let mut c = core();
        let logs = c.camera_report(report(true, None, Some(true), Some(38.0)), false, 100);
        let distance = logs.iter().find(|l| l.kind == EventKind::Distance).expect("distance logged");
        assert_eq!(distance.value, Some(38.0));
        let view = c.tick(105, &desk(), false).show.expect("distance is due");
        assert_eq!(view.text, guidelines().texts.distance.normal);
        assert_eq!(view.mascot, "look_far");
    }

    #[test]
    fn a_fine_report_raises_nothing_and_withdraws_a_waiting_reminder() {
        let mut c = core();
        // Fullscreen keeps the raised reminder waiting; the user then sits up before it is ever shown.
        c.camera_report(report(true, Some(true), None, None), false, 100);
        assert!(c.tick(105, &game(), false).show.is_none());
        let logs = c.camera_report(report(true, Some(false), Some(false), Some(62.0)), false, 110);
        assert!(logs.iter().any(|l| l.kind == EventKind::Posture && l.value == Some(0.0)));
        assert!(c.tick(115, &desk(), false).show.is_none(), "the reason is gone: nothing is shown");
    }

    #[test]
    fn a_report_that_could_not_tell_raises_and_logs_nothing_about_that_measure() {
        let mut c = core();
        let logs = c.camera_report(report(true, None, None, None), false, 100);
        assert_eq!(logs.iter().map(|l| l.kind).collect::<Vec<_>>(), vec![EventKind::Presence]);
        assert!(c.tick(105, &desk(), false).show.is_none());
    }

    #[test]
    fn nobody_in_front_of_the_camera_raises_no_posture_or_distance_reminder() {
        let mut c = core();
        let logs = c.camera_report(report(false, Some(true), Some(true), Some(10.0)), false, 100);
        assert_eq!(logs.len(), 1);
        assert_eq!((logs[0].kind, logs[0].value), (EventKind::Presence, Some(0.0)));
        assert!(c.tick(105, &desk(), false).show.is_none());
    }

    #[test]
    fn camera_reminders_respect_fullscreen_and_pause() {
        let mut c = core();
        c.camera_report(report(true, Some(true), None, None), false, 100);
        assert!(c.tick(105, &game(), false).show.is_none(), "waits during fullscreen");
        let bubble = c.tick(105 + u64::from(guidelines().general.max_defer_minutes) * MIN, &game(), false).show.expect("shown at the longest wait");
        assert!(bubble.bubble_only && bubble.mascot == "idle");

        let mut paused = core();
        paused.camera_report(report(true, Some(true), None, None), false, 100);
        assert!(paused.tick(105, &desk(), true).show.is_none(), "nothing while paused");
        assert!(paused.tick(110, &desk(), false).show.is_none(), "and nothing waiting when the user resumes");
    }

    #[test]
    fn answering_a_camera_reminder_done_logs_it_and_starts_the_cooldown() {
        let mut c = core();
        c.camera_report(report(true, Some(true), None, None), false, 100);
        c.tick(105, &desk(), false).show.unwrap();
        let answered = c.respond(Response::Done, GLASS, 110).unwrap();
        assert_eq!(answered.mascot, "happy");
        assert_eq!((answered.logs[0].kind, answered.logs[0].label), (EventKind::CameraReminderDone, "posture"));
        // Still slouching right after: no new reminder inside the cooldown.
        c.camera_report(report(true, Some(true), None, None), false, 120);
        assert!(c.tick(125, &desk(), false).show.is_none());
        c.camera_report(report(true, Some(true), None, None), false, 110 + cooldown());
        assert!(c.tick(115 + cooldown(), &desk(), false).show.is_some());
    }

    #[test]
    fn a_camera_reminder_merges_with_a_timer_one_into_a_single_bubble() {
        let mut c = core();
        c.camera_report(report(true, Some(true), None, None), false, eyes() - 5);
        let view = c.tick(eyes(), &desk(), false).show.expect("eyes and posture together");
        assert!(view.text.to_lowercase().contains("lontano") && view.text.to_lowercase().contains("raddrizza"), "{}", view.text);
    }

    #[test]
    fn a_fresh_presence_keeps_a_reading_user_from_resetting_the_counters() {
        let mut c = core();
        let reset = u64::from(guidelines().general.reset_after_idle_minutes) * MIN;
        c.camera_report(report(true, None, None, None), false, eyes() - 20);
        // Ten minutes without touching anything, but the camera saw someone: not away, not "idle".
        assert!(!c.tick(eyes() - 10, &away(2 * reset), false).user_idle);
        assert!(c.tick(eyes(), &away(2 * reset), false).show.is_some(), "the eye reminder was not reset away");
    }

    /// A movement reminder open at the half hour, with the stretching sequence as the thing it offers.
    fn open_movement_reminder() -> Core {
        let mut c = movement_core(true);
        assert!(c.tick(30 * MIN, &desk(), false).show.is_some());
        c
    }

    #[test]
    fn a_guided_session_keeps_an_idle_user_from_resetting_the_engine() {
        let mut c = open_movement_reminder();
        c.hold_presence(30 * MIN + 200);
        // Standing still for 400 s would normally mean "away" (reset after 300 s): not during a session.
        let out = c.tick(30 * MIN + 5, &away(400), false);
        assert!(!out.hide, "the open reminder is not withdrawn");
        assert!(!out.user_idle, "the user is not counted as away");
        assert!(c.ui_state().reminder.is_some());
    }

    #[test]
    fn a_hold_expires_by_itself() {
        let mut c = open_movement_reminder();
        c.hold_presence(30 * MIN + 200);
        assert!(!c.tick(30 * MIN + 199, &away(400), false).hide, "still held one second before the end");
        // No `release_presence` ever arrives (the page reloaded mid-session): the same tick now resets.
        let out = c.tick(30 * MIN + 200, &away(400), false);
        assert!(out.hide && out.user_idle, "the hold ran out on its own");
    }

    #[test]
    fn a_hold_beats_an_empty_chair() {
        let mut c = open_movement_reminder();
        c.hold_presence(30 * MIN + 200);
        // During the stretching the camera may well see nobody (the user is standing): that is not "away".
        c.camera_report(report(false, None, None, None), false, 30 * MIN + 1);
        let out = c.tick(30 * MIN + 5, &away(60), false);
        assert!(!out.hide && !out.user_idle);
    }

    #[test]
    fn releasing_a_hold_gives_the_input_back_at_once() {
        let mut c = open_movement_reminder();
        c.hold_presence(30 * MIN + 200);
        c.release_presence();
        let out = c.tick(30 * MIN + 5, &away(400), false);
        assert!(out.hide && out.user_idle);
    }

    #[test]
    fn the_hold_lasts_the_session_plus_a_margin_but_never_more_than_the_maximum() {
        assert_eq!(guided_hold_until(1000, 120), 1000 + 120 + GUIDED_MARGIN_SECS);
        assert_eq!(guided_hold_until(1000, 10 * 60 * 60), 1000 + GUIDED_MAX_SECS);
    }

    #[test]
    fn an_empty_chair_and_a_pause_in_input_restart_the_counters() {
        let mut c = core();
        c.camera_report(report(false, None, None, None), false, eyes() - 100);
        let out = c.tick(eyes(), &away(60), false);
        assert!(out.user_idle && out.show.is_none(), "camera says nobody is there: counted as away");
    }

    #[test]
    fn an_unchanged_camera_result_is_logged_at_most_every_few_minutes_but_a_change_at_once() {
        let mut c = core();
        let fine = report(true, Some(false), Some(false), Some(60.0));
        assert!(!c.camera_report(fine, false, 100).is_empty());
        let jitter = report(true, Some(false), Some(false), Some(61.0));
        assert!(c.camera_report(jitter, false, 102).is_empty(), "same decisions, only the cm moved");
        assert!(c.camera_report(jitter, false, 100 + CAMERA_LOG_GAP_SECS - 1).is_empty());
        assert!(!c.camera_report(jitter, false, 100 + CAMERA_LOG_GAP_SECS).is_empty(), "after the gap it is logged again");
        let slouch = report(true, Some(true), Some(false), Some(61.0));
        assert!(!c.camera_report(slouch, false, 100 + CAMERA_LOG_GAP_SECS + 1).is_empty(), "a changed decision is logged at once");
    }

    #[test]
    fn could_not_tell_is_not_a_change_but_going_back_to_a_known_value_is_compared_with_the_last_known() {
        let mut c = core();
        assert!(!c.camera_report(report(true, Some(false), Some(false), Some(60.0)), false, 100).is_empty());
        assert!(c.camera_report(report(true, None, None, None), false, 102).is_empty(), "nothing new");
        assert!(c.camera_report(report(true, Some(false), Some(false), Some(60.0)), false, 104).is_empty(), "same as the last known");
        assert!(c.camera_report(report(true, None, Some(false), None), false, 106).is_empty());
        assert!(!c.camera_report(report(true, Some(true), None, None), false, 108).is_empty(), "posture changed");
        assert!(!c.camera_report(report(false, None, None, None), false, 110).is_empty(), "presence changed");
    }

    #[test]
    fn a_skipped_log_still_raises_the_reminder() {
        let mut c = core();
        c.camera_report(report(true, Some(false), None, None), false, 100);
        c.camera_report(report(true, Some(true), None, None), false, 102);
        assert!(c.tick(105, &desk(), false).show.is_some());
    }

    #[test]
    fn nothing_shows_before_an_interval_has_passed() {
        let mut c = core();
        assert!(c.tick(0, &desk(), false).show.is_none());
        assert!(c.tick(eyes() - 1, &desk(), false).show.is_none());
    }

    #[test]
    fn the_eyes_reminder_looks_far_with_the_text_from_the_file() {
        let mut c = core();
        let out = c.tick(eyes(), &desk(), false);
        let view = out.show.expect("eyes are due");
        assert_eq!(view.mascot, "look_far");
        assert_eq!(view.text, guidelines().texts.eyes.normal);
        assert!(!view.bubble_only && !view.insistent);
        assert_eq!(view.postpone_minutes, guidelines().general.postpone_minutes);
        assert_eq!(view.break_seconds, Some(guidelines().rules.eyes.break_seconds.default), "eyes offer the guided countdown");
    }

    #[test]
    fn hydration_drinks_and_movement_stretches() {
        // Overrides (inside the allowed ranges) space the three rules apart so each is due alone.
        let hydration_first = IntervalOverrides { eyes_minutes: Some(60), hydration_minutes: Some(30), movement_minutes: Some(60) };
        let movement_first = IntervalOverrides { eyes_minutes: Some(60), hydration_minutes: Some(120), movement_minutes: Some(30) };
        for (overrides, expected) in [(hydration_first, "drink"), (movement_first, "stretch")] {
            let mut c = Core::new(&guidelines(), overrides, 0);
            let view = c.tick(30 * MIN, &desk(), false).show.expect("one rule is due");
            assert_eq!(view.mascot, expected);
        }
    }

    #[test]
    fn merged_reminders_use_the_mascot_of_the_first_kind() {
        let mut c = core();
        // Skip the ticks in between: eyes, water and walk are all due on the first tick at `walk`.
        let view = c.tick(walk(), &desk(), false).show.expect("all due");
        assert_eq!(view.mascot, "look_far", "eyes is the first kind of the merge");
        assert!(view.text.contains("lontano") && view.text.to_lowercase().contains("bevi"));
    }

    #[test]
    fn nothing_fires_while_paused_and_nothing_is_waiting_on_resume() {
        let mut c = core();
        let mut now = 0;
        while now <= 3 * 60 * MIN {
            let out = c.tick(now, &desk(), true);
            assert!(out.show.is_none(), "reminder while paused at t={now}");
            now += 5;
        }
        // Resumed: counters restarted at the last paused tick, so nothing is due yet.
        assert!(c.tick(now, &desk(), false).show.is_none());
        assert!(c.tick(now + eyes() - 10, &desk(), false).show.is_none());
        assert!(c.tick(now + eyes(), &desk(), false).show.is_some());
    }

    #[test]
    fn pausing_withdraws_an_open_reminder_and_frees_the_scheduler() {
        let mut c = core();
        assert!(c.tick(eyes(), &desk(), false).show.is_some());
        let out = c.tick(eyes() + 5, &desk(), true);
        assert!(out.hide && out.show.is_none());
        // A later reminder is not blocked by the withdrawn one.
        let later = eyes() + 5 + eyes();
        assert!(c.tick(later - 5, &desk(), false).show.is_none());
        assert!(c.tick(later, &desk(), false).show.is_some());
        // Nothing to answer any more once withdrawn and replaced? The new one is answerable.
        assert!(c.respond(Response::Done, GLASS, later).is_some());
    }

    #[test]
    fn done_logs_the_break_makes_the_mascot_happy_and_restarts_the_interval() {
        let mut c = core();
        let id_view = c.tick(eyes(), &desk(), false).show.unwrap();
        assert_eq!(id_view.mascot, "look_far");
        let answered = c.respond(Response::Done, GLASS, eyes() + 3).expect("something was open");
        assert_eq!(answered.mascot, "happy");
        assert_eq!(answered.logs.len(), 1);
        assert_eq!(answered.logs[0].kind, EventKind::EyeBreak);
        assert_eq!((answered.logs[0].label, answered.logs[0].value), ("eyes", None));
        assert!(answered.logs[0].rule_id.is_some());
        assert!(c.tick(eyes() + 10, &desk(), false).show.is_none());
        assert!(c.tick(eyes() + 3 + eyes(), &desk(), false).show.is_some());
    }

    #[test]
    fn a_done_hydration_reminder_logs_a_drink_of_one_glass() {
        let mut c = core();
        c.tick(water(), &desk(), false); // eyes (and water) due: merged
        let answered = c.respond(Response::Done, 300, water() + 1).unwrap();
        let drink = answered.logs.iter().find(|l| l.kind == EventKind::Drink).expect("a drink is logged");
        assert_eq!(drink.value, Some(300.0));
        assert_eq!(drink.label, "hydration");
        assert!(answered.logs.iter().any(|l| l.kind == EventKind::EyeBreak), "every merged id is answered");
    }

    #[test]
    fn ignore_logs_ignored_and_the_mascot_goes_back_to_idle() {
        let mut c = core();
        c.tick(eyes(), &desk(), false);
        let answered = c.respond(Response::Ignore, GLASS, eyes() + 1).unwrap();
        assert_eq!(answered.mascot, "idle");
        assert_eq!(answered.logs[0].kind, EventKind::Ignored);
        assert!(c.tick(eyes() + 2, &desk(), false).show.is_none());
    }

    #[test]
    fn postponing_brings_the_reminder_back_and_the_third_time_it_turns_sad_and_insistent() {
        let g = guidelines();
        let limit = g.general.postponements_before_tone_change;
        let mut c = core();
        let mut now = eyes();
        c.tick(now, &desk(), false).show.expect("first time");
        for n in 1..=limit {
            let answered = c.respond(Response::Postpone, GLASS, now).expect("open");
            assert_eq!(answered.logs[0].kind, EventKind::Postponed);
            assert_eq!(answered.mascot, if n >= limit { "sad" } else { "idle" }, "after postponement {n}");
            // Hidden for the postpone time, then back.
            assert!(c.tick(now + postpone() - 1, &desk(), false).show.is_none());
            now += postpone();
            let again = c.tick(now, &desk(), false).show.expect("comes back");
            assert_eq!(again.insistent, n >= limit);
            if n >= limit {
                assert_eq!(again.mascot, "sad");
                assert_eq!(again.text, g.texts.eyes.insistent);
            } else {
                assert_eq!(again.mascot, "look_far");
            }
        }
    }

    #[test]
    fn answering_with_nothing_open_does_nothing() {
        let mut c = core();
        assert!(c.respond(Response::Done, GLASS, 5).is_none());
        c.tick(eyes(), &desk(), false);
        assert!(c.respond(Response::Done, GLASS, eyes()).is_some());
        assert!(c.respond(Response::Done, GLASS, eyes()).is_none(), "a second click on the same reminder is a no-op");
    }

    #[test]
    fn a_reminder_during_fullscreen_is_held_then_shown_as_a_quiet_bubble() {
        let g = guidelines();
        let defer = u64::from(g.general.max_defer_minutes) * MIN;
        let mut c = core();
        let mut now = eyes();
        while now < eyes() + defer {
            assert!(c.tick(now, &game(), false).show.is_none(), "interrupted a game at t={now}");
            now += 5;
        }
        let view = c.tick(now, &game(), false).show.expect("shown at the maximum defer");
        assert!(view.bubble_only);
        assert_eq!(view.mascot, "idle", "no attention-grabbing animation over a game");
        let answered = c.respond(Response::Done, GLASS, now).unwrap();
        assert_eq!(answered.mascot, "idle", "no celebration over a game either");
    }

    #[test]
    fn a_long_idle_resets_the_engine_and_the_open_bubble_is_withdrawn_not_stuck() {
        let mut c = core();
        assert!(c.tick(eyes(), &desk(), false).show.is_some());
        let out = c.tick(eyes() + 5, &away(10 * MIN), false);
        assert!(out.hide && out.user_idle);
        assert!(c.respond(Response::Done, GLASS, eyes() + 6).is_none());
        // Back at the desk: a full interval later the next reminder shows normally.
        let back = eyes() + 10;
        assert!(c.tick(back, &desk(), false).show.is_none());
        assert!(c.tick(back + eyes(), &desk(), false).show.is_some());
    }

    #[test]
    fn user_idle_is_reported_only_past_the_reset_time() {
        let mut c = core();
        let reset = u64::from(guidelines().general.reset_after_idle_minutes) * MIN;
        assert!(!c.tick(1, &away(reset - 1), false).user_idle);
        assert!(c.tick(2, &away(reset), false).user_idle);
        assert!(!c.tick(3, &desk(), false).user_idle);
    }

    #[test]
    fn the_ui_can_ask_for_its_state_after_missing_an_event() {
        // The page may load after the loop already emitted (start-up takes seconds): it asks instead.
        let mut c = core();
        assert_eq!(c.ui_state(), UiState { user_idle: false, reminder: None });
        let shown = c.tick(eyes(), &desk(), false).show.unwrap();
        assert_eq!(c.ui_state().reminder, Some(shown));
        c.respond(Response::Done, GLASS, eyes() + 1);
        assert_eq!(c.ui_state().reminder, None);
        c.tick(eyes() + 5, &away(10 * MIN), false);
        assert!(c.ui_state().user_idle);
    }

    #[test]
    fn drinking_logs_a_glass_and_restarts_the_hydration_interval() {
        let mut c = core();
        let entry = c.drink(GLASS, water() - 5);
        assert_eq!((entry.kind, entry.value, entry.label), (EventKind::Drink, Some(250.0), "hydration"));
        // Eyes fall due at `water` but hydration does not.
        let view = c.tick(water(), &desk(), false).show.expect("eyes are due");
        assert!(!view.text.to_lowercase().contains("sorso"), "no water reminder right after a drink: {}", view.text);
    }

    #[test]
    fn a_water_reminder_asks_the_camera_to_watch_and_a_seen_drink_closes_it() {
        // Water every 30 min: at 20 eyes alone, at 30 water alone.
        let mut c = Core::new(&guidelines(), IntervalOverrides { hydration_minutes: Some(30), ..IntervalOverrides::default() }, 0);
        let eyes_view = c.tick(eyes(), &desk(), false).show.expect("eyes due");
        assert!(!eyes_view.watch_drink, "an eyes-only reminder watches for nothing");
        c.respond(Response::Done, GLASS, eyes() + 1);
        let at = 30 * MIN;
        let view = c.tick(at, &desk(), false).show.expect("water due");
        assert!(view.watch_drink, "{}", view.text);
        let (entry, closed) = c.drink_seen(GLASS, at + 10).expect("the first seen drink counts");
        assert_eq!((entry.kind, entry.value, entry.label), (EventKind::Drink, Some(250.0), "hydration_seen"));
        assert!(closed, "the reminder asked only for water");
        assert!(c.ui_state().reminder.is_none());
    }

    #[test]
    fn the_saved_view_says_watching_only_after_the_runtime_confirms_it() {
        let mut c = Core::new(&guidelines(), IntervalOverrides { hydration_minutes: Some(30), ..IntervalOverrides::default() }, 0);
        c.tick(eyes(), &desk(), false);
        c.respond(Response::Done, GLASS, eyes() + 1);
        let show = c.tick(30 * MIN, &desk(), false).show.expect("water due");
        assert!(show.watch_drink, "the core wishes for the watch");
        assert!(!c.ui_state().reminder.unwrap().watch_drink, "nothing is watching yet");
        c.confirm_drink_watch(show.id + 1, true);
        assert!(!c.ui_state().reminder.unwrap().watch_drink, "a wrong id changes nothing");
        c.confirm_drink_watch(show.id, true);
        assert!(c.ui_state().reminder.unwrap().watch_drink);
    }

    #[test]
    fn reshow_carries_the_wish_again() {
        let mut c = Core::new(&guidelines(), IntervalOverrides { hydration_minutes: Some(30), ..IntervalOverrides::default() }, 0);
        c.tick(eyes(), &desk(), false);
        c.respond(Response::Done, GLASS, eyes() + 1);
        let show = c.tick(30 * MIN, &desk(), false).show.expect("water due");
        c.confirm_drink_watch(show.id, false);
        assert!(!c.ui_state().reminder.unwrap().watch_drink);
        assert!(c.reshow().expect("a reminder is open").watch_drink, "the wish is back for whoever shows it again");
    }

    #[test]
    fn a_drink_seen_with_no_reminder_open_counts_and_restarts_the_water_interval() {
        let mut c = core();
        let (entry, closed) = c.drink_seen(100, water() - 5).expect("counts");
        assert_eq!((entry.value, entry.label), (Some(100.0), "hydration_seen"));
        assert!(!closed, "nothing was open");
        let view = c.tick(water(), &desk(), false).show.expect("eyes are due");
        assert!(!view.text.to_lowercase().contains("sorso"), "no water reminder right after a seen drink: {}", view.text);
    }

    #[test]
    fn more_sips_of_the_same_drink_are_not_counted_again() {
        let gap = u64::from(guidelines().rules.hydration.seen_drink_gap_seconds);
        let mut c = core();
        assert!(c.drink_seen(100, 1000).is_some());
        assert!(c.drink_seen(100, 1010).is_none(), "ten seconds later: the same drink");
        assert!(c.drink_seen(100, 1000 + gap - 1).is_none());
        assert!(c.drink_seen(100, 1000 + gap).is_some(), "after the gap it is a new drink");
    }

    #[test]
    fn a_seen_drink_leaves_a_merged_reminder_open_for_the_rest() {
        let mut c = core();
        let view = c.tick(water(), &desk(), false).show.expect("eyes + water merged");
        assert!(view.watch_drink);
        let (_, closed) = c.drink_seen(GLASS, water() + 1).unwrap();
        assert!(!closed);
        let answered = c.respond(Response::Done, GLASS, water() + 2).unwrap();
        assert!(answered.logs.iter().all(|l| l.kind != EventKind::Drink), "the drink was already logged");
    }

    #[test]
    fn a_drink_during_an_open_hydration_reminder_is_not_logged_twice_by_fatto() {
        let mut c = core();
        c.tick(water(), &desk(), false); // eyes + water merged
        c.drink(GLASS, water() + 1);
        let answered = c.respond(Response::Done, GLASS, water() + 2).unwrap();
        assert!(answered.logs.iter().all(|l| l.kind != EventKind::Drink), "the drink was already logged");
        assert!(answered.logs.iter().any(|l| l.kind == EventKind::EyeBreak));
    }

    #[test]
    fn withdrawing_by_hand_closes_the_display_at_once_and_it_comes_back_if_still_due() {
        // The pause toggle withdraws immediately; a pause and resume inside one tick must not
        // leave the scheduler open with nothing on the page.
        let mut c = core();
        assert!(c.tick(eyes(), &desk(), false).show.is_some());
        assert!(c.withdraw());
        assert!(c.ui_state().reminder.is_none());
        assert!(!c.scheduler.is_open());
        assert!(!c.withdraw(), "nothing left to withdraw");
        // Resumed before any paused tick: the reminder is still due, so it is offered again.
        assert!(c.tick(eyes() + 5, &desk(), false).show.is_some());
    }

    #[test]
    fn answering_closes_the_scheduler_without_waiting_for_another_tick() {
        let mut c = core();
        assert!(c.tick(eyes(), &desk(), false).show.is_some());
        assert!(c.scheduler.is_open());
        assert!(c.respond(Response::Ignore, GLASS, eyes()).is_some());
        assert!(!c.scheduler.is_open());
    }

    fn movement_core(stretch_available: bool) -> Core {
        let overrides = IntervalOverrides { eyes_minutes: Some(60), hydration_minutes: Some(120), movement_minutes: Some(30) };
        let mut c = Core::new(&guidelines(), overrides, 0);
        c.set_stretch_available(stretch_available);
        c
    }

    #[test]
    fn only_a_movement_reminder_offers_guided_stretching_and_only_if_exercises_loaded() {
        let view = movement_core(true).tick(30 * MIN, &desk(), false).show.expect("movement is due");
        assert!(view.offers_stretch);
        let view = movement_core(false).tick(30 * MIN, &desk(), false).show.expect("movement is due");
        assert!(!view.offers_stretch, "no exercises, no offer");
        let view = core().tick(eyes(), &desk(), false).show.expect("eyes are due");
        assert!(!view.offers_stretch);
    }

    #[test]
    fn a_finished_stretch_session_answers_done_and_logs_the_session() {
        let mut c = movement_core(true);
        assert!(c.tick(30 * MIN, &desk(), false).show.is_some());
        let answered = c.complete_stretch(GLASS, 30 * MIN + 80);
        let kinds: Vec<EventKind> = answered.logs.iter().map(|l| l.kind).collect();
        assert_eq!(kinds, [EventKind::MovementBreak, EventKind::StretchSession]);
        assert_eq!(answered.mascot, "happy");
        assert!(!c.scheduler.is_open() && c.ui_state().reminder.is_none());
    }

    #[test]
    fn a_stretch_session_finished_after_the_reminder_was_withdrawn_still_counts() {
        let mut c = movement_core(true);
        assert!(c.tick(30 * MIN, &desk(), false).show.is_some());
        assert!(c.withdraw());
        let answered = c.complete_stretch(GLASS, 30 * MIN + 80);
        let kinds: Vec<EventKind> = answered.logs.iter().map(|l| l.kind).collect();
        assert_eq!(kinds, [EventKind::StretchSession]);
        assert_eq!(answered.mascot, "happy");
    }

    #[test]
    fn an_answer_for_a_replaced_reminder_is_ignored_and_the_new_one_stays_open() {
        let mut c = core();
        let first = c.tick(eyes(), &desk(), false).show.expect("first reminder");
        // The first one is withdrawn (pause) and a later one is shown; the click on the first arrives late.
        assert!(c.withdraw());
        // Withdrawn without an answer, the reminder is still due: the next tick shows it again as a new display.
        let later = eyes() + 5;
        let second = c.tick(later, &desk(), false).show.expect("second reminder");
        assert_ne!(first.id, second.id, "every display has its own token");
        assert!(c.respond_shown(first.id, Response::Done, GLASS, later + 1).is_none(), "stale answer");
        assert_eq!(c.ui_state().reminder, Some(second.clone()), "the new reminder is still open");
        assert!(c.respond_shown(second.id, Response::Done, GLASS, later + 2).is_some());
    }

    /// Water and movement due together at 30 minutes (eyes are not due before 60), so one merged bubble covers both.
    fn water_and_movement_core() -> Core {
        let overrides = IntervalOverrides { eyes_minutes: Some(60), hydration_minutes: Some(30), movement_minutes: Some(30) };
        let mut c = Core::new(&guidelines(), overrides, 0);
        c.set_stretch_available(true);
        c
    }

    #[test]
    fn a_counted_drink_clears_the_watching_note_of_a_merged_reminder_that_stays_open() {
        let mut c = water_and_movement_core();
        let view = c.tick(30 * MIN, &desk(), false).show.expect("water + movement merged");
        assert!(view.watch_drink);
        c.confirm_drink_watch(view.id, true);
        assert!(c.ui_state().reminder.unwrap().watch_drink);
        c.drink(GLASS, 30 * MIN + 5);
        let open = c.ui_state().reminder.expect("the movement part keeps the display open");
        assert!(!open.watch_drink, "the water is counted: a reloaded page must not say 'Ti guardo'");
        assert!(!c.reshow().expect("still open").watch_drink, "an emergency exit must not ask for a watch for a counted drink");
    }

    #[test]
    fn a_drink_changes_nothing_on_a_display_that_has_no_water() {
        // Movement due at 30, water only at 120: the display holds movement alone.
        let overrides = IntervalOverrides { eyes_minutes: Some(60), hydration_minutes: Some(120), movement_minutes: Some(30) };
        let mut c = Core::new(&guidelines(), overrides, 0);
        c.set_stretch_available(true);
        let view = c.tick(30 * MIN, &desk(), false).show.expect("movement due");
        assert!(!view.watch_drink);
        let before = c.ui_state().reminder;
        c.drink(GLASS, 30 * MIN + 5);
        assert_eq!(c.ui_state().reminder, before, "the open display is untouched");
        assert!(!c.reshow().unwrap().watch_drink);
    }

    #[test]
    fn a_finished_stretch_session_leaves_the_water_of_a_merged_reminder_still_due() {
        let mut c = water_and_movement_core();
        assert!(c.tick(30 * MIN, &desk(), false).show.is_some(), "water + movement merged");
        let answered = c.complete_stretch(GLASS, 30 * MIN + 80);
        let kinds: Vec<EventKind> = answered.logs.iter().map(|l| l.kind).collect();
        assert!(kinds.contains(&EventKind::MovementBreak) && kinds.contains(&EventKind::StretchSession));
        assert!(!kinds.contains(&EventKind::Drink), "no water was drunk during the stretching");
        // The rest of the merged reminder comes back at the next tick, as water alone (decision D2).
        let again = c.tick(30 * MIN + 85, &desk(), false).show.expect("the water is still due");
        assert_eq!(again.text, guidelines().texts.hydration.normal);
    }

    #[test]
    fn a_finished_eye_break_answers_only_the_eyes() {
        // Eyes are due from 20 minutes, water from 30: at 30 they merge and movement (60) is not due.
        let overrides = IntervalOverrides { eyes_minutes: None, hydration_minutes: Some(30), movement_minutes: Some(60) };
        let mut c = Core::new(&guidelines(), overrides, 0);
        let view = c.tick(30 * MIN, &desk(), false).show.expect("eyes + water merged");
        assert!(view.break_seconds.is_some() && view.watch_drink, "the bubble covers both");
        let answered = c.complete_eye_break_shown(view.id, GLASS, 30 * MIN + 30).expect("still the open reminder");
        let kinds: Vec<EventKind> = answered.logs.iter().map(|l| l.kind).collect();
        assert_eq!(kinds, [EventKind::EyeBreak]);
        assert_eq!(answered.mascot, "happy");
        let again = c.tick(30 * MIN + 35, &desk(), false).show.expect("the water is still due");
        assert_eq!(again.text, guidelines().texts.hydration.normal);
    }

    #[test]
    fn an_eye_break_for_a_replaced_reminder_does_nothing() {
        let mut c = core();
        let first = c.tick(eyes(), &desk(), false).show.expect("first reminder");
        assert!(c.withdraw());
        let second = c.tick(eyes() + 5, &desk(), false).show.expect("shown again as a new display");
        assert!(c.complete_eye_break_shown(first.id, GLASS, eyes() + 20).is_none());
        assert_eq!(c.ui_state().reminder, Some(second), "the open reminder stays");
    }

    #[test]
    fn fatto_on_a_merged_reminder_still_answers_everything() {
        let mut c = water_and_movement_core();
        assert!(c.tick(30 * MIN, &desk(), false).show.is_some());
        let answered = c.respond(Response::Done, GLASS, 30 * MIN + 10).unwrap();
        let kinds: Vec<EventKind> = answered.logs.iter().map(|l| l.kind).collect();
        assert!(kinds.contains(&EventKind::Drink) && kinds.contains(&EventKind::MovementBreak), "{kinds:?}");
    }

    #[test]
    fn a_drink_seen_right_after_fatto_on_a_water_reminder_is_the_same_drink() {
        let gap = u64::from(guidelines().rules.hydration.seen_drink_gap_seconds);
        // Water every 30 min: eyes alone at 20, water alone at 30.
        let mut c = Core::new(&guidelines(), IntervalOverrides { hydration_minutes: Some(30), ..IntervalOverrides::default() }, 0);
        c.tick(eyes(), &desk(), false).show.expect("eyes due");
        c.respond(Response::Done, GLASS, eyes() + 1);
        let t = 30 * MIN;
        let view = c.tick(t, &desk(), false).show.expect("water due");
        assert!(view.watch_drink);
        let answered = c.respond(Response::Done, GLASS, t).unwrap();
        assert!(answered.logs.iter().any(|l| l.kind == EventKind::Drink));
        assert!(c.drink_seen(GLASS, t + 30).is_none(), "the camera sees the drink that Fatto already counted");
        assert!(c.drink_seen(GLASS, t + gap).is_some(), "after the gap it is a new drink");
    }

    #[test]
    fn a_drink_seen_right_after_ho_bevuto_is_the_same_drink() {
        let gap = u64::from(guidelines().rules.hydration.seen_drink_gap_seconds);
        let mut c = core();
        let t = 1000;
        c.drink(GLASS, t);
        assert!(c.drink_seen(GLASS, t + 30).is_none(), "the camera sees the drink the button counted");
        assert!(c.drink_seen(GLASS, t + gap).is_some(), "after the gap it is a new drink");
    }

    #[test]
    fn ho_bevuto_after_a_seen_drink_still_counts() {
        let mut c = core();
        assert!(c.drink_seen(GLASS, 1000).is_some());
        // An explicit tap is always counted, whatever the camera saw a moment ago.
        let entry = c.drink(GLASS, 1010);
        assert_eq!((entry.kind, entry.value), (EventKind::Drink, Some(250.0)));
    }

    #[test]
    fn a_drink_seen_while_stretching_is_neither_counted_again_nor_asked_again() {
        let mut c = water_and_movement_core();
        let view = c.tick(30 * MIN, &desk(), false).show.expect("water + movement merged");
        assert!(view.watch_drink);
        let (_, closed) = c.drink_seen(GLASS, 30 * MIN + 20).expect("the camera sees a drink during the session");
        assert!(!closed, "the movement part is still open");
        let answered = c.complete_stretch(GLASS, 30 * MIN + 80);
        let kinds: Vec<EventKind> = answered.logs.iter().map(|l| l.kind).collect();
        assert!(!kinds.contains(&EventKind::Drink), "the drink was counted already: {kinds:?}");
        let next = c.tick(30 * MIN + 85, &desk(), false).show;
        assert!(next.is_none(), "the water is not asked again: {:?}", next.map(|v| v.text));
    }

    #[test]
    fn a_stale_stretch_completion_logs_the_session_but_leaves_the_open_reminder_alone() {
        let mut c = movement_core(true);
        let first = c.tick(30 * MIN, &desk(), false).show.expect("movement reminder");
        assert!(c.withdraw());
        let second = c.tick(30 * MIN + 5, &desk(), false).show.expect("shown again as a new display");
        let answered = c.complete_stretch_shown(first.id, GLASS, 30 * MIN + 20);
        let kinds: Vec<EventKind> = answered.logs.iter().map(|l| l.kind).collect();
        assert_eq!(kinds, [EventKind::StretchSession], "the session counts, the new reminder is not answered");
        assert_eq!(c.ui_state().reminder, Some(second.clone()));
        let answered = c.complete_stretch_shown(second.id, GLASS, 30 * MIN + 30);
        assert!(answered.logs.iter().any(|l| l.kind == EventKind::MovementBreak));
    }

    fn sustained() -> u64 {
        u64::from(guidelines().camera.posture_sustained_seconds)
    }
    fn distance_sustained() -> u64 {
        u64::from(guidelines().camera.distance_sustained_seconds)
    }
    const CLOSE: CameraReport = CameraReport { present: true, posture_bad: None, too_close: Some(true), distance_cm: Some(38.0) };
    const SLOUCH: CameraReport = CameraReport { present: true, posture_bad: Some(true), too_close: None, distance_cm: None };
    const STRAIGHT: CameraReport = CameraReport { present: true, posture_bad: Some(false), too_close: None, distance_cm: None };

    #[test]
    fn with_a_continuous_camera_a_moment_of_bad_posture_raises_nothing() {
        let mut c = core();
        c.camera_report(SLOUCH, true, 100);
        c.camera_report(SLOUCH, true, 102);
        assert!(c.tick(105, &desk(), false).show.is_none(), "two seconds bent is not a posture problem");
    }

    #[test]
    fn with_a_continuous_camera_posture_bad_for_the_whole_time_raises_the_reminder() {
        let mut c = core();
        let mut now = 100;
        // "The whole time" allows for the gap between two judgements: nine tenths of it is enough.
        while now < 100 + sustained() * 9 / 10 {
            c.camera_report(SLOUCH, true, now);
            assert!(c.tick(now, &desk(), false).show.is_none(), "too early at {now}");
            now += 2;
        }
        c.camera_report(SLOUCH, true, now);
        assert_eq!(c.tick(now + 1, &desk(), false).show.expect("bent for the whole time").text, guidelines().texts.posture.normal);
    }

    #[test]
    fn a_few_fine_judgements_while_slouching_do_not_hide_it_but_mostly_fine_raises_nothing() {
        // Slouching, with one judgement in five saying "fine" (what the tuning measured).
        let mut slouching = core();
        let mut mostly_fine = core();
        for i in 0..=sustained() / 2 {
            let now = 100 + i * 2;
            slouching.camera_report(if i % 5 == 0 { STRAIGHT } else { SLOUCH }, true, now);
            mostly_fine.camera_report(if i % 5 == 0 { SLOUCH } else { STRAIGHT }, true, now);
        }
        let end = 100 + sustained() + 5;
        assert!(slouching.tick(end, &desk(), false).show.is_some());
        assert!(mostly_fine.tick(end, &desk(), false).show.is_none());
    }

    #[test]
    fn sitting_up_withdraws_a_waiting_posture_reminder_only_once_it_is_clearly_fine() {
        let mut c = core();
        let mut now = 100;
        while now <= 100 + sustained() {
            c.camera_report(SLOUCH, true, now);
            now += 2;
        }
        // A game keeps the reminder waiting. One fine judgement changes nothing...
        c.camera_report(STRAIGHT, true, now);
        assert!(c.tick(now, &game(), false).show.is_none());
        assert!(c.tick(now + 1, &desk(), false).show.is_some(), "still due");
        c.respond(Response::Postpone, GLASS, now + 1);
        // ...but sitting straight for the whole time does: the postponed reminder is gone.
        let mut later = now + 2;
        while later <= now + 2 + sustained() + 10 {
            c.camera_report(STRAIGHT, true, later);
            later += 2;
        }
        assert!(c.tick(later + postpone(), &desk(), false).show.is_none());
    }

    #[test]
    fn an_empty_chair_starts_the_posture_count_again() {
        let mut c = core();
        let mut now = 100;
        while now < 100 + sustained() - 10 {
            c.camera_report(SLOUCH, true, now);
            now += 2;
        }
        c.camera_report(report(false, None, None, None), true, now);
        for step in 1..=10 {
            c.camera_report(SLOUCH, true, now + step * 2);
        }
        assert!(c.tick(now + 21, &desk(), false).show.is_none(), "the time before leaving does not count");
    }

    #[test]
    fn with_a_continuous_camera_a_moment_too_close_raises_nothing() {
        let mut c = core();
        c.camera_report(CLOSE, true, 100);
        c.camera_report(CLOSE, true, 102);
        assert!(c.tick(105, &desk(), false).show.is_none(), "two seconds too close is not a distance problem");
    }

    #[test]
    fn too_close_for_the_whole_time_raises_the_distance_reminder() {
        let mut c = core();
        let mut now = 100;
        while now < 100 + distance_sustained() * 9 / 10 {
            c.camera_report(CLOSE, true, now);
            assert!(c.tick(now, &desk(), false).show.is_none(), "too early at {now}");
            now += 2;
        }
        c.camera_report(CLOSE, true, now);
        assert_eq!(c.tick(now + 1, &desk(), false).show.expect("too close for the whole time").text, guidelines().texts.distance.normal);
    }

    #[test]
    fn in_ogni_tanto_one_too_close_decision_still_raises() {
        let mut c = core();
        c.camera_report(CLOSE, false, 100);
        assert_eq!(c.tick(105, &desk(), false).show.expect("one decision is enough").text, guidelines().texts.distance.normal);
    }

    #[test]
    fn an_empty_chair_and_a_pause_start_the_distance_count_again() {
        for pause in [false, true] {
            let mut c = core();
            let mut now = 100;
            while now < 100 + distance_sustained() - 10 {
                c.camera_report(CLOSE, true, now);
                now += 2;
            }
            if pause {
                c.tick(now, &desk(), true);
            } else {
                c.camera_report(report(false, None, None, None), true, now);
            }
            for step in 1..=10 {
                c.camera_report(CLOSE, true, now + step * 2);
            }
            assert!(c.tick(now + 21, &desk(), false).show.is_none(), "the time before leaving does not count (pause: {pause})");
        }
    }

    #[test]
    fn with_a_continuous_camera_a_raised_distance_reminder_is_withdrawn_only_once_clearly_back() {
        const FAR: CameraReport = CameraReport { present: true, posture_bad: None, too_close: Some(false), distance_cm: Some(70.0) };
        let mut c = core();
        let mut now = 100;
        while now <= 100 + distance_sustained() {
            c.camera_report(CLOSE, true, now);
            now += 2;
        }
        // A game keeps the reminder waiting. One judgement of "far enough" changes nothing...
        c.camera_report(FAR, true, now);
        assert!(c.tick(now, &game(), false).show.is_none());
        assert!(c.tick(now + 1, &desk(), false).show.is_some(), "still due");
        c.respond(Response::Postpone, GLASS, now + 1);
        // ...and neither does a verdict that is still undecided (some of the time too close, some not).
        for _ in 0..20 {
            now += 2;
            c.camera_report(FAR, true, now);
        }
        assert!(c.tick(now + postpone(), &desk(), false).show.is_some(), "undecided: still raised");
        c.respond(Response::Postpone, GLASS, now + postpone());
        // Far enough for the whole time: the reminder is gone.
        let mut later = now + postpone();
        while later <= now + postpone() + distance_sustained() + 10 {
            c.camera_report(FAR, true, later);
            later += 2;
        }
        assert!(c.tick(later + postpone(), &desk(), false).show.is_none(), "clearly back: withdrawn");
    }

    #[test]
    fn too_close_with_good_posture_raises_the_distance_reminder_and_no_posture_reminder() {
        const CLOSE_BUT_STRAIGHT: CameraReport = CameraReport { present: true, posture_bad: Some(false), too_close: Some(true), distance_cm: Some(38.0) };
        let mut c = core();
        let mut now = 100;
        while now <= 100 + distance_sustained() + sustained() {
            c.camera_report(CLOSE_BUT_STRAIGHT, true, now);
            now += 2;
        }
        let view = c.tick(now, &desk(), false).show.expect("distance is due");
        assert_eq!(view.text, guidelines().texts.distance.normal);
        // Answering the distance reminder leaves nothing else waiting: no posture reminder was raised alongside it.
        c.respond(Response::Done, GLASS, now + 1);
        assert!(c.tick(now + 2, &desk(), false).show.is_none());
    }

    #[test]
    fn water_is_still_due_after_an_absence_but_eyes_and_movement_start_again() {
        let mut c = core();
        // Fifty minutes at the desk, eyes answered on the way; then ten minutes away.
        let mut now = eyes();
        while now < water() - 10 * MIN {
            if c.tick(now, &desk(), false).show.is_some() {
                c.respond(Response::Done, GLASS, now);
            }
            now += 5;
        }
        assert!(c.tick(now, &away(10 * MIN), false).show.is_none(), "nothing is shown to an empty chair");
        // Back at the desk when the hour since the last drink is up: only water is asked.
        let view = c.tick(water(), &desk(), false).show.expect("water is due");
        assert_eq!(view.text, guidelines().texts.hydration.normal);
    }
}
