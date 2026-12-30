//! Is there a newer Bookself? One question, one answer, and nothing of the shop's in it.
//!
//! The window is offline by design, so this is the one place that talks to the internet -- and
//! it is kept small and boring on purpose: one `GET` for a file whose whole contents are three
//! numbers, no identifier, no book data, nothing on a timer that runs behind the shop's back.
//! What comes back is a version string; what the shop does about it is `m107`'s half of the
//! story, which downloads and swaps the program.
//!
//! The request goes through `curl`, which every Windows 10 and 11 machine already has. That
//! buys an HTTPS client with a certificate store the operating system keeps up to date -- for
//! no new dependency, no TLS code of ours, and no root certificates baked into the binary.

/// Where the newest release says what it is: a one-line file, so the check does not have to
/// parse a GitHub API document and cannot be rate-limited by one.
const VERSION_URL: &str =
    "https://github.com/GarvitRakhechaa/bookself/releases/latest/download/version.txt";

/// The page a shop opens when it would rather update by hand.
pub const RELEASE_PAGE: &str = "https://github.com/GarvitRakhechaa/bookself/releases/latest";

/// The version this build is. A tag names it; the window shows it.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// How long between two automatic checks: a day. Shorter and the window would ask GitHub more
/// often than a release can happen; longer and a shop waits a week for a fix it could have had.
pub const CHECK_EVERY: i64 = 24 * 60 * 60;

/// Where the shop's answer is kept, beside the language and the theme.
pub const KEY_AUTOMATIC: &str = "update_check";
/// When the window last finished asking, in unix seconds.
pub const KEY_CHECKED_AT: &str = "update_checked_at";

/// A version as three numbers.
///
/// Two-part and four-part tags are not versions this build can compare, and a number it cannot
/// read is never an update -- a truncated file must not be allowed to look like a new one.
pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let mut parts = text.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Is `latest` a version worth installing over `current`?
pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_version(current), parse_version(latest)) {
        (Some(now), Some(newest)) => newest > now,
        _ => false,
    }
}

/// What one check came back with. The three answers are kept apart because the Settings screen
/// says a different sentence for each -- "could not reach GitHub" and "this is the newest" must
/// not read the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// A newer version is out, and this is its number.
    Newer(String),
    /// This build is the newest there is.
    Current,
    /// The question could not be asked: no internet, no `curl`, a file somebody truncated.
    Unreachable,
}

/// Ask GitHub what the newest release is.
pub fn check() -> Outcome {
    let Some(text) = fetch(VERSION_URL) else {
        return Outcome::Unreachable;
    };
    let newest = text.trim().to_string();
    if parse_version(&newest).is_none() {
        return Outcome::Unreachable;
    }
    if is_newer(CURRENT, &newest) {
        Outcome::Newer(newest)
    } else {
        Outcome::Current
    }
}

/// Fetch a small text file.
///
/// `-f` turns a 404 into a failure instead of a page of HTML, `-S` keeps the error message, and
/// `--max-time` stops a hung request from keeping the thread alive for the rest of the evening.
fn fetch(url: &str) -> Option<String> {
    let mut command = std::process::Command::new("curl");
    command.args(["-sSfL", "--max-time", "8", url]);
    // No console window: a shopkeeper pressing "Check now" must not see a black box flash on
    // the counter screen.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// Open the releases page in whatever the machine reads web pages with.
///
/// The same `rundll32` route the printed bill takes: no `cmd.exe` in between, so nothing in the
/// URL is split or mangled. Fire and forget -- the window does not wait for a browser.
pub fn open_release_page() -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command.arg(RELEASE_PAGE);
    command.spawn().map(|_| ())
}

/// The clock as a shop's machine keeps it, in unix seconds. A clock set to 1970 is not worth an
/// error: the check simply falls due again.
pub fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs() as i64)
        .unwrap_or(0)
}

/// What the window knows about updates, and what the shop has said about them.
#[derive(Debug, Clone)]
pub struct Notice {
    /// The newer version, once a check has found one.
    pub available: Option<String>,
    /// True while a check is in the air.
    pub checking: bool,
    /// Unix seconds of the last check that finished; 0 when it never has.
    pub checked_at: i64,
    /// Whether the window looks by itself. On by default: a shop that has just installed this
    /// build has no other way of hearing about the next one.
    pub automatic: bool,
    /// True when the last check could not ask the question at all.
    pub unreachable: bool,
}

impl Default for Notice {
    fn default() -> Self {
        Self {
            available: None,
            checking: false,
            checked_at: 0,
            automatic: true,
            unreachable: false,
        }
    }
}

impl Notice {
    /// Is it time to look without being asked?
    pub fn due(&self, now: i64) -> bool {
        self.automatic
            && !self.checking
            && (self.checked_at == 0 || now - self.checked_at >= CHECK_EVERY)
    }

    /// Take the answer one check came back with, and the clock it came back at.
    pub fn settled(&mut self, outcome: Outcome, now: i64) {
        self.checking = false;
        self.checked_at = now;
        self.available = None;
        self.unreachable = false;
        match outcome {
            Outcome::Newer(version) => self.available = Some(version),
            Outcome::Current => {}
            Outcome::Unreachable => self.unreachable = true,
        }
    }
}

/// Whether the window looks on its own, read from `app_meta`. Anything other than a stored
/// `off` is `on`: a shop that never touched the setting wants to hear about fixes.
pub fn automatic_from(text: Option<&str>) -> bool {
    !matches!(text.map(str::trim), Some("off"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_three_numbers_and_nothing_else() {
        assert_eq!(parse_version("0.13.0"), Some((0, 13, 0)));
        assert_eq!(parse_version(" 0.13.0\n"), Some((0, 13, 0)));
        assert_eq!(parse_version("v0.13.0"), Some((0, 13, 0)));
        assert_eq!(parse_version("0.13"), None);
        assert_eq!(parse_version("0.13.0.1"), None);
        assert_eq!(parse_version("latest"), None);
        assert_eq!(parse_version("0.13.x"), None);
        assert_eq!(parse_version(""), None);
        // This build's own number has to be one the window can read, or it could never see an
        // update to itself.
        assert!(parse_version(CURRENT).is_some(), "{CURRENT}");
    }

    #[test]
    fn a_newer_version_is_newer_and_the_same_one_is_not() {
        assert!(is_newer("0.12.0", "0.13.0"));
        assert!(is_newer("0.12.9", "0.13.0"));
        assert!(is_newer("0.12.0", "0.12.1"));
        assert!(!is_newer("0.12.1", "0.12.0"));
        assert!(!is_newer("0.12.0", "0.12.0"));
        // A file somebody truncated is not an update, and neither is a downgrade dressed up.
        assert!(!is_newer("0.12.0", "0.13"));
        assert!(!is_newer("0.12.0", "banana"));
    }

    #[test]
    fn a_check_that_found_a_version_says_so_and_one_that_could_not_ask_says_that() {
        let mut notice = Notice::default();
        notice.settled(Outcome::Newer("0.13.0".to_string()), 500);
        assert_eq!(notice.available.as_deref(), Some("0.13.0"));
        assert!(!notice.checking && !notice.unreachable && notice.checked_at == 500);

        notice.settled(Outcome::Current, 900);
        assert_eq!(notice.available, None);
        assert!(
            !notice.unreachable,
            "up to date is not the same as unreachable"
        );

        notice.settled(Outcome::Unreachable, 1200);
        assert_eq!(notice.available, None);
        assert!(notice.unreachable);
    }

    #[test]
    fn the_check_falls_due_once_a_day_unless_the_shop_turned_it_off() {
        let never = Notice::default();
        assert!(never.due(1_000), "a window that has never looked, looks");

        let looked = Notice {
            checked_at: 1_000,
            ..Notice::default()
        };
        assert!(!looked.due(1_060), "a minute later is too soon");
        assert!(looked.due(1_000 + CHECK_EVERY), "a day later is due");

        let asking = Notice {
            checked_at: 1_000,
            checking: true,
            ..Notice::default()
        };
        assert!(
            !asking.due(1_000 + 10 * CHECK_EVERY),
            "not while one is in the air"
        );

        let off = Notice {
            checked_at: 1_000,
            automatic: false,
            ..Notice::default()
        };
        assert!(!off.due(1_000 + 10 * CHECK_EVERY), "off is off");
    }

    #[test]
    fn a_stored_choice_reads_back_and_an_odd_one_stays_on() {
        assert!(!automatic_from(Some("off")));
        assert!(!automatic_from(Some("  off ")));
        assert!(automatic_from(Some("on")));
        assert!(automatic_from(None));
        assert!(automatic_from(Some("")));
    }
}
