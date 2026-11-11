// Schema versioning: `PRAGMA user_version` is an integer SQLite keeps inside the database file.
// Each entry of MIGRATIONS upgrades the schema by one version; the runner applies the missing ones.

use rusqlite::Connection;

// A `&[&str]` is a borrowed list of borrowed strings; `const` data lives for the whole program.
// Index 0 takes a database from version 0 (empty) to 1, index 1 from 1 to 2, and so on.
// Only numbers and short text: no column can hold image data.
const MIGRATIONS: &[&str] = &["
    CREATE TABLE events (
        id      INTEGER PRIMARY KEY,
        ts      INTEGER NOT NULL,   -- unix seconds, UTC
        kind    TEXT    NOT NULL,
        rule_id INTEGER,            -- the reminder this event answers, if any
        value   REAL,               -- e.g. millilitres for a drink
        label   TEXT                -- short free text
    );
    CREATE INDEX events_ts ON events (ts);
"];

/// Brings `conn` to the newest schema. Each step runs in a transaction together with the
/// version bump, so a crash halfway leaves the database at a consistent older version.
// `&mut Connection`: a mutable borrow, needed because starting a transaction changes the connection.
// `rusqlite::Result<()>` is `Result<(), rusqlite::Error>`.
pub fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let current = conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? as usize;
    if current > MIGRATIONS.len() {
        // The file was written by a newer Buddy. Running on it could corrupt it, so refuse
        // with a "schema" error (SQLite's own code for a schema that does not match) and a message.
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_SCHEMA),
            Some(format!("database version {current} is newer than this app knows ({})", MIGRATIONS.len())),
        ));
    }
    // `[current..]` is a slice: a borrowed view of the migrations not yet applied.
    for (offset, sql) in MIGRATIONS[current..].iter().enumerate() {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (current + offset + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(conn: &Connection) -> i64 {
        conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn empty_db_migrates_to_latest() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(version(&conn), 0);
        migrate(&mut conn).unwrap();
        assert_eq!(version(&conn), MIGRATIONS.len() as i64);
        conn.execute("INSERT INTO events (ts, kind) VALUES (1, 'drink')", []).unwrap();
    }

    #[test]
    fn migrating_twice_keeps_data() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        conn.execute("INSERT INTO events (ts, kind) VALUES (1, 'drink')", []).unwrap();
        migrate(&mut conn).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn database_from_a_newer_app_is_rejected() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", MIGRATIONS.len() as i64 + 1).unwrap();
        assert!(migrate(&mut conn).is_err());
    }

    #[test]
    fn no_column_can_hold_image_data() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let mut stmt = conn.prepare("SELECT type FROM pragma_table_info('events')").unwrap();
        let types: Vec<String> = stmt.query_map([], |r| r.get(0)).unwrap().map(|t| t.unwrap()).collect();
        assert!(types.iter().all(|t| matches!(t.as_str(), "INTEGER" | "TEXT" | "REAL")), "{types:?}");
    }
}
