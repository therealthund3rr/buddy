// Local event log in SQLite. Pure about time: callers pass timestamps and "now", the module never
// reads the clock. A failure here is logged and swallowed: reminders must keep working without it.

mod migrations;

use chrono::{DateTime, NaiveDate, TimeZone};
use rusqlite::Connection;
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;

/// What happened. Stored as short text so the database stays readable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    /// A drink; `value` holds the millilitres.
    Drink,
    EyeBreak,
    MovementBreak,
    /// A guided stretching session that ran to its end.
    StretchSession,
    Postponed,
    Ignored,
    /// A posture or distance reminder was answered "Fatto"; the label says which.
    CameraReminderDone,
    /// One camera decision about posture; `value` is 1 for bad, 0 for fine.
    Posture,
    /// One camera decision about distance; `value` is the estimated centimetres.
    Distance,
    /// One camera decision about presence; `value` is 1 if someone was at the desk, 0 if not.
    Presence,
    /// How long analysing one frame took during calibration; `value` is milliseconds. A number, nothing else.
    CameraCost,
}

/// Counters for one local day.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct DayStats {
    pub drinks: u32,
    pub ml: f64,
    pub eye_breaks: u32,
    pub movement_breaks: u32,
    pub stretch_sessions: u32,
    pub postponed: u32,
    pub ignored: u32,
}

impl EventKind {
    /// The text stored in the `kind` column. Changing a value here orphans old rows.
    fn as_str(self) -> &'static str {
        match self {
            EventKind::Drink => "drink",
            EventKind::EyeBreak => "eye_break",
            EventKind::MovementBreak => "movement_break",
            EventKind::StretchSession => "stretch_session",
            EventKind::Postponed => "postponed",
            EventKind::Ignored => "ignored",
            EventKind::CameraReminderDone => "camera_reminder_done",
            EventKind::Posture => "posture",
            EventKind::Distance => "distance",
            EventKind::Presence => "presence",
            EventKind::CameraCost => "camera_cost",
        }
    }
}

/// The database, or nothing if it could not be opened (then every call does nothing).
pub struct Storage {
    conn: Mutex<Option<Connection>>,
}

impl Storage {
    /// Opens (creating and migrating) the database file. Never fails: on error it logs and
    /// returns a disabled storage.
    // `&Path` borrows the path: we only read it.
    pub fn open(path: &Path) -> Storage {
        // `.and_then` chains a second step that only runs if the first succeeded.
        let conn = Connection::open(path).and_then(|mut c| migrations::migrate(&mut c).map(|()| c));
        Storage::from_result(conn)
    }

    /// An in-memory database, for tests.
    #[cfg(test)]
    pub fn in_memory() -> Storage {
        let conn = Connection::open_in_memory().and_then(|mut c| migrations::migrate(&mut c).map(|()| c));
        Storage::from_result(conn)
    }

    fn from_result(conn: rusqlite::Result<Connection>) -> Storage {
        // `match` takes the success and error cases apart; the error is printed, then dropped.
        let conn = match conn {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("storage disabled: {e}");
                None
            }
        };
        // A `Mutex` lets several threads share the connection safely, one at a time.
        Storage { conn: Mutex::new(conn) }
    }

    /// Records one event at `ts` (unix seconds). Failures are logged, never returned.
    pub fn log_event(&self, ts: i64, kind: EventKind, rule_id: Option<u64>, value: Option<f64>, label: Option<&str>) {
        let result = self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO events (ts, kind, rule_id, value, label) VALUES (?1, ?2, ?3, ?4, ?5)",
                // SQLite integers are signed 64-bit: rule ids are stored as i64.
                rusqlite::params![ts, kind.as_str(), rule_id.map(|id| id as i64), value, label],
            )
            .map(|_| ())
        });
        // Only a real failure is reported; `Ok(None)` (disabled storage) stays quiet.
        if let Err(e) = result {
            eprintln!("storage: could not log event: {e}");
        }
    }

    /// Deletes every event from before the local day that contains `now`. Failures are logged, never returned.
    pub fn keep_only_today<Tz: TimeZone>(&self, now: DateTime<Tz>) {
        let Some((start, _)) = day_bounds(&now) else { return };
        if let Err(e) = self.with_conn(|conn| conn.execute("DELETE FROM events WHERE ts < ?1", [start]).map(|_| ())) {
            eprintln!("storage: could not delete old events: {e}");
        }
    }

    /// Counters for the local day that contains `now`. Returns zeros if storage is unavailable.
    // Generic over the time zone: production passes `Local`, tests pass a fixed offset.
    pub fn today_stats<Tz: TimeZone>(&self, now: DateTime<Tz>) -> DayStats {
        let Some((start, end)) = day_bounds(&now) else {
            eprintln!("storage: could not find the start of the local day");
            return DayStats::default();
        };
        let result = self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT kind, COUNT(*), COALESCE(SUM(value), 0) FROM events WHERE ts >= ?1 AND ts < ?2 GROUP BY kind",
            )?;
            let rows = stmt.query_map([start, end], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?, r.get::<_, f64>(2)?)))?;
            let mut stats = DayStats::default();
            for row in rows {
                let (kind, count, sum) = row?;
                match kind.as_str() {
                    "drink" => {
                        stats.drinks = count;
                        stats.ml = sum;
                    }
                    "eye_break" => stats.eye_breaks = count,
                    "movement_break" => stats.movement_breaks = count,
                    "stretch_session" => stats.stretch_sessions = count,
                    "postponed" => stats.postponed = count,
                    "ignored" => stats.ignored = count,
                    _ => {} // a kind written by a newer version: not ours to count
                }
            }
            Ok(stats)
        });
        match result {
            Ok(Some(stats)) => stats,
            // Disabled storage: quiet zeros.
            Ok(None) => DayStats::default(),
            Err(e) => {
                eprintln!("storage: could not read stats: {e}");
                DayStats::default()
            }
        }
    }

    /// Runs `f` on the connection. `Ok(None)` means there is no connection (disabled storage):
    /// nothing ran, and that is not an error, because it was already logged once at open.
    // `impl FnOnce(&Connection) -> ...`: any closure (inline function) taking the connection.
    // Generic `T` lets one helper serve both callers.
    fn with_conn<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> rusqlite::Result<Option<T>> {
        // If another thread panicked while holding the lock, the lock is "poisoned"; the data is
        // still fine for us, so we take it anyway instead of crashing.
        let guard = self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        // `.map(f)` runs the closure only when a connection exists; `transpose` flips
        // `Option<Result<T>>` into `Result<Option<T>>`.
        guard.as_ref().map(f).transpose()
    }
}

/// Unix seconds of local midnight at the start of `now`'s day and of the next day.
// `&DateTime<Tz>` borrows the value; `Option` because a local midnight can be skipped by a clock change.
fn day_bounds<Tz: TimeZone>(now: &DateTime<Tz>) -> Option<(i64, i64)> {
    let today = now.date_naive();
    let tomorrow = today.succ_opt()?; // `?` on an Option returns None early
    Some((first_instant(&now.timezone(), today)?, first_instant(&now.timezone(), tomorrow)?))
}

/// The first instant of `date` in zone `tz`. Where a clock change skips midnight, the first
/// hour that exists is used.
fn first_instant<Tz: TimeZone>(tz: &Tz, date: NaiveDate) -> Option<i64> {
    (0..4).find_map(|hour| tz.from_local_datetime(&date.and_hms_opt(hour, 0, 0)?).earliest()).map(|t| t.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    // Rome in winter: UTC+1. A fixed offset keeps day-boundary tests independent of the PC's timezone.
    fn rome() -> FixedOffset {
        FixedOffset::east_opt(3600).unwrap()
    }

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<FixedOffset> {
        rome().with_ymd_and_hms(y, mo, d, h, mi, s).unwrap()
    }

    fn log(st: &Storage, when: DateTime<FixedOffset>, kind: EventKind, value: Option<f64>) {
        st.log_event(when.timestamp(), kind, Some(1), value, None);
    }

    #[test]
    fn keeping_only_today_deletes_the_days_before_and_nothing_of_today() {
        let st = Storage::in_memory();
        log(&st, at(2026, 11, 9, 23, 59, 59), EventKind::Drink, Some(250.0));
        log(&st, at(2026, 11, 10, 0, 0, 0), EventKind::Drink, Some(100.0));
        log(&st, at(2026, 11, 10, 9, 0, 0), EventKind::EyeBreak, None);
        st.keep_only_today(at(2026, 11, 10, 12, 0, 0));
        assert_eq!(st.today_stats(at(2026, 11, 9, 12, 0, 0)), DayStats::default(), "yesterday is gone");
        let today = st.today_stats(at(2026, 11, 10, 12, 0, 0));
        assert_eq!((today.drinks, today.ml, today.eye_breaks), (1, 100.0, 1));
    }

    #[test]
    fn empty_day_is_all_zero() {
        let st = Storage::in_memory();
        assert_eq!(st.today_stats(at(2026, 11, 7, 12, 0, 0)), DayStats::default());
    }

    #[test]
    fn counts_every_kind_and_sums_ml() {
        let st = Storage::in_memory();
        let t = at(2026, 11, 7, 9, 0, 0);
        log(&st, t, EventKind::Drink, Some(250.0));
        log(&st, t, EventKind::Drink, Some(300.0));
        log(&st, t, EventKind::EyeBreak, None);
        log(&st, t, EventKind::MovementBreak, None);
        log(&st, t, EventKind::MovementBreak, None);
        log(&st, t, EventKind::StretchSession, None);
        log(&st, t, EventKind::Postponed, None);
        log(&st, t, EventKind::Ignored, None);
        log(&st, t, EventKind::Ignored, None);
        let s = st.today_stats(at(2026, 11, 7, 18, 0, 0));
        assert_eq!(s, DayStats { drinks: 2, ml: 550.0, eye_breaks: 1, movement_breaks: 2, stretch_sessions: 1, postponed: 1, ignored: 2 });
    }

    #[test]
    fn drink_without_value_counts_but_adds_no_ml() {
        let st = Storage::in_memory();
        log(&st, at(2026, 11, 7, 9, 0, 0), EventKind::Drink, None);
        let s = st.today_stats(at(2026, 11, 7, 10, 0, 0));
        assert_eq!((s.drinks, s.ml), (1, 0.0));
    }

    #[test]
    fn day_starts_at_local_midnight() {
        let st = Storage::in_memory();
        log(&st, at(2026, 11, 6, 23, 59, 59), EventKind::EyeBreak, None); // yesterday
        log(&st, at(2026, 11, 7, 0, 0, 0), EventKind::EyeBreak, None); // first second of today
        let s = st.today_stats(at(2026, 11, 7, 8, 0, 0));
        assert_eq!(s.eye_breaks, 1);
    }

    #[test]
    fn day_ends_at_next_local_midnight() {
        let st = Storage::in_memory();
        log(&st, at(2026, 11, 7, 23, 59, 59), EventKind::EyeBreak, None); // today
        log(&st, at(2026, 11, 8, 0, 0, 0), EventKind::EyeBreak, None); // tomorrow
        assert_eq!(st.today_stats(at(2026, 11, 7, 23, 59, 59)).eye_breaks, 1);
        assert_eq!(st.today_stats(at(2026, 11, 8, 0, 0, 0)).eye_breaks, 1);
    }

    #[test]
    fn boundary_follows_local_zone_not_utc() {
        // 00:30 Rome on the 7th is 23:30 UTC on the 6th: it belongs to the 7th for the user.
        let st = Storage::in_memory();
        log(&st, at(2026, 11, 7, 0, 30, 0), EventKind::Drink, Some(200.0));
        assert_eq!(st.today_stats(at(2026, 11, 7, 9, 0, 0)).drinks, 1);
        // Seen from UTC the same instant is still the 6th, so UTC's "7th" does not include it.
        let utc_day = FixedOffset::east_opt(0).unwrap().with_ymd_and_hms(2026, 11, 7, 9, 0, 0).unwrap();
        assert_eq!(st.today_stats(utc_day).drinks, 0);
    }

    #[test]
    fn broken_storage_is_silent() {
        // A directory is not a database file: opening fails, and every call must still be harmless.
        let st = Storage::open(&std::env::temp_dir());
        st.log_event(0, EventKind::Drink, None, Some(1.0), None);
        assert_eq!(st.today_stats(at(2026, 11, 7, 9, 0, 0)), DayStats::default());
    }

    #[test]
    fn disabled_storage_reports_no_error_it_just_does_nothing() {
        // `Ok(None)` means "no connection, nothing ran": callers must not log it as a failure.
        let st = Storage::open(&std::env::temp_dir());
        assert!(matches!(st.with_conn(|_| Ok(1)), Ok(None)));
        let working = Storage::in_memory();
        assert!(matches!(working.with_conn(|_| Ok(1)), Ok(Some(1))));
    }

    #[test]
    fn stores_rule_id_and_label() {
        let st = Storage::in_memory();
        st.log_event(at(2026, 11, 7, 9, 0, 0).timestamp(), EventKind::Drink, Some(42), Some(250.0), Some("glass"));
        let guard = st.conn.lock().unwrap();
        let conn = guard.as_ref().unwrap();
        let row: (i64, String, Option<i64>, Option<f64>, Option<String>) = conn
            .query_row("SELECT ts, kind, rule_id, value, label FROM events", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap();
        assert_eq!(row, (at(2026, 11, 7, 9, 0, 0).timestamp(), "drink".into(), Some(42), Some(250.0), Some("glass".into())));
    }
}
