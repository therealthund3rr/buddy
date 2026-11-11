// The rules engine: pure state machine. It never reads the clock or the OS; the caller passes
// `now` (monotonic seconds) and the latest `ActivitySnapshot`. Which reminders exist, how often
// and in what tone is decided here, from numbers that come only from `guidelines.toml`.

use super::guidelines::Guidelines;
use crate::activity::ActivitySnapshot;

/// The reminders. Eyes, hydration and movement are driven by timers; posture and distance are
/// raised from outside (`Engine::raise`) when the camera numbers call for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReminderKind {
    Eyes,
    Hydration,
    Movement,
    Posture,
    Distance,
}

/// How the mascot talks. There is no "blocking" level: tone never changes what is blocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Insistent,
}

/// What the user answered to a reminder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Response {
    Done,
    Postpone,
    Ignore,
}

/// A reminder that is due and waiting for the scheduler to show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingReminder {
    pub id: u64,
    pub kind: ReminderKind,
    pub tone: Tone,
    pub postponements: u32,
}

/// The kinds that come due by themselves, as time passes.
const TIMED_KINDS: [ReminderKind; 3] = [ReminderKind::Eyes, ReminderKind::Hydration, ReminderKind::Movement];

impl ReminderKind {
    /// Position in the per-kind arrays below.
    fn index(self) -> usize {
        match self {
            ReminderKind::Eyes => 0,
            ReminderKind::Hydration => 1,
            ReminderKind::Movement => 2,
            ReminderKind::Posture => 3,
            ReminderKind::Distance => 4,
        }
    }

    /// True for the kinds the camera raises (they have no timer).
    fn is_camera_kind(self) -> bool {
        !TIMED_KINDS.contains(&self)
    }
}

/// `last_satisfied` at the start of a sitting: the timers start counting now, and the camera kinds
/// have no cooldown running because nothing has been answered yet.
fn fresh_counters(now: u64) -> [Option<u64>; 5] {
    [Some(now), Some(now), Some(now), None, None]
}

/// Reminder intervals the user chose, in minutes; `None` keeps the guidelines default. The
/// settings panel fills this in. Values outside the allowed range are clamped.
#[derive(Debug, Clone, Copy, Default)]
pub struct IntervalOverrides {
    pub eyes_minutes: Option<u32>,
    pub hydration_minutes: Option<u32>,
    pub movement_minutes: Option<u32>,
}

/// The interval of every kind, in seconds: the three timers from the user's choice (or the default),
/// and the camera kinds' cooldown. The only place the intervals are chosen, through `Param::effective`.
fn interval_secs(guidelines: &Guidelines, overrides: IntervalOverrides) -> [u64; 5] {
    let rules = &guidelines.rules;
    let minutes = |m: u32| u64::from(m) * 60;
    [
        minutes(rules.eyes.interval_minutes.effective(overrides.eyes_minutes)),
        minutes(rules.hydration.interval_minutes.effective(overrides.hydration_minutes)),
        minutes(rules.movement.interval_minutes.effective(overrides.movement_minutes)),
        minutes(guidelines.camera.reminder_cooldown_minutes.default),
        minutes(guidelines.camera.reminder_cooldown_minutes.default),
    ]
}

/// Internal record of a reminder that is due: what the scheduler sees plus when it may reappear.
struct Slot {
    id: u64,
    kind: ReminderKind,
    postponements: u32,
    snoozed_until: u64,
}

pub struct Engine {
    // Arrays indexed by `ReminderKind::index`: [eyes, hydration, movement, posture, distance].
    // For the two camera kinds the "interval" is the cooldown after an answer, not a timer.
    // `Option<u64>`: a number, or nothing when the kind has not been answered yet.
    interval_secs: [u64; 5],
    last_satisfied: [Option<u64>; 5],
    // When each camera kind was last raised, and the shortest wait before it may be raised again.
    // Without it a camera that keeps flipping between "slouching" and "fine" would raise a new
    // reminder every cycle, because `resolve` withdraws the old one without starting a cooldown.
    last_raised: [Option<u64>; 5],
    raise_gap_secs: u64,
    idle_reset_secs: u64,
    postpone_secs: u64,
    postponements_before_tone_change: u32,
    session_start: u64,
    last_tick: u64,
    pending: Vec<Slot>,
    next_id: u64,
}

impl Engine {
    /// Starts all counters at `now`. Intervals come from `guidelines` unless `overrides` say otherwise.
    // `&Guidelines` borrows the loaded file: the engine copies the numbers it needs and keeps no reference.
    pub fn new(guidelines: &Guidelines, overrides: IntervalOverrides, now: u64) -> Engine {
        let minutes = |m: u32| u64::from(m) * 60;
        Engine {
            interval_secs: interval_secs(guidelines, overrides),
            last_satisfied: fresh_counters(now),
            last_raised: [None; 5],
            raise_gap_secs: minutes(guidelines.camera.min_gap_between_raises_minutes),
            idle_reset_secs: minutes(guidelines.general.reset_after_idle_minutes),
            postpone_secs: minutes(guidelines.general.postpone_minutes),
            postponements_before_tone_change: guidelines.general.postponements_before_tone_change,
            session_start: now,
            last_tick: now,
            pending: Vec::new(),
            next_id: 1,
        }
    }

    /// Applies new user intervals to a running engine (the settings panel changed them). The
    /// counters are not restarted: the new interval is measured from the last time each reminder was
    /// answered, and a reminder that is already due stays due.
    pub fn set_overrides(&mut self, guidelines: &Guidelines, overrides: IntervalOverrides) {
        self.interval_secs = interval_secs(guidelines, overrides);
    }

    /// Advances to `now` and returns every reminder currently due (not snoozed), oldest first.
    // `&mut self`: this method changes the engine's own state, so it needs an exclusive borrow.
    pub fn tick(&mut self, now: u64, snapshot: &ActivitySnapshot) -> Vec<PendingReminder> {
        // A clock that steps backwards must not underflow the subtractions below.
        let now = now.max(self.last_tick);
        self.last_tick = now;

        if snapshot.idle_seconds >= self.idle_reset_secs {
            // Away long enough to have stood up and looked elsewhere: the eyes and the legs have had
            // their break, so those counts start again. Not the water: walking away is not drinking,
            // so its count goes on and a water reminder that was due is still due on return.
            let water = ReminderKind::Hydration.index();
            let last_drink = self.last_satisfied[water];
            self.session_start = now;
            self.last_satisfied = fresh_counters(now);
            self.last_satisfied[water] = last_drink;
            self.last_raised = [None; 5];
            self.pending.retain(|s| s.kind == ReminderKind::Hydration);
            // Nothing is shown to an empty chair.
            return Vec::new();
        }

        for kind in TIMED_KINDS {
            // `is_some_and`: true when there is a value and the test on it holds.
            let due = self.last_satisfied[kind.index()].is_some_and(|last| now - last >= self.interval_secs[kind.index()]);
            if due && !self.pending.iter().any(|s| s.kind == kind) {
                self.pending.push(Slot { id: self.next_id, kind, postponements: 0, snoozed_until: 0 });
                self.next_id += 1;
            }
        }
        self.pending.iter().filter(|s| s.snoozed_until <= now).map(|s| self.as_reminder(s)).collect()
    }

    /// Starts every count again, the water too, and drops whatever was due. For the pause: the user
    /// asked for quiet, so nothing may be waiting the moment they resume.
    pub fn restart(&mut self, now: u64) {
        let now = now.max(self.last_tick);
        self.last_tick = now;
        self.session_start = now;
        self.last_satisfied = fresh_counters(now);
        self.last_raised = [None; 5];
        self.pending.clear();
    }

    /// Applies the user's answer. `None` when `id` is unknown (already answered or reset away).
    pub fn respond(&mut self, id: u64, response: Response, now: u64) -> Option<ReminderKind> {
        let now = now.max(self.last_tick);
        let position = self.pending.iter().position(|s| s.id == id)?;
        let kind = self.pending[position].kind;
        match response {
            // Done and Ignore both close the reminder and restart its interval; the difference
            // (counted as a break or not) matters only for the statistics later.
            Response::Done | Response::Ignore => {
                self.pending.remove(position);
                self.last_satisfied[kind.index()] = Some(now);
            }
            // Postponing always works and always delays by the same time: the tone changes, never the blocking.
            Response::Postpone => {
                let slot = &mut self.pending[position];
                slot.postponements += 1;
                slot.snoozed_until = now + self.postpone_secs;
            }
        }
        Some(kind)
    }

    /// The user did what the reminder asks without being asked (e.g. "Ho bevuto"): restart that
    /// interval and drop the pending reminder of that kind. Returns the dropped reminder's id.
    pub fn satisfy(&mut self, kind: ReminderKind, now: u64) -> Option<u64> {
        let now = now.max(self.last_tick);
        self.last_satisfied[kind.index()] = Some(now);
        let position = self.pending.iter().position(|s| s.kind == kind)?;
        Some(self.pending.remove(position).id)
    }

    /// The camera found a reason for a posture or distance reminder: makes it due, unless one of
    /// that kind is already waiting, was answered less than the cooldown ago, or was raised less than
    /// the minimum gap ago (even if it was withdrawn since). Timer kinds cannot
    /// be raised. True if a new reminder was created.
    pub fn raise(&mut self, kind: ReminderKind, now: u64) -> bool {
        if !kind.is_camera_kind() {
            return false;
        }
        let now = now.max(self.last_tick);
        let cooling_down = self.last_satisfied[kind.index()].is_some_and(|last| now - last < self.interval_secs[kind.index()]);
        let too_soon = self.last_raised[kind.index()].is_some_and(|last| now - last < self.raise_gap_secs);
        if cooling_down || too_soon || self.pending.iter().any(|s| s.kind == kind) {
            return false;
        }
        self.last_raised[kind.index()] = Some(now);
        self.pending.push(Slot { id: self.next_id, kind, postponements: 0, snoozed_until: 0 });
        self.next_id += 1;
        true
    }

    /// The camera now sees the reason is gone (the user sat up): drops the waiting reminder of
    /// that kind without starting a cooldown, because the user answered nothing. True if one was dropped.
    pub fn resolve(&mut self, kind: ReminderKind) -> bool {
        let before = self.pending.len();
        // `retain` keeps only the items the closure answers true for, dropping the rest in place.
        self.pending.retain(|s| s.kind != kind);
        self.pending.len() != before
    }

    /// Seconds of continuous PC time (since the last reset after long inactivity).
    #[cfg(test)]
    pub fn continuous_pc_seconds(&self, now: u64) -> u64 {
        now.saturating_sub(self.session_start)
    }

    /// Seconds since this kind was last satisfied (Done or Ignore) or reset.
    #[cfg(test)]
    pub fn seconds_since(&self, kind: ReminderKind, now: u64) -> u64 {
        now.saturating_sub(self.last_satisfied[kind.index()].unwrap_or(now))
    }

    fn as_reminder(&self, slot: &Slot) -> PendingReminder {
        let tone = if slot.postponements >= self.postponements_before_tone_change { Tone::Insistent } else { Tone::Normal };
        PendingReminder { id: slot.id, kind: slot.kind, tone, postponements: slot.postponements }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60;

    fn guidelines() -> Guidelines {
        // The real bundled file: the tests then also guard the values the app ships with.
        Guidelines::from_toml(include_str!("../../resources/guidelines.toml")).expect("bundled guidelines must be valid")
    }

    fn active() -> ActivitySnapshot {
        ActivitySnapshot::neutral()
    }
    fn idle(seconds: u64) -> ActivitySnapshot {
        ActivitySnapshot { idle_seconds: seconds, ..ActivitySnapshot::neutral() }
    }
    fn kinds(list: &[PendingReminder]) -> Vec<ReminderKind> {
        list.iter().map(|r| r.kind).collect()
    }

    /// Engine started at t=0 plus the interval (in seconds) of each rule, read from the file.
    fn setup() -> (Engine, u64, u64, u64) {
        let g = guidelines();
        let eyes = u64::from(g.rules.eyes.interval_minutes.default) * MIN;
        let water = u64::from(g.rules.hydration.interval_minutes.default) * MIN;
        let walk = u64::from(g.rules.movement.interval_minutes.default) * MIN;
        (Engine::new(&g, IntervalOverrides::default(), 0), eyes, water, walk)
    }

    #[test]
    fn nothing_is_due_right_after_start() {
        let (mut e, ..) = setup();
        assert!(e.tick(0, &active()).is_empty());
        assert!(e.tick(30, &active()).is_empty());
    }

    #[test]
    fn eyes_reminder_fires_exactly_at_its_interval() {
        let (mut e, eyes, ..) = setup();
        assert!(e.tick(eyes - 1, &active()).is_empty());
        let due = e.tick(eyes, &active());
        assert_eq!(kinds(&due), vec![ReminderKind::Eyes]);
        assert_eq!(due[0].tone, Tone::Normal);
    }

    #[test]
    fn hydration_reminder_fires_at_its_interval() {
        let (mut e, _, water, _) = setup();
        let due = e.tick(water, &active());
        assert!(kinds(&due).contains(&ReminderKind::Hydration));
    }

    #[test]
    fn movement_reminder_fires_at_its_interval() {
        let (mut e, _, _, walk) = setup();
        assert!(!kinds(&e.tick(walk - 1, &active())).contains(&ReminderKind::Movement));
        assert!(kinds(&e.tick(walk, &active())).contains(&ReminderKind::Movement));
    }

    #[test]
    fn a_due_reminder_keeps_its_id_and_is_not_duplicated() {
        let (mut e, eyes, ..) = setup();
        let first = e.tick(eyes, &active());
        let again = e.tick(eyes + 10, &active());
        assert_eq!(first.len(), again.len());
        assert_eq!(first[0].id, again[0].id);
    }

    #[test]
    fn done_restarts_only_that_rule() {
        let (mut e, eyes, ..) = setup();
        let id = e.tick(eyes, &active())[0].id;
        assert_eq!(e.respond(id, Response::Done, eyes + 5), Some(ReminderKind::Eyes));
        assert_eq!(e.seconds_since(ReminderKind::Eyes, eyes + 5), 0);
        assert!(!kinds(&e.tick(eyes + 6, &active())).contains(&ReminderKind::Eyes));
        // The next eye reminder is a full interval after the answer.
        assert!(kinds(&e.tick(eyes + 5 + eyes, &active())).contains(&ReminderKind::Eyes));
        // Other counters were not touched.
        assert_eq!(e.seconds_since(ReminderKind::Movement, eyes + 5), eyes + 5);
    }

    #[test]
    fn ignore_also_restarts_the_interval_so_it_does_not_nag() {
        let (mut e, eyes, ..) = setup();
        let id = e.tick(eyes, &active())[0].id;
        assert_eq!(e.respond(id, Response::Ignore, eyes), Some(ReminderKind::Eyes));
        assert!(!kinds(&e.tick(eyes + 1, &active())).contains(&ReminderKind::Eyes));
    }

    #[test]
    fn postpone_hides_the_reminder_for_the_configured_minutes_then_returns_it() {
        let g = guidelines();
        let snooze = u64::from(g.general.postpone_minutes) * MIN;
        let (mut e, eyes, ..) = setup();
        let id = e.tick(eyes, &active())[0].id;
        assert_eq!(e.respond(id, Response::Postpone, eyes), Some(ReminderKind::Eyes));
        assert!(!kinds(&e.tick(eyes + snooze - 1, &active())).contains(&ReminderKind::Eyes));
        let back = e.tick(eyes + snooze, &active());
        let eyes_again = back.iter().find(|r| r.kind == ReminderKind::Eyes).expect("snooze over");
        assert_eq!(eyes_again.id, id);
        assert_eq!(eyes_again.postponements, 1);
        assert_eq!(eyes_again.tone, Tone::Normal);
    }

    #[test]
    fn tone_turns_insistent_after_n_postponements_and_blocking_never_grows() {
        let g = guidelines();
        let n = g.general.postponements_before_tone_change;
        let snooze = u64::from(g.general.postpone_minutes) * MIN;
        let (mut e, eyes, ..) = setup();
        let mut now = eyes;
        let id = e.tick(now, &active())[0].id;
        for done in 1..=n {
            // Postponing is accepted every single time, however insistent the tone has become.
            assert_eq!(e.respond(id, Response::Postpone, now), Some(ReminderKind::Eyes));
            now += snooze;
            let r = *e.tick(now, &active()).iter().find(|r| r.kind == ReminderKind::Eyes).unwrap();
            assert_eq!(r.postponements, done);
            let expected = if done >= n { Tone::Insistent } else { Tone::Normal };
            assert_eq!(r.tone, expected, "after {done} postponements");
        }
        // Same snooze length as at the start: an insistent tone does not shorten the delay.
        assert_eq!(e.respond(id, Response::Postpone, now), Some(ReminderKind::Eyes));
        assert!(!kinds(&e.tick(now + snooze - 1, &active())).contains(&ReminderKind::Eyes));
    }

    #[test]
    fn insistent_tone_ends_with_the_answer() {
        let g = guidelines();
        let n = g.general.postponements_before_tone_change;
        let snooze = u64::from(g.general.postpone_minutes) * MIN;
        let (mut e, eyes, ..) = setup();
        let mut now = eyes;
        let id = e.tick(now, &active())[0].id;
        for _ in 0..n {
            e.respond(id, Response::Postpone, now);
            now += snooze;
            e.tick(now, &active());
        }
        e.respond(id, Response::Done, now);
        let next = e.tick(now + eyes, &active());
        let r = next.iter().find(|r| r.kind == ReminderKind::Eyes).unwrap();
        assert_eq!(r.tone, Tone::Normal);
        assert_eq!(r.postponements, 0);
    }

    #[test]
    fn short_inactivity_does_not_reset_counters() {
        let g = guidelines();
        let reset = u64::from(g.general.reset_after_idle_minutes) * MIN;
        let (mut e, eyes, ..) = setup();
        e.tick(eyes - 10, &idle(reset - 1));
        assert_eq!(e.continuous_pc_seconds(eyes - 10), eyes - 10);
        assert!(kinds(&e.tick(eyes, &active())).contains(&ReminderKind::Eyes));
    }

    #[test]
    fn long_inactivity_restarts_eyes_and_movement_but_not_the_water() {
        let g = guidelines();
        let reset = u64::from(g.general.reset_after_idle_minutes) * MIN;
        let (mut e, eyes, ..) = setup();
        assert!(!e.tick(eyes, &active()).is_empty());
        let t = eyes + 100;
        assert!(e.tick(t, &idle(reset)).is_empty());
        assert_eq!(e.continuous_pc_seconds(t), 0);
        assert_eq!(e.seconds_since(ReminderKind::Eyes, t), 0);
        assert_eq!(e.seconds_since(ReminderKind::Hydration, t), t, "walking away is not drinking");
        assert_eq!(e.seconds_since(ReminderKind::Movement, t), 0);
        // Counting restarts from the moment the user is back.
        assert!(e.tick(t + eyes - 1, &active()).is_empty());
        assert!(kinds(&e.tick(t + eyes, &active())).contains(&ReminderKind::Eyes));
    }

    #[test]
    fn continuous_time_counts_from_start() {
        let (mut e, ..) = setup();
        e.tick(1234, &active());
        assert_eq!(e.continuous_pc_seconds(1234), 1234);
    }

    #[test]
    fn unknown_id_is_ignored() {
        let (mut e, ..) = setup();
        assert_eq!(e.respond(999, Response::Done, 5), None);
    }

    #[test]
    fn a_clock_that_goes_backwards_never_underflows() {
        let (mut e, eyes, ..) = setup();
        e.tick(eyes, &active());
        let _ = e.tick(eyes - 100, &active());
        assert_eq!(e.seconds_since(ReminderKind::Eyes, 0), 0);
    }

    #[test]
    fn simultaneous_reminders_come_back_together_for_the_scheduler_to_merge() {
        let (mut e, _, _, walk) = setup();
        let due = e.tick(walk, &active());
        // Eyes (20), water (45-60) and movement (60) have all elapsed by then.
        assert_eq!(kinds(&due).len(), 3);
    }

    #[test]
    fn satisfy_restarts_the_interval_and_drops_a_pending_reminder_of_that_kind() {
        let (mut e, _, water, _) = setup();
        let due = e.tick(water, &active());
        let hydration = due.iter().find(|r| r.kind == ReminderKind::Hydration).expect("hydration is due").id;
        // The user drank without being asked ("Ho bevuto"): the reminder is gone and the clock restarts.
        assert_eq!(e.satisfy(ReminderKind::Hydration, water + 1), Some(hydration));
        let after = e.tick(water + 2, &active());
        assert!(!kinds(&after).contains(&ReminderKind::Hydration));
        assert_eq!(e.seconds_since(ReminderKind::Hydration, water + 1), 0);
        // Not due again until a full interval has passed.
        assert!(!kinds(&e.tick(water + 1 + water - 1, &active())).contains(&ReminderKind::Hydration));
        assert!(kinds(&e.tick(water + 1 + water, &active())).contains(&ReminderKind::Hydration));
    }

    #[test]
    fn satisfy_without_a_pending_reminder_still_restarts_the_interval() {
        let (mut e, _, water, _) = setup();
        assert_eq!(e.satisfy(ReminderKind::Hydration, water - 10), None);
        assert!(!kinds(&e.tick(water, &active())).contains(&ReminderKind::Hydration), "drank 10 s ago: not due");
    }

    fn cooldown() -> u64 {
        u64::from(guidelines().camera.reminder_cooldown_minutes.default) * MIN
    }

    #[test]
    fn a_camera_reminder_appears_only_when_raised_and_is_not_duplicated() {
        let (mut e, ..) = setup();
        assert!(e.tick(10, &active()).is_empty(), "the timers alone never raise posture or distance");
        assert!(e.raise(ReminderKind::Posture, 20));
        assert!(!e.raise(ReminderKind::Posture, 25), "already pending");
        let due = e.tick(30, &active());
        assert_eq!(kinds(&due), vec![ReminderKind::Posture]);
        assert_eq!(due[0].tone, Tone::Normal);
        assert_eq!(e.tick(40, &active())[0].id, due[0].id);
    }

    #[test]
    fn timer_kinds_cannot_be_raised_from_outside() {
        let (mut e, ..) = setup();
        assert!(!e.raise(ReminderKind::Eyes, 5));
        assert!(e.tick(6, &active()).is_empty());
    }

    #[test]
    fn an_answered_camera_reminder_waits_a_cooldown_before_it_can_come_back() {
        let (mut e, ..) = setup();
        e.raise(ReminderKind::Distance, 100);
        let id = e.tick(100, &active())[0].id;
        assert_eq!(e.respond(id, Response::Done, 110), Some(ReminderKind::Distance));
        assert!(!e.raise(ReminderKind::Distance, 110 + cooldown() - 1), "inside the cooldown");
        assert!(e.raise(ReminderKind::Distance, 110 + cooldown()), "after it");
        // The other camera kind has its own cooldown.
        assert!(e.raise(ReminderKind::Posture, 111));
    }

    #[test]
    fn ignoring_a_camera_reminder_also_starts_the_cooldown() {
        let (mut e, ..) = setup();
        e.raise(ReminderKind::Posture, 0);
        let id = e.tick(1, &active())[0].id;
        e.respond(id, Response::Ignore, 2);
        assert!(!e.raise(ReminderKind::Posture, 3));
    }

    #[test]
    fn postponing_a_camera_reminder_brings_it_back_with_the_same_snooze_and_tone_rules() {
        let g = guidelines();
        let snooze = u64::from(g.general.postpone_minutes) * MIN;
        let (mut e, ..) = setup();
        e.raise(ReminderKind::Posture, 0);
        let id = e.tick(1, &active())[0].id;
        assert_eq!(e.respond(id, Response::Postpone, 1), Some(ReminderKind::Posture));
        assert!(e.tick(snooze, &active()).is_empty());
        let back = e.tick(1 + snooze, &active());
        assert_eq!((back[0].id, back[0].postponements), (id, 1));
    }

    #[test]
    fn resolve_drops_a_pending_camera_reminder_without_starting_a_cooldown() {
        let (mut e, ..) = setup();
        e.raise(ReminderKind::Posture, 0);
        assert!(e.resolve(ReminderKind::Posture));
        assert!(!e.resolve(ReminderKind::Posture), "nothing left to drop");
        assert!(e.tick(1, &active()).is_empty());
        // The user answered nothing, so no answer cooldown runs; only the minimum gap between raises does (tests below).
        assert!(e.raise(ReminderKind::Posture, raise_gap()), "after the gap it may come back");
    }

    fn raise_gap() -> u64 {
        u64::from(guidelines().camera.min_gap_between_raises_minutes) * MIN
    }

    #[test]
    fn a_camera_reminder_cannot_be_raised_again_inside_the_minimum_gap_even_if_it_was_withdrawn() {
        // "Sempre attiva" sees slouching, sitting up, slouching ... every few seconds: without a gap
        // each cycle would raise a new reminder.
        let (mut e, ..) = setup();
        assert!(e.raise(ReminderKind::Posture, 100));
        assert!(e.resolve(ReminderKind::Posture), "the user sat up before seeing it");
        assert!(!e.raise(ReminderKind::Posture, 105), "slouching again 5 s later");
        assert!(!e.raise(ReminderKind::Posture, 100 + raise_gap() - 1), "still inside the gap");
        assert!(e.raise(ReminderKind::Posture, 100 + raise_gap()), "after the gap");
    }

    #[test]
    fn the_gap_is_kept_per_kind_and_a_refused_raise_does_not_extend_it() {
        let (mut e, ..) = setup();
        assert!(e.raise(ReminderKind::Posture, 0));
        e.resolve(ReminderKind::Posture);
        assert!(e.raise(ReminderKind::Distance, 1), "distance has its own gap");
        assert!(!e.raise(ReminderKind::Posture, raise_gap() - 1));
        assert!(e.raise(ReminderKind::Posture, raise_gap()), "the refusal at gap-1 did not restart the count");
    }

    #[test]
    fn a_new_sitting_after_long_inactivity_starts_without_a_gap() {
        let reset = u64::from(guidelines().general.reset_after_idle_minutes) * MIN;
        let (mut e, ..) = setup();
        assert!(e.raise(ReminderKind::Posture, 0));
        e.resolve(ReminderKind::Posture);
        assert!(e.tick(10, &idle(reset)).is_empty());
        assert!(e.raise(ReminderKind::Posture, 11));
    }

    #[test]
    fn long_inactivity_drops_camera_reminders_and_their_cooldown() {
        let reset = u64::from(guidelines().general.reset_after_idle_minutes) * MIN;
        let (mut e, ..) = setup();
        e.raise(ReminderKind::Posture, 0);
        let id = e.tick(1, &active())[0].id;
        e.respond(id, Response::Done, 2);
        assert!(e.tick(10, &idle(reset)).is_empty());
        assert!(e.raise(ReminderKind::Posture, 11), "the user left the desk: a new sitting starts clean");
    }

    #[test]
    fn new_intervals_apply_to_a_running_engine_without_restarting_its_counters() {
        let g = guidelines();
        let mut e = Engine::new(&g, IntervalOverrides::default(), 0);
        let eyes_default = u64::from(g.rules.eyes.interval_minutes.default) * MIN;
        // 5 minutes into the sitting the user moves the eyes interval to 40 minutes.
        assert!(e.tick(5 * MIN, &active()).is_empty());
        e.set_overrides(&g, IntervalOverrides { eyes_minutes: Some(40), ..IntervalOverrides::default() });
        assert!(e.tick(eyes_default, &active()).is_empty(), "the old 20 minutes no longer apply");
        assert!(e.tick(40 * MIN - 1, &active()).is_empty());
        assert_eq!(kinds(&e.tick(40 * MIN, &active())), vec![ReminderKind::Eyes], "counted from the start of the sitting, not from the change");
        // Back to the default again.
        let mut e = Engine::new(&g, IntervalOverrides { eyes_minutes: Some(40), ..IntervalOverrides::default() }, 0);
        e.set_overrides(&g, IntervalOverrides::default());
        assert_eq!(kinds(&e.tick(eyes_default, &active())), vec![ReminderKind::Eyes]);
    }

    #[test]
    fn changing_intervals_keeps_the_camera_cooldown_and_the_open_reminders() {
        let g = guidelines();
        let mut e = Engine::new(&g, IntervalOverrides::default(), 0);
        let due = e.tick(u64::from(g.rules.eyes.interval_minutes.default) * MIN, &active());
        assert_eq!(kinds(&due), vec![ReminderKind::Eyes]);
        e.set_overrides(&g, IntervalOverrides { eyes_minutes: Some(60), ..IntervalOverrides::default() });
        assert_eq!(kinds(&e.tick(u64::from(g.rules.eyes.interval_minutes.default) * MIN + 1, &active())), vec![ReminderKind::Eyes], "a reminder already due stays due");
        assert_eq!(e.interval_secs[ReminderKind::Posture.index()], u64::from(g.camera.reminder_cooldown_minutes.default) * MIN);
    }

    #[test]
    fn user_overrides_replace_the_defaults_inside_the_allowed_range() {
        let g = guidelines();
        let overrides = IntervalOverrides { eyes_minutes: Some(30), hydration_minutes: Some(1), movement_minutes: None };
        let mut e = Engine::new(&g, overrides, 0);
        assert!(e.tick(30 * MIN - 1, &active()).is_empty());
        // Eyes at the chosen 30 min. Hydration asked for 1 min, which is below its minimum (30): clamped, not taken as is.
        assert_eq!(g.rules.hydration.interval_minutes.min, 30);
        assert_eq!(kinds(&e.tick(30 * MIN, &active())), vec![ReminderKind::Eyes, ReminderKind::Hydration]);
    }
}
