//! Platform-appropriate locations for the books file, backups and settings.
//!
//! The desktop app must not write into the folder it was installed in: on Windows
//! that is often `C:\Program Files`, and on macOS the `.app` bundle is read-only.
//!
//! * Windows: `%APPDATA%\Bookself`
//! * macOS:   `~/Library/Application Support/Bookself`
//! * Linux:   `$XDG_DATA_HOME/bookself` or `~/.local/share/bookself`
//!
//! `BOOKSELF_DATA_DIR` overrides everything — used by tests, and by users who keep
//! their books on a pen drive or in a synced folder.

use std::path::PathBuf;

/// Folder name for the app on this platform (Linux convention is lowercase).
#[cfg(target_os = "linux")]
const APP_DIR: &str = "bookself";
#[cfg(not(target_os = "linux"))]
const APP_DIR: &str = "Bookself";

/// Where exported files land: `Bookself\exports`, beside the books rather than in the
/// folder the app was installed in, so backing up the data folder keeps the exports too.
pub fn exports_dir() -> PathBuf {
    let _ = ensure_dirs();
    data_dir().join("exports")
}

/// Root folder for user data (the books file and its backups).
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BOOKSELF_DATA_DIR") {
        return PathBuf::from(dir);
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(app_data) = std::env::var_os("APPDATA") {
            return PathBuf::from(app_data).join(APP_DIR);
        }
        if let Some(home) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(home)
                .join("AppData")
                .join("Roaming")
                .join(APP_DIR);
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join(APP_DIR);
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(xdg).join(APP_DIR);
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join(APP_DIR);
        }
    }

    // Last resort: the current directory. Never ideal, but never a panic either.
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Where backups live: `<data>/backups`.
pub fn backup_dir() -> PathBuf {
    data_dir().join("backups")
}

/// Settings/preferences folder (window size, last company opened, theme).
pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BOOKSELF_CONFIG_DIR") {
        return PathBuf::from(dir);
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(app_data) = std::env::var_os("APPDATA") {
            return PathBuf::from(app_data).join(APP_DIR);
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join(APP_DIR);
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join(APP_DIR);
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".config").join(APP_DIR);
        }
    }

    data_dir()
}

/// Create the data and backup folders if they do not exist yet.
pub fn ensure_dirs() -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::create_dir_all(backup_dir())?;
    Ok(())
}
