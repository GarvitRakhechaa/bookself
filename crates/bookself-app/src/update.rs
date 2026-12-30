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

use bookself_core::appdirs;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Where the newest release says what it is: a one-line file, so the check does not have to
/// parse a GitHub API document and cannot be rate-limited by one.
fn version_url() -> String {
    format!("{}/latest/download/version.txt", base())
}

/// Where releases are read from.
///
/// The project's own releases, unless `BOOKSELF_UPDATE_BASE` names somewhere else. That
/// override exists so the updater can be tried against a folder on this machine --
/// `BOOKSELF_UPDATE_BASE=file:///C:/Dev/fake` with the same shape GitHub uses -- before there
/// is a release to try it against. It is a test hook and not a way around the check: the
/// checksum is read from the same place the program came from, so a folder can only install a
/// file that its own `SHA256SUMS` vouches for.
fn base() -> String {
    std::env::var("BOOKSELF_UPDATE_BASE")
        .ok()
        .map(|base| base.trim().trim_end_matches('/').to_string())
        .filter(|base| !base.is_empty())
        .unwrap_or_else(|| RELEASES.to_string())
}

/// The page a shop opens when it would rather update by hand.
pub const RELEASE_PAGE: &str = "https://github.com/GarvitRakhechaa/bookself/releases/latest";

/// Where the downloads hang off. One place, so both URLs cannot drift apart.
const RELEASES: &str = "https://github.com/GarvitRakhechaa/bookself/releases";

/// The program, under the same name in every release: the updater in a shop's old copy has
/// to know where to look without being told a new file name each time.
pub const ASSET: &str = "Bookself.exe";

/// The checksums for one release, written beside the program by the release job.
pub const SUMS: &str = "SHA256SUMS";

/// The release's own "what's new": the section of the changelog this release cut out and
/// published beside the program, so the window can say what is coming before it restarts the
/// shop (m110).
pub const NOTES: &str = "whatsnew.txt";

/// How many lines of it the window shows. More than a handful is a page, and a page in a popup
/// is a thing nobody reads at a counter.
pub const NOTES_MOST: usize = 8;

/// How many characters one line keeps.
pub const NOTE_WIDE: usize = 110;

/// How long the window waits before it restarts by itself, in seconds. Long enough to read two
/// lines and press Later with a bill half typed, short enough that nobody wonders whether the
/// press did anything.
pub const RESTART_AFTER: f64 = 10.0;

/// Where the version the program has just moved to is noted, so the new copy can say so
/// once when it opens (m107).
pub const KEY_JUST_UPDATED: &str = "update_just_updated";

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
    let Some(text) = fetch(&version_url()) else {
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
    hidden(&mut command);
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// Keep a console program from flashing a black box on the counter screen: `curl` is a
/// console program, and a shopkeeper pressing a button must not see one appear and vanish.
fn hidden(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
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
    /// The version this window has just been replaced by, read once at start and kept for
    /// the session so the shop sees the news exactly once (m107).
    pub updated_to: Option<String>,
}

impl Default for Notice {
    fn default() -> Self {
        Self {
            available: None,
            checking: false,
            checked_at: 0,
            automatic: true,
            unreachable: false,
            updated_to: None,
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

/// What the window knows about updating, in one place: the answer to the last check and the
/// state of the last download.
///
/// The two are kept together because the Settings row needs both, and a screen that asks for
/// two more arguments for one row is a screen whose call site stops being readable (m107).
#[derive(Debug, Clone, Default)]
pub struct Updates {
    pub notice: Notice,
    pub install: Install,
}

/// Whether the window looks on its own, read from `app_meta`. Anything other than a stored
/// `off` is `on`: a shop that never touched the setting wants to hear about fixes.
pub fn automatic_from(text: Option<&str>) -> bool {
    !matches!(text.map(str::trim), Some("off"))
}

/// Where a download is kept while it is being checked: beside the books, in a folder of its
/// own, so a half-finished file never sits next to the shop's program.
pub fn staging_dir() -> PathBuf {
    appdirs::data_dir().join("updates")
}

/// The address of one file in one release. The tag carries the `v`; the file name does not
/// carry the version, because the copy doing the asking is older than the answer.
pub fn asset_url(version: &str, name: &str) -> String {
    format!("{}/download/v{version}/{name}", base())
}

/// How big the file on the other end says it is, so the progress line can say a share and
/// not only a count of bytes. `-I` asks for the headers and stops; a redirect is followed,
/// and the last answer is the file's own (the redirect's length is not the file's).
fn content_length(url: &str) -> Option<u64> {
    let mut command = std::process::Command::new("curl");
    command.args(["-sSfIL", "--max-time", "8", url]);
    hidden(&mut command);
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    text.lines()
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.trim().eq_ignore_ascii_case("content-length") {
                value.trim().parse::<u64>().ok()
            } else {
                None
            }
        })
        // The last one wins: a redirect answers with its own headers first, and the file's
        // own `content-length` is in the block after it.
        .next_back()
}

/// The checksum the release published for one file. `sha256sum` writes one line per file,
/// `<hex>` two spaces `<name>`, and marks a file it read in binary mode with a `*` in front
/// of the name -- which is what the Windows job produces.
pub fn expected_sha(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hex, rest) = line.trim().split_once(char::is_whitespace)?;
        let rest = rest.trim_start().trim_start_matches('*');
        let looks_like_sha = hex.len() == 64 && hex.chars().all(|digit| digit.is_ascii_hexdigit());
        if looks_like_sha && rest == name {
            Some(hex.to_ascii_lowercase())
        } else {
            None
        }
    })
}

/// The checksum of a file, read in pieces so a twelve-megabyte download is not held in memory
/// beside the copy that is already on disk.
fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    sha256_of_reader(&mut file)
}

fn sha256_of_reader(reader: &mut dyn Read) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// What the download thread has to say, one word at a time.
#[derive(Debug, Clone)]
pub enum Word {
    /// Some bytes have arrived. `total` is whatever the other end said the file weighs.
    Progress { got: u64, total: Option<u64> },
    /// The file arrived, and it is the file that was published. This is where it is.
    Verified(PathBuf),
    /// Nothing to install, and why.
    Failed(Failure),
}

/// Why a download ended without a program to start.
#[derive(Debug, Clone)]
pub enum Failure {
    /// Nothing came back: no internet, no `curl`, or no such file in the release.
    Unreachable,
    /// Something came back, but not the file the release published.
    Checksum,
    /// The right file arrived; this computer would not let it take the old one's place.
    Local(String),
}

/// Fetch the program for `version` into `folder`, check it against the checksums the same
/// release published, and leave it there under the name the shop's copy has to be.
///
/// The download is done by `curl`, which is on every Windows 10 and 11 machine, and the
/// thread polling it tells the window how far it has got. A file that fails its own check is
/// deleted, not kept: a half-right program on disk is worse than no program at all.
pub fn download(
    version: &str,
    folder: &Path,
    on: &mut dyn FnMut(Word),
) -> Result<PathBuf, Failure> {
    std::fs::create_dir_all(folder).map_err(|error| Failure::Local(error.to_string()))?;
    let url = asset_url(version, ASSET);
    let part = folder.join("Bookself.exe.part");
    let ready = folder.join(ASSET);
    let _ = std::fs::remove_file(&part);
    let _ = std::fs::remove_file(&ready);

    let total = content_length(&url);
    let mut command = std::process::Command::new("curl");
    command
        .args(["-sSfL", "--max-time", "600", "-o"])
        .arg(&part)
        .arg(&url);
    hidden(&mut command);
    let mut child = command.spawn().map_err(|_| Failure::Unreachable)?;

    loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let got = std::fs::metadata(&part).map(|file| file.len()).unwrap_or(0);
        on(Word::Progress { got, total });
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(Failure::Unreachable),
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                return Err(Failure::Unreachable);
            }
        }
    }

    let sums = fetch(&asset_url(version, SUMS)).ok_or(Failure::Unreachable)?;
    let expected = expected_sha(&sums, ASSET).ok_or(Failure::Checksum)?;
    let found = sha256_of(&part).map_err(|error| Failure::Local(error.to_string()))?;
    if found != expected {
        // Same name, different file: a broken download, or something in the middle of it.
        // Either way nothing on this machine is replaced.
        let _ = std::fs::remove_file(&part);
        return Err(Failure::Checksum);
    }
    std::fs::rename(&part, &ready).map_err(|error| Failure::Local(error.to_string()))?;
    Ok(ready)
}

/// The version's own "what's new", one line per point, as the popup shows it (m110).
///
/// `None` when the release did not publish the file: an update with no notes is still an
/// update, and a popup that says only "0.13.0 is here" is better than one that says nothing is
/// happening. These lines are the release's data and not the window's words, so they are shown
/// as the release wrote them; the label above them is the one that is translated.
pub fn notes(version: &str) -> Option<Vec<String>> {
    let text = fetch(&asset_url(version, NOTES))?;
    let lines = clean_notes(&text);
    if lines.is_empty() {
        None
    } else {
        Some(lines)
    }
}

/// A changelog section turned into popup lines: headings stay, bullets lose their dashes,
/// emphasis loses its stars, and nothing is longer than [`NOTE_WIDE`] characters -- a wide line
/// in a narrow window is a line the shop cannot read.
pub fn clean_notes(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let line = line.trim_start_matches(['-', '*', ' ', '#']);
        let line = line.replace("**", "").replace("__", "").replace('`', "");
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        lines.push(cut(line, NOTE_WIDE));
        if lines.len() == NOTES_MOST {
            break;
        }
    }
    lines
}

/// One line, cut at a word when it has to be cut at all.
fn cut(line: &str, wide: usize) -> String {
    if line.chars().count() <= wide {
        return line.to_string();
    }
    // Three characters for the dots, so the line is still no wider than the window asked for.
    let kept: String = line.chars().take(wide.saturating_sub(3)).collect();
    format!("{}...", kept.trim_end())
}

/// Is this program a copy the shop starts, or a `cargo run` build under `target\`? Replacing
/// the build would break the next `cargo build` and change nothing the shop sees, so the
/// updater only ever writes over the copy somebody actually starts.
pub fn installed_copy() -> bool {
    match std::env::current_exe() {
        Ok(exe) => !exe
            .components()
            .any(|part| part.as_os_str().eq_ignore_ascii_case("target")),
        Err(_) => false,
    }
}

/// The name the running program is moved aside to while the new one takes its place. Windows
/// will not let a running file be overwritten, but it will let it be renamed.
pub fn set_aside(exe: &Path) -> PathBuf {
    exe.with_extension("old.exe")
}

/// Put the checked file where Bookself starts from, and hand back the path to start.
///
/// If the new file cannot be copied in, the old one is put back where it was: a shop must not
/// be left without a program because an update half happened.
pub fn swap(checked: &Path) -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let aside = set_aside(&exe);
    let _ = std::fs::remove_file(&aside);
    std::fs::rename(&exe, &aside)?;
    if let Err(error) = std::fs::copy(checked, &exe) {
        let _ = std::fs::rename(&aside, &exe);
        return Err(error);
    }
    Ok(exe)
}

/// Throw away the copy an update left behind. Called once as the window starts: a file that
/// an update that has only just happened still has open fails quietly, and the next start
/// tries again.
pub fn clean_up() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(set_aside(&exe));
    }
}

/// A download as the window knows it: how far along, and what came of it.
#[derive(Debug, Clone, Default)]
pub struct Install {
    /// True while the file is coming down.
    pub busy: bool,
    /// Bytes on disk so far.
    pub got: u64,
    /// The whole file's size, when the other end said.
    pub total: Option<u64>,
    /// Where the checked file is, once it is checked.
    pub ready: Option<PathBuf>,
    /// Why there is nothing to install.
    pub failed: Option<Failure>,
}

impl Install {
    /// The shop pressed the button.
    pub fn start(&mut self) {
        *self = Install {
            busy: true,
            ..Install::default()
        };
    }

    pub fn progress(&mut self, got: u64, total: Option<u64>) {
        self.got = got;
        if total.is_some() {
            self.total = total;
        }
    }

    pub fn verified(&mut self, path: PathBuf) {
        self.busy = false;
        self.ready = Some(path);
    }

    pub fn failed(&mut self, failure: Failure) {
        self.busy = false;
        self.failed = Some(failure);
    }

    /// How far along, as a share, when the size of the file is known.
    pub fn percent(&self) -> Option<u64> {
        let total = self.total?;
        if total == 0 {
            return None;
        }
        Some((self.got.saturating_mul(100) / total).min(100))
    }

    /// "5.1 / 12.0 MB", or only the first half when the other end never said how big the file
    /// is. No words in it: both languages read the same numbers.
    pub fn so_far(&self) -> String {
        fn megabytes(bytes: u64) -> String {
            format!("{:.1}", bytes as f64 / (1024.0 * 1024.0))
        }
        match self.total {
            Some(total) => format!("{} / {} MB", megabytes(self.got), megabytes(total)),
            None => format!("{} MB", megabytes(self.got)),
        }
    }
}

/// The popup's own clock: how long until the window replaces itself, and whether the shop has
/// asked it to wait (m110).
///
/// It is kept out of [`Install`] because it is the window's time, not the download's state: the
/// thread that fetches a file knows nothing about the shop that is half way through a bill.
#[derive(Debug, Clone, Default)]
pub struct Popup {
    /// The shop pressed Later, or there is nothing counting: no restart by itself this run.
    pub later: bool,
    /// When the clock runs out, in the window's own seconds.
    pub restart_at: Option<f64>,
}

impl Popup {
    /// Start counting from `now`.
    pub fn start(&mut self, now: f64) {
        self.later = false;
        self.restart_at = Some(now + RESTART_AFTER);
    }

    /// How many seconds are left, rounded up, or `None` when nothing is counting.
    pub fn left(&self, now: f64) -> Option<u64> {
        let ends = self.restart_at?;
        Some((ends - now).max(0.0).ceil() as u64)
    }

    /// Is it time?
    pub fn due(&self, now: f64) -> bool {
        matches!(self.restart_at, Some(ends) if now >= ends)
    }

    /// The shop said later, or the file is already in hand and nothing more should happen by
    /// itself.
    pub fn wait(&mut self) {
        self.later = true;
        self.restart_at = None;
    }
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
    fn the_notes_are_the_release_lines_and_not_its_markup() {
        let section = [
            "## [0.13.0] - 2026-12-30",
            "",
            "- **A5** paper, half the sheet",
            "- `print all` of a day in one file",
            "",
            "### Fixed",
            "- nothing",
        ]
        .join("\n");
        let lines = clean_notes(&section);
        assert_eq!(
            lines,
            vec![
                "[0.13.0] - 2026-12-30",
                "A5 paper, half the sheet",
                "print all of a day in one file",
                "Fixed",
                "nothing",
            ]
        );
        assert_eq!(NOTES, "whatsnew.txt");
        assert!(asset_url("0.13.0", NOTES).ends_with("/download/v0.13.0/whatsnew.txt"));
    }

    #[test]
    fn a_long_note_is_cut_and_a_short_one_is_left_alone() {
        let short = "A5 paper";
        assert_eq!(cut(short, NOTE_WIDE), short);
        let long = "x".repeat(NOTE_WIDE + 40);
        let kept = cut(&long, NOTE_WIDE);
        assert!(kept.chars().count() <= NOTE_WIDE, "{kept}");
        assert!(kept.ends_with("..."));
        // A release that publishes nothing but blank lines is a release with no notes, not a
        // popup with an empty heading.
        assert!(clean_notes("\n\n   \n").is_empty());
        assert!(clean_notes("").is_empty());
        let many: String = (0..NOTES_MOST + 5)
            .map(|n| format!("- line {n}\n"))
            .collect();
        assert_eq!(clean_notes(&many).len(), NOTES_MOST);
    }

    #[test]
    fn the_countdown_runs_out_and_later_stops_it() {
        let mut popup = Popup::default();
        assert_eq!(popup.left(0.0), None);
        assert!(!popup.due(0.0), "nothing counting is never due");
        popup.start(100.0);
        assert_eq!(popup.left(100.0), Some(RESTART_AFTER as u64));
        assert_eq!(popup.left(100.0 + RESTART_AFTER - 0.5), Some(1));
        assert!(!popup.due(100.0 + RESTART_AFTER - 0.1));
        assert!(popup.due(100.0 + RESTART_AFTER));
        popup.wait();
        assert!(popup.later);
        assert!(!popup.due(1_000.0), "later means later");
        // Nothing negative is shown when a frame arrives after the clock has run out.
        let mut late = Popup::default();
        late.start(0.0);
        assert_eq!(late.left(9_999.0), Some(0));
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
    fn a_download_is_asked_of_its_own_release_and_not_of_the_newest_one() {
        let program = asset_url("0.13.0", ASSET);
        assert!(
            program.ends_with("/download/v0.13.0/Bookself.exe"),
            "{program}"
        );
        assert!(asset_url("0.13.0", SUMS).ends_with("/download/v0.13.0/SHA256SUMS"));
        // `latest` would hand the window the same file it has already been told about, or a
        // newer one whose checksum nobody has read.
        assert!(!program.contains("/latest/"), "{program}");
        // `BOOKSELF_UPDATE_BASE` is the one thing allowed to point this elsewhere, and only a
        // machine trying the updater out has it set.
        if std::env::var_os("BOOKSELF_UPDATE_BASE").is_none() {
            assert_eq!(
                program,
                "https://github.com/GarvitRakhechaa/bookself/releases/download/v0.13.0/Bookself.exe"
            );
            assert_eq!(
                version_url(),
                "https://github.com/GarvitRakhechaa/bookself/releases/latest/download/version.txt"
            );
        }
    }

    #[test]
    fn the_checksums_file_is_read_for_the_one_name_the_window_wants() {
        // The line `sha256sum` writes for an executable on Windows: hex, two spaces, a `*`
        // marker, then the name.
        let sums = concat!(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  Other.exe\n",
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD *Bookself.exe\n",
        );
        assert_eq!(
            expected_sha(sums, ASSET).as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
            "an upper-case sum is the same sum"
        );
        assert_eq!(
            expected_sha(sums, "Other.exe").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(expected_sha(sums, "Nothing.exe"), None);
        // A short line, a line with no name, and a name that only looks like ours.
        assert_eq!(expected_sha("abcd  Bookself.exe\n", ASSET), None);
        assert_eq!(expected_sha("banana\n", ASSET), None);
        assert_eq!(expected_sha("", ASSET), None);
    }

    #[test]
    fn the_hash_is_the_one_every_implementation_has_to_match() {
        // The published SHA-256 of "abc": the first vector in the standard. If this ever
        // stops matching, nothing the window downloads can be trusted again.
        let mut abc = b"abc".as_slice();
        assert_eq!(
            sha256_of_reader(&mut abc).unwrap_or_default(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let mut nothing = b"".as_slice();
        assert_eq!(
            sha256_of_reader(&mut nothing).unwrap_or_default(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn the_bar_says_a_share_only_when_the_size_is_known() {
        let mut install = Install::default();
        assert_eq!(install.percent(), None, "nothing asked, nothing to show");

        install.start();
        assert!(install.busy);
        assert_eq!(install.percent(), None, "a size nobody said");

        install.progress(1024 * 1024, None);
        assert_eq!(install.percent(), None);
        assert_eq!(install.so_far(), "1.0 MB");

        install.progress(6 * 1024 * 1024, Some(12 * 1024 * 1024));
        assert_eq!(install.percent(), Some(50));
        assert_eq!(install.so_far(), "6.0 / 12.0 MB");

        // A server that sends more than it promised must not read as more than done.
        install.progress(20 * 1024 * 1024, Some(12 * 1024 * 1024));
        assert_eq!(install.percent(), Some(100));

        install.verified(PathBuf::from("C:\\updates\\Bookself.exe"));
        assert!(!install.busy);
        assert!(install.ready.is_some());

        install.failed(Failure::Checksum);
        assert!(!install.busy);
        assert!(matches!(install.failed, Some(Failure::Checksum)));
    }

    #[test]
    fn the_running_program_is_moved_aside_and_not_overwritten() {
        // Windows will not let a running file be replaced, so the updater renames it first.
        let exe = Path::new("C:\\Apps\\Bookself.exe");
        assert_eq!(set_aside(exe), Path::new("C:\\Apps\\Bookself.old.exe"));
        // A copy that was never installed is named with what it is.
        assert!(!set_aside(exe)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .eq_ignore_ascii_case("Bookself.exe"));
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
