//! A note on disk when the window dies.
//!
//! A shopkeeper does not read a console, and a window that vanishes leaves nothing to
//! report. So the app installs a panic hook that writes one small text file per crash
//! under `<data>/logs` -- the message, the place, the version -- and then lets the
//! default hook print as usual. Nothing is sent anywhere: the file stays on the machine
//! with the books, and the Settings screen can open the folder.

use bookself_core::appdirs;
use std::path::PathBuf;

/// `<data>/logs`, created if missing.
pub fn log_dir() -> PathBuf {
    let _ = appdirs::ensure_dirs();
    appdirs::data_dir().join("logs")
}

/// The crash logs, newest first. Empty when nothing has ever crashed -- the usual case.
pub fn crash_logs() -> Vec<PathBuf> {
    let mut logs: Vec<PathBuf> = std::fs::read_dir(log_dir())
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("log"))
                .collect()
        })
        .unwrap_or_default();
    logs.sort();
    logs.reverse();
    logs
}

/// Write a file per panic. Call this once, before the window opens.
pub fn install_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = match info.payload().downcast_ref::<&str>() {
            Some(text) => (*text).to_string(),
            None => match info.payload().downcast_ref::<String>() {
                Some(text) => text.clone(),
                None => "no message".to_string(),
            },
        };
        let place = info
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "unknown".to_string());
        if let Ok(path) = write_note(&message, &place) {
            eprintln!("Bookself wrote a crash log to {}", path.display());
        }
        previous(info);
    }));
}

/// Write a note on demand, so the crash-log folder can be shown working without
/// waiting for something to go wrong.
pub fn note_now(message: &str) -> std::io::Result<PathBuf> {
    write_note(message, "the settings screen")
}

fn write_note(message: &str, place: &str) -> std::io::Result<PathBuf> {
    let dir = log_dir();
    std::fs::create_dir_all(&dir)?;
    let stamp: String = bookself_core::db::now_iso()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect();
    let path = dir.join(format!("crash-{stamp}.log"));
    let body = format!(
        "Bookself crash log\n\
         written: {written}\n\
         version: {version}\n\
         place:   {place}\n\
         message: {message}\n\
         \n\
         The books file is where you left it. Backups are here:\n  {backups}\n",
        written = bookself_core::db::now_iso(),
        version = env!("CARGO_PKG_VERSION"),
        backups = appdirs::backup_dir().display(),
    );
    std::fs::write(&path, body)?;
    Ok(path)
}
