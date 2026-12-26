//! Offline-first safety net: timestamped backups, rotation and restore.
//!
//! Backups use SQLite's `VACUUM INTO`, which writes a consistent, fully
//! checkpointed copy of the database — even while the app is running. Never copy
//! a live `books.db` by hand: with WAL enabled the `-wal` file may hold recent
//! transactions, and a raw copy can miss them.

use crate::db;
use crate::error::{BookselfError, Result};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// How many backups to keep by default.
pub const DEFAULT_KEEP: usize = 10;

const PREFIX: &str = "books-";
const SUFFIX: &str = ".db";

/// Create a backup in `dir` and return its path.
///
/// The file name is `books-YYYY-MM-DD-HHMMSS.db`.
pub fn create(conn: &Connection, dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;

    let stamp = timestamp();
    let mut path = dir.join(format!("{PREFIX}{stamp}{SUFFIX}"));
    let mut attempt = 1;
    // Two backups in the same second must not collide.
    while path.exists() {
        path = dir.join(format!("{PREFIX}{stamp}-{attempt}{SUFFIX}"));
        attempt += 1;
        if attempt > 100 {
            return Err(BookselfError::validation(
                "could not find a free backup file name",
            ));
        }
    }

    // VACUUM INTO needs a literal path; SQLite escapes single quotes.
    let target = path.to_string_lossy().replace('\'', "''");
    conn.execute(&format!("VACUUM INTO '{target}'"), [])?;
    db::meta_set(conn, "last_backup_at", &db::now_iso())?;
    db::meta_set(conn, "last_backup_path", &path.to_string_lossy())?;
    Ok(path)
}

/// Delete the oldest backups beyond `keep`. Returns how many were removed.
pub fn rotate(dir: &Path, keep: usize) -> Result<usize> {
    let mut backups = list(dir)?;
    if backups.len() <= keep {
        return Ok(0);
    }
    // Newest last, so remove from the front.
    let remove_count = backups.len() - keep;
    let mut removed = 0;
    for path in backups.drain(..remove_count) {
        std::fs::remove_file(&path)?;
        removed += 1;
    }
    Ok(removed)
}

/// All backups in `dir`, oldest first.
pub fn list(dir: &Path) -> Result<Vec<PathBuf>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut backups: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(|name| name.starts_with(PREFIX) && name.ends_with(SUFFIX))
                    .unwrap_or(false)
        })
        .collect();
    backups.sort();
    Ok(backups)
}

/// Restore `backup` over `db_path`.
///
/// Safety first: the current file is copied aside as `books-before-restore-*.db`
/// in the database's folder, so a mistaken restore is always reversible.
pub fn restore(backup: &Path, db_path: &Path) -> Result<PathBuf> {
    if !backup.exists() {
        return Err(BookselfError::not_found(format!(
            "backup file not found: {}",
            backup.display()
        )));
    }

    // A quick sanity check that this is a SQLite database with our schema.
    {
        let conn = Connection::open(backup)?;
        let has_company: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'company'",
            [],
            |row| row.get(0),
        )?;
        if has_company == 0 {
            return Err(BookselfError::validation(
                "that file is not a Bookself backup (no company table)",
            ));
        }
    }

    let mut safety_copy = PathBuf::new();
    if db_path.exists() {
        let folder = db_path.parent().unwrap_or_else(|| Path::new("."));
        safety_copy = folder.join(format!("books-before-restore-{}{SUFFIX}", timestamp()));
        copy_or_busy(db_path, &safety_copy)?;
    }

    // WAL/SHM sidecars belong to the old file; leaving them behind corrupts state.
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", db_path.display()));
        if sidecar.exists() {
            std::fs::remove_file(sidecar)?;
        }
    }

    copy_or_busy(backup, db_path)?;
    Ok(safety_copy)
}

/// `std::fs::copy` with a message a shopkeeper can act on.
///
/// On Windows the books file is locked while the app has it open, so a restore
/// attempt fails with a sharing violation. That is not a bug the user can
/// understand from `Os { code: 32 }`, so it is translated here.
fn copy_or_busy(from: &Path, to: &Path) -> Result<()> {
    match std::fs::copy(from, to) {
        Ok(_) => Ok(()),
        Err(e) if is_file_locked(&e) => Err(BookselfError::validation(
            "the books file is open — close Bookself completely, then restore again",
        )),
        Err(e) => Err(BookselfError::Io(e)),
    }
}

fn is_file_locked(e: &std::io::Error) -> bool {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        return true;
    }
    // Windows: ERROR_SHARING_VIOLATION (32), ERROR_LOCK_VIOLATION (33).
    matches!(e.raw_os_error(), Some(32) | Some(33))
}

/// Human-readable size of a file, e.g. `1.4 MB`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[0])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

/// `2026-12-26T10:11:12Z` -> `2026-12-26-101112` (safe in file names on every OS).
fn timestamp() -> String {
    db::now_iso()
        .trim_end_matches('Z')
        .replace('T', "-")
        .replace(':', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(2048), "2.0 KB");
    }
}
