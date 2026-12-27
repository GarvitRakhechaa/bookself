//! The crash log: a file on disk, found again, with the message inside.
//!
//! The env override keeps this away from real books, and this is its own test binary,
//! so setting it cannot race with the other suites.

#![cfg(feature = "gui")]

use bookself_app::diagnostics;
use std::path::PathBuf;

#[test]
fn a_note_is_written_where_the_settings_screen_looks() {
    let dir: PathBuf = std::env::temp_dir().join(format!("bookself-notes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("BOOKSELF_DATA_DIR", &dir);

    let path = diagnostics::note_now("a test note").expect("a note on disk");
    assert!(path.exists(), "note missing at {}", path.display());

    let logs = diagnostics::log_dir();
    assert_eq!(path.parent(), Some(logs.as_path()));

    let body = std::fs::read_to_string(&path).expect("readable");
    assert!(body.contains("a test note"), "{body}");
    assert!(body.contains(env!("CARGO_PKG_VERSION")), "{body}");

    let found = diagnostics::crash_logs();
    assert!(found.contains(&path), "{found:?}");

    let _ = std::fs::remove_dir_all(&dir);
}
