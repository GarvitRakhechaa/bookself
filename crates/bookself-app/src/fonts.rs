//! The Devanagari font the Hindi UI borrows from the machine.
//!
//! egui's own fonts carry no Devanagari glyphs, so Hindi text would draw as boxes. Rather
//! than ship a quarter of a megabyte of Noto in the installer, the window looks for a font
//! the machine already has -- Windows ships Nirmala UI and Mangal, most Linux desktops ship
//! a Noto or Lohit Devanagari, macOS ships Devanagari Sangam -- and adds it as the **last
//! fallback**, so Latin text keeps egui's own face and only the Devanagari characters fall
//! through to it.
//!
//! **The folder is scanned, not a list of file names guessed at.** A Windows answer of
//! "Nirmala.ttf is not there" is common enough (an LTSC image, a machine where only Mangal
//! or Aparajita is installed, a font installed for one user only) that naming three paths
//! would quietly switch the Hindi option off. So the folders are read, every font file is
//! ranked by what its name says, and the best one wins -- deterministically, because the
//! sort is by rank and then by name.
//!
//! Three consequences, all deliberate:
//!
//! * **Nothing is bundled.** The installer stays the size it was.
//! * **A machine with no such font keeps the Hindi option switched off**, with the reason
//!   on the Settings screen, instead of showing a screenful of boxes.
//! * **`BOOKSELF_FONT` wins.** Point it at any `.ttf`/`.otf`/`.ttc` path and that file is
//!   used first -- which is how a portable build, or a test, says where the font is.

use std::path::PathBuf;

/// A font smaller than this is not a font: it is a placeholder, a truncated download, or
/// an empty file left by an interrupted copy.
const SMALLEST_USEFUL: usize = 1024;

/// What a file name can say about Devanagari support, best first.
///
/// Nirmala UI is Windows' modern Devanagari face; Mangal is the one it has carried since
/// XP; Aparajita and Utsaah also cover the script. The Noto and Lohit names are what the
/// Linux desktops use, and Devanagari Sangam is macOS's.
const DEVANAGARI_NAMES: &[&str] = &[
    "nirmala",
    "mangal",
    "aparajita",
    "utsaah",
    "notosansdevanagari",
    "notoserifdevanagari",
    "noto_sans_devanagari",
    "sansdevanagari",
    "devanagarisangam",
    "devanagari",
    "lohit",
    "sanskrit",
];

/// The paths to try, in order: the `BOOKSELF_FONT` override first, then the machine's own.
pub fn candidates() -> Vec<PathBuf> {
    let chosen = std::env::var("BOOKSELF_FONT").ok();
    candidates_with(chosen.as_deref())
}

/// [`candidates`] with the override passed in, so a test can name one without touching the
/// process environment (which every other test thread shares).
pub fn candidates_with(override_path: Option<&str>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(chosen) = override_path.map(str::trim).filter(|path| !path.is_empty()) {
        paths.push(PathBuf::from(chosen));
    }
    paths.extend(platform_fonts());
    paths
}

/// The folders each platform keeps fonts in.
pub fn font_dirs() -> Vec<PathBuf> {
    if cfg!(windows) {
        // A font installed "for me only" lands in the user's folder, not in %WINDIR%; both
        // are flat, so one level of reading is enough.
        let mut dirs = Vec::new();
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(
                PathBuf::from(local)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Fonts"),
            );
        }
        let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
        dirs.push(PathBuf::from(root).join("Fonts"));
        return dirs;
    }
    if cfg!(target_os = "macos") {
        return vec![
            PathBuf::from("/System/Library/Fonts"),
            PathBuf::from("/System/Library/Fonts/Supplemental"),
            PathBuf::from("/Library/Fonts"),
            home_fonts(),
        ];
    }
    [
        "/usr/share/fonts",
        "/usr/share/fonts/truetype",
        "/usr/share/fonts/truetype/noto",
        "/usr/share/fonts/opentype/noto",
        "/usr/share/fonts/noto",
        "/usr/share/fonts/truetype/lohit-devanagari",
        "/usr/share/fonts/TTF",
        "/usr/local/share/fonts",
    ]
    .into_iter()
    .map(PathBuf::from)
    .chain(std::iter::once(home_fonts()))
    .collect()
}

/// `~/.fonts`, where a hand-installed font tends to end up on Linux and macOS.
fn home_fonts() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join(".fonts")
}

/// How good a match a file name is: lower is better, `None` means the name says nothing
/// about Devanagari.
pub fn rank(name: &str) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    DEVANAGARI_NAMES
        .iter()
        .position(|fragment| lower.contains(fragment))
}

/// Every font file in these folders whose name says Devanagari, best first.
///
/// Sorted by rank and then by name, so two runs on the same machine pick the same file --
/// a window that changed font between launches would be its own bug report.
pub fn scan(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<(usize, String, PathBuf)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            if !(lower.ends_with(".ttf") || lower.ends_with(".otf") || lower.ends_with(".ttc")) {
                continue;
            }
            let Some(rank) = rank(name) else {
                continue;
            };
            found.push((rank, lower, path));
        }
    }
    found.sort();
    found.into_iter().map(|(_, _, path)| path).collect()
}

/// The Devanagari fonts this machine has, best first.
pub fn platform_fonts() -> Vec<PathBuf> {
    scan(&font_dirs())
}

/// The first candidate that reads as a real font, with its bytes.
pub fn find() -> Option<(PathBuf, Vec<u8>)> {
    find_in(&candidates())
}

/// [`find`] over an explicit list: the first path that exists and is big enough wins.
pub fn find_in(paths: &[PathBuf]) -> Option<(PathBuf, Vec<u8>)> {
    for path in paths {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if bytes.len() >= SMALLEST_USEFUL {
            return Some((path.clone(), bytes));
        }
    }
    None
}

/// Install the machine's Devanagari font as the last fallback for both families, and say
/// which file was used. `None` means the machine has none, and the window says so.
#[cfg(feature = "gui")]
pub fn install(ctx: &eframe::egui::Context) -> Option<PathBuf> {
    use eframe::egui;
    use std::sync::Arc;

    let (path, bytes) = find()?;
    let mut fonts = egui::FontDefinitions::default();
    let name = "bookself-devanagari".to_string();
    fonts
        .font_data
        .insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
    // Last, not first: the Latin glyphs stay egui's, and only Devanagari falls through to
    // this file. A first-priority font would change how every other screen looks.
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.entry(family).or_default().push(name.clone());
    }
    ctx.set_fonts(fonts);
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("bookself-fonts-{}-{name}", std::process::id()))
    }

    fn write(dir: &std::path::Path, name: &str, bytes: usize) {
        std::fs::write(dir.join(name), vec![7u8; bytes]).expect("font file");
    }

    #[test]
    fn the_override_path_is_tried_before_the_platforms_own() {
        let paths = candidates_with(Some("  D:\\fonts\\Nirmala.ttf  "));
        assert_eq!(
            paths.first(),
            Some(&PathBuf::from("D:\\fonts\\Nirmala.ttf"))
        );
        assert_eq!(paths.len(), 1 + platform_fonts().len());

        // A blank override is not a path: the machine's own fonts stand on their own.
        assert_eq!(candidates_with(Some("   ")), platform_fonts());
        assert_eq!(candidates_with(None), platform_fonts());
    }

    #[test]
    fn a_name_says_whether_a_font_can_draw_devanagari() {
        // The best-known names come first, and the order is the list's order.
        let nirmala = rank("Nirmala.ttf").expect("nirmala");
        let mangal = rank("mangal.ttf").expect("mangal");
        let devanagari = rank("NotoSansDevanagari-Regular.ttf").expect("noto");
        assert!(nirmala < mangal);
        assert!(mangal < devanagari);

        // Case does not matter, and a Latin-only face is not a candidate.
        assert_eq!(rank("NIRMALA.TTF"), Some(nirmala));
        assert_eq!(rank("DejaVuSans.ttf"), None);
        assert_eq!(rank("segoeui.ttf"), None);
    }

    #[test]
    fn a_folder_is_scanned_and_the_best_font_wins() {
        let dir = scratch("scan");
        std::fs::create_dir_all(&dir).expect("scratch dir");
        write(&dir, "DejaVuSans.ttf", 4096); // Latin only: never picked
        write(&dir, "mangal.ttf", 4096);
        write(&dir, "Nirmala.ttf", 4096);
        write(&dir, "readme.txt", 20); // not a font at all

        let found = scan(std::slice::from_ref(&dir));
        let names: Vec<String> = found
            .iter()
            .filter_map(|path| path.file_name().and_then(|name| name.to_str()))
            .map(|name| name.to_string())
            .collect();
        assert_eq!(
            names,
            vec!["Nirmala.ttf".to_string(), "mangal.ttf".to_string()]
        );

        // A folder that is not there is not an error, it is just nothing.
        assert!(scan(&[scratch("absent-folder")]).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_missing_file_is_not_a_font() {
        let nothing = scratch("absent").join("Nirmala.ttf");
        assert!(find_in(&[nothing]).is_none());
    }

    #[test]
    fn the_first_readable_font_wins_and_tiny_files_are_skipped() {
        let dir = scratch("read");
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let truncated = dir.join("truncated.ttf");
        let real = dir.join("real.ttf");
        std::fs::write(&truncated, [0u8; 10]).expect("tiny file");
        std::fs::write(&real, vec![7u8; SMALLEST_USEFUL + 40]).expect("font file");

        let found = find_in(&[truncated.clone(), real.clone()]).expect("a font");
        assert_eq!(found.0, real);
        assert_eq!(found.1.len(), SMALLEST_USEFUL + 40);

        std::fs::remove_dir_all(&dir).ok();
    }
}
