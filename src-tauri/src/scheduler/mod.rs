// The scheduler: pure. It decides *when* the reminders the rules engine reports are shown.
// It never reads the clock or the OS: the caller passes `now` (monotonic seconds, the same
// clock given to the engine) and the latest `ActivitySnapshot`.
//
// Rules: at most one reminder is open at a time; reminders due together merge into one;
// during fullscreen or a call a reminder waits for a natural moment (leaving fullscreen or the
// call, or a short idle), at most `max_defer_minutes`. After that it is shown anyway, but with
// `bubble_only` set: nothing bigger than the speech bubble ever interrupts a fullscreen app.
//
// Wiring (Task 8): each tick call `engine.tick`, then `poll`. When the user answers, call
// `engine.respond` for every id in `Shown::ids` and THEN `close`, so the next `poll` cannot see
// an answered reminder. Also `close` whenever the display is withdrawn without an answer (pause).
// As a safety net `poll` drops an open display none of whose ids is due any more.

use crate::activity::ActivitySnapshot;
use crate::rules::engine::{PendingReminder, ReminderKind, Tone};
use crate::rules::guidelines::{Guidelines, MergedTexts, Texts};

/// The one reminder to show now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// Every engine reminder merged into this display; each needs a `respond` when answered.
    pub ids: Vec<u64>,
    /// Insistent if any merged reminder is.
    pub tone: Tone,
    /// Italian text, taken from `guidelines.toml`.
    pub text: String,
    /// True while fullscreen or a call is on: show the speech bubble only, nothing larger.
    pub bubble_only: bool,
}

pub struct Scheduler {
    max_defer_secs: u64,
    short_idle_secs: u64,
    // Owned copy of the texts: the scheduler keeps no borrow of the loaded file.
    texts: Texts,
    /// Ids of the display that is open now; `None` when nothing is on screen.
    open: Option<Vec<u64>>,
    /// When the oldest reminder started waiting for a natural moment, if one is waiting.
    waiting_since: Option<u64>,
}

/// Fullscreen or a call: the user must not be interrupted.
fn is_busy(snapshot: &ActivitySnapshot) -> bool {
    snapshot.is_fullscreen || snapshot.in_call
}

fn tone_text(kind: ReminderKind, tone: Tone, texts: &Texts) -> &str {
    let t = match kind {
        ReminderKind::Eyes => &texts.eyes,
        ReminderKind::Hydration => &texts.hydration,
        ReminderKind::Movement => &texts.movement,
        ReminderKind::Posture => &texts.posture,
        ReminderKind::Distance => &texts.distance,
    };
    match tone {
        Tone::Normal => &t.normal,
        Tone::Insistent => &t.insistent,
    }
}

fn fragment(kind: ReminderKind, merged: &MergedTexts) -> &str {
    match kind {
        ReminderKind::Eyes => &merged.eyes,
        ReminderKind::Hydration => &merged.hydration,
        ReminderKind::Movement => &merged.movement,
        ReminderKind::Posture => &merged.posture,
        ReminderKind::Distance => &merged.distance,
    }
}

impl Scheduler {
    // `&Guidelines` borrows the loaded file; the scheduler copies what it needs.
    pub fn new(guidelines: &Guidelines) -> Scheduler {
        Scheduler {
            max_defer_secs: u64::from(guidelines.general.max_defer_minutes) * 60,
            short_idle_secs: u64::from(guidelines.general.short_idle_seconds),
            texts: guidelines.texts.clone(),
            open: None,
            waiting_since: None,
        }
    }

    /// Returns the reminder to show now, or `None`. `due` is what `Engine::tick` returned: it
    /// repeats the same ids on every call, so anything already open is ignored here.
    // `&mut self`: polling changes the scheduler (what is open, how long it has waited).
    pub fn poll(&mut self, now: u64, snapshot: &ActivitySnapshot, due: &[PendingReminder]) -> Option<Shown> {
        // Self-healing: if none of the open display's ids is due any more, the engine dropped
        // them (long idle reset, answered elsewhere) and nobody will call `close` for it.
        // Forget it, or one lost `close` would silence the mascot for the rest of the day.
        if self.open.as_ref().is_some_and(|ids| !due.iter().any(|r| ids.contains(&r.id))) {
            self.open = None;
        }
        if self.open.is_some() || due.is_empty() {
            // Nothing new may appear on top of an open reminder, and nothing waits if nothing is due.
            self.waiting_since = None;
            return None;
        }
        let busy = is_busy(snapshot);
        if busy {
            let waited = now.saturating_sub(*self.waiting_since.get_or_insert(now));
            let natural_moment = snapshot.idle_seconds >= self.short_idle_secs;
            if !natural_moment && waited < self.max_defer_secs {
                return None;
            }
        }
        self.waiting_since = None;
        let shown = self.merge(due, busy);
        self.open = Some(shown.ids.clone());
        Some(shown)
    }

    /// True while a display is open (shown and not yet closed or dropped).
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Call once the open reminder has been answered (done, postponed or ignored) or timed out.
    pub fn close(&mut self) {
        self.open = None;
    }

    /// Builds the single display for `due` (never empty): its own text, or the merged text.
    fn merge(&self, due: &[PendingReminder], bubble_only: bool) -> Shown {
        let tone = if due.iter().any(|r| r.tone == Tone::Insistent) { Tone::Insistent } else { Tone::Normal };
        let text = match due {
            [only] => tone_text(only.kind, only.tone, &self.texts).to_string(),
            _ => {
                let parts: Vec<&str> = due.iter().map(|r| fragment(r.kind, &self.texts.merged)).collect();
                capitalize(&parts.join(&self.texts.merged.joiner))
            }
        };
        Shown { ids: due.iter().map(|r| r.id).collect(), tone, text, bubble_only }
    }
}

/// Upper-cases the first letter ("bevi ..." becomes "Bevi ...").
fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::engine::{Engine, IntervalOverrides, Response};
    use crate::rules::guidelines::Guidelines;

    const MIN: u64 = 60;

    fn guidelines() -> Guidelines {
        Guidelines::from_toml(include_str!("../../resources/guidelines.toml")).expect("bundled guidelines must be valid")
    }
    fn at_desk() -> ActivitySnapshot {
        ActivitySnapshot::neutral()
    }
    fn game(idle_seconds: u64) -> ActivitySnapshot {
        ActivitySnapshot { is_fullscreen: true, idle_seconds, ..ActivitySnapshot::neutral() }
    }
    fn call() -> ActivitySnapshot {
        ActivitySnapshot { in_call: true, ..ActivitySnapshot::neutral() }
    }
    fn reminder(id: u64, kind: ReminderKind) -> PendingReminder {
        PendingReminder { id, kind, tone: Tone::Normal, postponements: 0 }
    }
    fn max_defer() -> u64 {
        u64::from(guidelines().general.max_defer_minutes) * MIN
    }
    fn short_idle() -> u64 {
        u64::from(guidelines().general.short_idle_seconds)
    }
    fn scheduler() -> Scheduler {
        Scheduler::new(&guidelines())
    }

    #[test]
    fn a_due_reminder_shows_at_once_when_the_user_is_at_the_desk() {
        let mut s = scheduler();
        let shown = s.poll(100, &at_desk(), &[reminder(1, ReminderKind::Hydration)]).expect("should show");
        assert_eq!(shown.ids, vec![1]);
        assert_eq!(shown.text, guidelines().texts.hydration.normal);
        assert!(!shown.bubble_only);
    }

    #[test]
    fn nothing_due_shows_nothing() {
        assert!(scheduler().poll(100, &at_desk(), &[]).is_none());
    }

    #[test]
    fn the_insistent_tone_uses_the_insistent_text() {
        let mut s = scheduler();
        let r = PendingReminder { tone: Tone::Insistent, postponements: 3, ..reminder(1, ReminderKind::Eyes) };
        let shown = s.poll(0, &at_desk(), &[r]).unwrap();
        assert_eq!(shown.tone, Tone::Insistent);
        assert_eq!(shown.text, guidelines().texts.eyes.insistent);
    }

    #[test]
    fn fullscreen_holds_the_reminder_back() {
        let mut s = scheduler();
        assert!(s.poll(0, &game(0), &[reminder(1, ReminderKind::Eyes)]).is_none());
        assert!(s.poll(max_defer() - 1, &game(0), &[reminder(1, ReminderKind::Eyes)]).is_none());
    }

    #[test]
    fn a_call_holds_the_reminder_back_too() {
        let mut s = scheduler();
        assert!(s.poll(0, &call(), &[reminder(1, ReminderKind::Eyes)]).is_none());
        // The call ends: natural moment, shown in full.
        let shown = s.poll(60, &at_desk(), &[reminder(1, ReminderKind::Eyes)]).unwrap();
        assert!(!shown.bubble_only);
    }

    #[test]
    fn leaving_fullscreen_releases_the_reminder_in_full() {
        let mut s = scheduler();
        assert!(s.poll(0, &game(0), &[reminder(1, ReminderKind::Eyes)]).is_none());
        let shown = s.poll(120, &at_desk(), &[reminder(1, ReminderKind::Eyes)]).unwrap();
        assert_eq!(shown.ids, vec![1]);
        assert!(!shown.bubble_only);
    }

    #[test]
    fn a_short_idle_in_fullscreen_is_a_natural_moment_but_stays_bubble_only() {
        let mut s = scheduler();
        assert!(s.poll(0, &game(0), &[reminder(1, ReminderKind::Eyes)]).is_none());
        assert!(s.poll(10, &game(short_idle() - 1), &[reminder(1, ReminderKind::Eyes)]).is_none());
        let shown = s.poll(20, &game(short_idle()), &[reminder(1, ReminderKind::Eyes)]).unwrap();
        assert!(shown.bubble_only, "still fullscreen: nothing beyond the bubble");
    }

    #[test]
    fn after_the_maximum_defer_it_shows_but_only_as_a_bubble() {
        let mut s = scheduler();
        assert!(s.poll(1000, &game(0), &[reminder(1, ReminderKind::Eyes)]).is_none());
        let shown = s.poll(1000 + max_defer(), &game(0), &[reminder(1, ReminderKind::Eyes)]).unwrap();
        assert!(shown.bubble_only);
        assert_eq!(shown.ids, vec![1]);
    }

    #[test]
    fn the_defer_clock_counts_only_while_a_reminder_is_actually_waiting_for_a_moment() {
        // b waits behind the open reminder a (not because of fullscreen), so its maximum
        // defer is counted from the moment a is closed while the game is on.
        let mut s = scheduler();
        let a = reminder(1, ReminderKind::Eyes);
        let b = reminder(2, ReminderKind::Hydration);
        assert!(s.poll(0, &at_desk(), &[a]).is_some());
        assert!(s.poll(10, &game(0), &[a, b]).is_none(), "a is open, b must wait");
        let closed_at = 10 * MIN;
        s.close();
        assert!(s.poll(closed_at, &game(0), &[b]).is_none(), "the wait for b starts now");
        assert!(s.poll(closed_at + max_defer() - 1, &game(0), &[b]).is_none());
        assert!(s.poll(closed_at + max_defer(), &game(0), &[b]).is_some());
    }

    #[test]
    fn the_same_reminder_is_not_shown_twice_while_it_is_open() {
        let mut s = scheduler();
        let a = reminder(1, ReminderKind::Eyes);
        assert!(s.poll(0, &at_desk(), &[a]).is_some());
        // The engine keeps returning it on every tick: no second display.
        for t in 1..50 {
            assert!(s.poll(t, &at_desk(), &[a]).is_none());
        }
    }

    #[test]
    fn an_open_reminder_the_engine_no_longer_reports_is_dropped_so_the_next_one_can_show() {
        // The engine reset (long idle) or lost the reminder: nobody will ever call `close` for it.
        let mut s = scheduler();
        assert!(s.poll(0, &at_desk(), &[reminder(1, ReminderKind::Eyes)]).is_some());
        assert!(s.is_open());
        assert!(s.poll(10, &at_desk(), &[]).is_none());
        assert!(!s.is_open(), "nothing of the open display is due any more");
        let shown = s.poll(20, &at_desk(), &[reminder(2, ReminderKind::Hydration)]).expect("not stuck");
        assert_eq!(shown.ids, vec![2]);
    }

    #[test]
    fn a_different_due_set_replaces_an_open_reminder_none_of_whose_ids_is_due() {
        let mut s = scheduler();
        assert!(s.poll(0, &at_desk(), &[reminder(1, ReminderKind::Eyes)]).is_some());
        let shown = s.poll(5, &at_desk(), &[reminder(7, ReminderKind::Movement)]).expect("replaces the stale one");
        assert_eq!(shown.ids, vec![7]);
    }

    #[test]
    fn an_open_reminder_with_one_id_still_due_stays_open() {
        let mut s = scheduler();
        let (a, b) = (reminder(1, ReminderKind::Eyes), reminder(2, ReminderKind::Hydration));
        assert!(s.poll(0, &at_desk(), &[a, b]).is_some());
        // Only b is still reported (a was answered elsewhere): the display stays open, no second one.
        assert!(s.poll(5, &at_desk(), &[b]).is_none());
        assert!(s.is_open());
    }

    #[test]
    fn a_new_reminder_never_overlaps_an_open_one() {
        let mut s = scheduler();
        let a = reminder(1, ReminderKind::Eyes);
        let b = reminder(2, ReminderKind::Hydration);
        assert!(s.poll(0, &at_desk(), &[a]).is_some());
        assert!(s.poll(1, &at_desk(), &[a, b]).is_none());
        assert!(s.poll(2, &at_desk(), &[a, b]).is_none());
        // Once the first is answered, the waiting one shows alone.
        s.close();
        let shown = s.poll(3, &at_desk(), &[b]).unwrap();
        assert_eq!(shown.ids, vec![2]);
    }

    #[test]
    fn a_postponed_reminder_can_come_back_with_the_same_id() {
        let mut s = scheduler();
        let a = reminder(1, ReminderKind::Eyes);
        assert!(s.poll(0, &at_desk(), &[a]).is_some());
        s.close(); // user pressed "Rimanda": the engine hides id 1 for a while
        assert!(s.poll(10, &at_desk(), &[]).is_none());
        let again = s.poll(5 * MIN, &at_desk(), &[PendingReminder { postponements: 1, ..a }]).unwrap();
        assert_eq!(again.ids, vec![1]);
    }

    #[test]
    fn reminders_due_together_merge_into_one_with_combined_text() {
        let mut s = scheduler();
        let g = guidelines();
        let due = [reminder(1, ReminderKind::Hydration), reminder(2, ReminderKind::Eyes)];
        let shown = s.poll(0, &at_desk(), &due).unwrap();
        assert_eq!(shown.ids, vec![1, 2]);
        let m = &g.texts.merged;
        let raw = format!("{}{}{}", m.hydration, m.joiner, m.eyes);
        let mut chars = raw.chars();
        let expected: String = chars.next().unwrap().to_uppercase().chain(chars).collect();
        assert_eq!(shown.text, expected);
        assert!(shown.text.to_lowercase().contains("bevi") && shown.text.contains("lontano"));
    }

    #[test]
    fn camera_reminders_use_their_own_texts_and_merge_like_the_others() {
        let g = guidelines();
        let mut s = scheduler();
        let shown = s.poll(0, &at_desk(), &[reminder(1, ReminderKind::Posture)]).unwrap();
        assert_eq!(shown.text, g.texts.posture.normal);
        s.close();
        let insistent = PendingReminder { tone: Tone::Insistent, ..reminder(2, ReminderKind::Distance) };
        assert_eq!(s.poll(1, &at_desk(), &[insistent]).unwrap().text, g.texts.distance.insistent);
        s.close();
        let merged = s.poll(2, &at_desk(), &[reminder(3, ReminderKind::Posture), reminder(4, ReminderKind::Distance)]).unwrap();
        assert!(merged.text.starts_with("Raddrizza la schiena e intanto allontanati"), "{}", merged.text);
    }

    #[test]
    fn a_camera_reminder_waits_during_fullscreen_like_any_other() {
        let mut s = scheduler();
        let due = [reminder(1, ReminderKind::Posture)];
        assert!(s.poll(0, &game(0), &due).is_none());
        assert!(s.poll(max_defer(), &game(0), &due).unwrap().bubble_only, "after the longest wait: the bubble only");
    }

    #[test]
    fn a_merged_group_is_insistent_if_any_member_is() {
        let mut s = scheduler();
        let due = [reminder(1, ReminderKind::Hydration), PendingReminder { tone: Tone::Insistent, ..reminder(2, ReminderKind::Eyes) }];
        assert_eq!(s.poll(0, &at_desk(), &due).unwrap().tone, Tone::Insistent);
    }

    #[test]
    fn reminders_that_pile_up_during_fullscreen_come_out_as_one_bubble() {
        let mut s = scheduler();
        let due = [reminder(1, ReminderKind::Eyes), reminder(2, ReminderKind::Hydration), reminder(3, ReminderKind::Movement)];
        assert!(s.poll(0, &game(0), &due).is_none());
        let shown = s.poll(0, &at_desk(), &due).unwrap();
        assert_eq!(shown.ids, vec![1, 2, 3]);
    }

    /// Simulated evening: the real engine and the scheduler run together over a game session.
    #[test]
    fn simulated_game_session_held_until_the_maximum_defer() {
        let g = guidelines();
        let eyes = u64::from(g.rules.eyes.interval_minutes.default) * MIN;
        let mut engine = Engine::new(&g, IntervalOverrides::default(), 0);
        let mut s = Scheduler::new(&g);

        // Desk work, then the game goes fullscreen two minutes before the eye reminder is due.
        let mut now = 0;
        while now < eyes - 2 * MIN {
            let due = engine.tick(now, &at_desk());
            assert!(s.poll(now, &at_desk(), &due).is_none());
            now += 30;
        }
        // From here until the maximum, nothing may appear, though the reminder is due from `eyes` on.
        // The defer clock starts when the scheduler first sees it (at `eyes`).
        let deadline = eyes + max_defer();
        while now < deadline {
            let due = engine.tick(now, &game(0));
            assert_eq!(due.is_empty(), now < eyes);
            assert!(s.poll(now, &game(0), &due).is_none(), "interrupted fullscreen at t={now}");
            now += 30;
        }
        // At the maximum it appears once, as a bubble only, and then not again.
        let due = engine.tick(now, &game(0));
        let first = s.poll(now, &game(0), &due).expect("due at the maximum defer");
        assert!(first.bubble_only);
        // The wait was long enough for water and movement to fall due too: one merged bubble, not three.
        assert_eq!(first.ids.len(), 3);
        for _ in 0..20 {
            now += 30;
            let due = engine.tick(now, &game(0));
            assert!(s.poll(now, &game(0), &due).is_none(), "overlap or repeat at t={now}");
        }
        // The player answers all of them: the next reminders are a full interval later.
        for id in &first.ids {
            engine.respond(*id, Response::Done, now);
        }
        s.close();
        let due = engine.tick(now + 1, &game(0));
        assert!(s.poll(now + 1, &game(0), &due).is_none());
    }

    #[test]
    fn simulated_game_session_ended_before_the_maximum_shows_in_full_at_exit() {
        let g = guidelines();
        let eyes = u64::from(g.rules.eyes.interval_minutes.default) * MIN;
        let mut engine = Engine::new(&g, IntervalOverrides::default(), 0);
        let mut s = Scheduler::new(&g);

        let mut now = 0;
        while now < eyes + 3 * MIN {
            let snapshot = if now >= eyes - 2 * MIN { game(0) } else { at_desk() };
            let due = engine.tick(now, &snapshot);
            assert!(s.poll(now, &snapshot, &due).is_none(), "interrupted at t={now}");
            now += 30;
        }
        // The game is closed: the held reminder appears in full, exactly once.
        let due = engine.tick(now, &at_desk());
        let out = s.poll(now, &at_desk(), &due).expect("released at exit");
        assert!(!out.bubble_only);
        assert_eq!(out.text, g.texts.eyes.normal);
        assert!(s.poll(now + 30, &at_desk(), &engine.tick(now + 30, &at_desk())).is_none());
    }
}
