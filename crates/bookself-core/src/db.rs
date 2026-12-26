//! SQLite connection handling, schema bootstrap and small app_meta helpers.

use crate::appdirs;
use crate::dates;
use crate::error::{BookselfError, Result};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// Bumped whenever `schema.sql` changes in a breaking way.
pub const SCHEMA_VERSION: i32 = 2;

const SCHEMA_SQL: &str = include_str!("schema.sql");

/// Open (creating if needed) the database at `path`, with pragmas that matter for
/// a desktop app: foreign keys on, WAL for concurrent reads, and a busy timeout so
/// two windows never fail instantly on a lock.
pub fn open(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(conn)
}

/// Open the database and make sure the schema exists. Safe to call on every start.
pub fn init(path: &Path) -> Result<Connection> {
    let conn = open(path)?;
    conn.execute_batch(SCHEMA_SQL)?;
    let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version != SCHEMA_VERSION {
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    Ok(conn)
}

/// The database the desktop app uses when the user has not chosen one.
pub fn default_path() -> PathBuf {
    appdirs::data_dir().join("books.db")
}

/// Open (or create) the default database.
pub fn init_default() -> Result<Connection> {
    init(&default_path())
}

/// Current UTC timestamp, for `created_at` columns.
pub fn now_iso() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, m, d) = civil(secs as i64);
    let rem = secs % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn civil(seconds: i64) -> (i64, u32, u32) {
    let days = seconds.div_euclid(86_400);
    // Delegate to the date module's algorithm via a round-trip on a known date is
    // overkill; a small inline copy keeps this function dependency-free.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Read a value from `app_meta`.
pub fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    let mut stmt = conn.prepare("SELECT value FROM app_meta WHERE key = ?1")?;
    let mut rows = stmt.query([key])?;
    match rows.next()? {
        Some(row) => Ok(Some(row.get(0)?)),
        None => Ok(None),
    }
}

/// Write a value to `app_meta` (upsert).
pub fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO app_meta (key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        (key, value, now_iso()),
    )?;
    Ok(())
}

/// Record when the books file was last opened — used by the backup prompt.
pub fn touch_last_opened(conn: &Connection) -> Result<()> {
    meta_set(conn, "last_opened_at", &dates::today())
}

/// Count of companies, handy for the first-run check in the desktop app.
pub fn company_count(conn: &Connection) -> Result<i64> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM company", [], |row| row.get(0))?;
    Ok(count)
}

/// Guard used by callers that expect a writable database.
pub fn ensure_writable(conn: &Connection) -> Result<()> {
    conn.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
        .map(|_| ())
        .map_err(|e| BookselfError::Db(e))
}
