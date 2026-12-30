//! Where things live: the books file, the folders, the version and the crash logs.
//!
//! Deliberately small. Anything that changes the books themselves -- company name,
//! GSTIN, state code, financial year -- belongs to the company, not to a preferences
//! screen, so it is not here. What is here is the set of facts a person needs when
//! something goes wrong: which file is open, where the backups and exports went, and
//! what version of the program wrote them.

use crate::diagnostics;
use crate::i18n::{Key, Lang};
use crate::theme::Theme;
use crate::update::{self, Failure, Install, Notice, Updates};
use bookself_core::appdirs;
use eframe::egui;
use std::path::Path;

/// What the screen asks the window to change.
///
/// The screen owns neither of these: the language needs the Devanagari font and the theme needs
/// the window itself, so the screen reports the press and the caller keeps the choice.
#[derive(Default)]
pub struct Changes {
    pub lang: Option<Lang>,
    pub theme: Option<Theme>,
    /// The shop pressed "Check now" (m106).
    pub check_now: bool,
    /// The shop turned the automatic check on or off.
    pub automatic: Option<bool>,
    /// The shop pressed the button that downloads the new version (m107).
    pub install: bool,
}

pub struct Settings {
    loaded: bool,
    crash_count: usize,
    newest_crash: Option<String>,
    outcome: Option<String>,
}

impl Settings {
    pub fn new() -> Self {
        Self {
            loaded: false,
            crash_count: 0,
            newest_crash: None,
            outcome: None,
        }
    }

    /// Draw the screen. Returns what the person just picked, if anything: the caller owns both
    /// the language (and the font it needs) and the theme (and the window it repaints), so the
    /// screen only reports the press.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        theme: Theme,
        updates: &Updates,
        books_path: &Path,
        font: Option<&Path>,
    ) -> Changes {
        if !self.loaded {
            self.refresh();
        }
        // One argument for both halves of the update story, and two names in here so the
        // paragraphs below read the way they did when there was only a check (m107).
        let notice = &updates.notice;
        let install = &updates.install;

        let data = appdirs::data_dir();
        let backups = appdirs::backup_dir();
        let exports = data.join("exports");
        let logs = diagnostics::log_dir();

        let mut open: Option<std::path::PathBuf> = None;
        let mut note = false;
        let mut chosen: Option<Lang> = None;
        let mut picked_theme: Option<Theme> = None;
        let mut check_now = false;
        let mut automatic: Option<bool> = None;
        let mut install_now = false;

        ui.heading(lang.t(Key::HeadingSettings));
        ui.add_space(6.0);

        egui::Grid::new("settings-paths")
            .num_columns(3)
            .striped(true)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.strong(lang.t(Key::FieldAppVersion));
                ui.monospace(env!("CARGO_PKG_VERSION"));
                ui.label("");
                ui.end_row();

                ui.strong(lang.t(Key::FieldLanguage));
                ui.horizontal(|ui| {
                    for option in Lang::ALL {
                        // Hindi without a Devanagari font is a screen of boxes, so the
                        // option waits until there is a font to draw it with.
                        let ready = *option == Lang::En || font.is_some();
                        let showing = *option == lang;
                        ui.add_enabled_ui(ready, |ui| {
                            if ui.selectable_label(showing, option.label()).clicked() {
                                chosen = Some(*option);
                            }
                        });
                    }
                });
                ui.label(match font {
                    Some(_) => lang.t(Key::MsgLanguageNote),
                    None => lang.t(Key::MsgLanguageNeedsFont),
                });
                ui.end_row();

                ui.strong(lang.t(Key::FieldTheme));
                ui.horizontal(|ui| {
                    for option in Theme::ALL {
                        if ui
                            .selectable_label(option == theme, lang.t(option.label()))
                            .clicked()
                        {
                            picked_theme = Some(option);
                        }
                    }
                });
                ui.label(lang.t(Key::MsgThemeNote));
                ui.end_row();

                // Updates (m106). The version, one button, one box, and one sentence that says
                // which of the four things happened -- never checked, asking, newest, newer,
                // or could not ask. The privacy line is under it because a shop that was told
                // "this program never touches the internet" deserves to know about the one
                // request that does.
                ui.strong(lang.t(Key::FieldUpdates));
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.monospace(update::CURRENT);
                        ui.add_enabled_ui(!notice.checking, |ui| {
                            if ui.button(lang.t(Key::ActionCheckNow)).clicked() {
                                check_now = true;
                            }
                        });
                        let mut wants = notice.automatic;
                        if ui
                            .checkbox(&mut wants, lang.t(Key::FieldCheckByItself))
                            .changed()
                        {
                            automatic = Some(wants);
                        }
                    });
                    ui.label(update_line(lang, notice));
                    if let Some(line) = install_line(lang, install) {
                        ui.label(line);
                    }
                    ui.horizontal(|ui| {
                        if let Some(newest) = notice.available.as_deref() {
                            // One press, one download, one restart: the shop does not have to
                            // find a file or know where it went (m107).
                            ui.add_enabled_ui(!install.busy, |ui| {
                                let label = format!("{} {}", lang.t(Key::ActionUpdate), newest);
                                if ui.button(label).clicked() {
                                    install_now = true;
                                }
                            });
                        }
                        // The page stays on offer: an update that cannot be done from inside
                        // the window must not leave the shop with no way of getting it.
                        if ui.button(lang.t(Key::ActionUpdatePage)).clicked() {
                            if let Err(error) = update::open_release_page() {
                                self.outcome = Some(error.to_string());
                            }
                        }
                    });
                });
                ui.label(lang.t(Key::MsgUpdatePrivacy));
                ui.end_row();

                ui.strong(lang.t(Key::FieldHindiFont));
                ui.monospace(
                    font.map(|path| path.display().to_string())
                        .unwrap_or_default(),
                );
                ui.label("");
                ui.end_row();

                for (label, path) in [
                    (lang.t(Key::BooksFile), books_path.to_path_buf()),
                    (lang.t(Key::FieldDataFolder), data.clone()),
                    (lang.t(Key::FieldBackupsFolder), backups.clone()),
                    (lang.t(Key::FieldExportsFolder), exports.clone()),
                    (lang.t(Key::FieldCrashLogs), logs.clone()),
                ] {
                    ui.strong(label);
                    ui.monospace(path.display().to_string());
                    if ui.button(lang.t(Key::ActionOpenFolder)).clicked() {
                        open = Some(path);
                    }
                    ui.end_row();
                }
            });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.strong(lang.t(Key::FieldCrashFiles));
            match self.newest_crash.as_deref() {
                Some(newest) => {
                    ui.monospace(format!("{} ({})", self.crash_count, newest));
                }
                None => {
                    ui.label(lang.t(Key::MsgNoCrashLogs));
                }
            }
            if ui.button(lang.t(Key::ActionTestNote)).clicked() {
                note = true;
            }
        });
        ui.add_space(4.0);
        ui.label(lang.t(Key::MsgCrashNote));
        ui.label(lang.t(Key::MsgBackupSettingsNote));

        if let Some(path) = open {
            self.outcome = match open_folder(path.as_path()) {
                Ok(()) => None,
                Err(error) => Some(format!(
                    "{} {} ({})",
                    lang.t(Key::MsgFolderNotOpened),
                    path.display(),
                    error
                )),
            };
        }
        if note {
            match diagnostics::note_now("Written from the settings screen as a test.") {
                Ok(path) => {
                    self.refresh();
                    self.outcome = Some(format!(
                        "{} {}",
                        lang.t(Key::MsgNoteWritten),
                        path.display()
                    ));
                }
                Err(error) => self.outcome = Some(error.to_string()),
            }
        }
        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
        Changes {
            lang: chosen,
            theme: picked_theme,
            check_now,
            automatic,
            install: install_now,
        }
    }

    fn refresh(&mut self) {
        let logs = diagnostics::crash_logs();
        self.crash_count = logs.len();
        self.newest_crash = logs
            .first()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().to_string());
        self.loaded = true;
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::new()
    }
}

/// The one sentence the Updates row says under its buttons.
fn update_line(lang: Lang, notice: &Notice) -> String {
    // The newest news first: a shop that has just been updated should read that, not the
    // answer to a question it asked an hour before updating (m107).
    if let Some(version) = notice.updated_to.as_deref() {
        return format!("{} {version}", lang.t(Key::MsgUpdatedTo));
    }
    if notice.checking {
        return lang.t(Key::MsgUpdateChecking).to_string();
    }
    if let Some(newest) = notice.available.as_deref() {
        return format!("{} {}", lang.t(Key::MsgUpdateAvailable), newest);
    }
    if notice.unreachable {
        return lang.t(Key::MsgUpdateUnreachable).to_string();
    }
    if notice.checked_at > 0 {
        return lang.t(Key::MsgUpdateLatest).to_string();
    }
    lang.t(Key::MsgUpdateNever).to_string()
}

/// What the download is doing, or what stopped it. Nothing at all while there is nothing to
/// say -- an empty line under a version number is noise.
fn install_line(lang: Lang, install: &Install) -> Option<String> {
    if install.busy {
        let line = match install.percent() {
            Some(share) => format!(
                "{} {share}% ({})",
                lang.t(Key::MsgUpdateDownloading),
                install.so_far()
            ),
            None => format!(
                "{} ({})",
                lang.t(Key::MsgUpdateDownloading),
                install.so_far()
            ),
        };
        return Some(line);
    }
    if let Some(failure) = install.failed.as_ref() {
        return Some(failure_line(lang, failure));
    }
    if let Some(path) = install.ready.as_deref() {
        // A `cargo run` build is never replaced: the file was fetched and checked to prove the
        // updater works, and it is named so it can be looked at.
        if update::installed_copy() {
            return Some(lang.t(Key::MsgUpdateRestarting).to_string());
        }
        return Some(format!(
            "{} ({})",
            lang.t(Key::MsgUpdateTestBuild),
            path.display()
        ));
    }
    None
}

/// One sentence a shopkeeper can act on, plus the machine's own words in brackets -- the
/// detail is kept because an update that fails twice with the same detail is a bug to report.
fn failure_line(lang: Lang, failure: &Failure) -> String {
    match failure {
        Failure::Unreachable => lang.t(Key::MsgUpdateFailedDown).to_string(),
        Failure::Checksum => lang.t(Key::MsgUpdateFailedSum).to_string(),
        Failure::Local(detail) => {
            format!("{} ({detail})", lang.t(Key::MsgUpdateFailedPlace))
        }
    }
}

/// Open a folder in the system file manager. Best effort -- a machine without one
/// has nothing to open with -- but not silent: the caller is told which half failed,
/// because a button that does nothing is a button the shopkeeper presses again. The
/// path is on screen either way, so it can still be copied.
pub fn open_folder(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(target_os = "windows")]
    let program = "explorer";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let program = "xdg-open";
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(lang: Lang, notice: &Notice) -> String {
        update_line(lang, notice)
    }

    #[test]
    fn the_updates_row_says_which_of_the_five_things_happened() {
        let lang = Lang::En;

        let never = Notice::default();
        assert_eq!(
            written(lang, &never),
            lang.t(Key::MsgUpdateNever).to_string()
        );

        let asking = Notice {
            checking: true,
            ..Notice::default()
        };
        assert_eq!(
            written(lang, &asking),
            lang.t(Key::MsgUpdateChecking).to_string()
        );

        let mut newest = Notice::default();
        newest.settled(update::Outcome::Current, 10);
        assert_eq!(
            written(lang, &newest),
            lang.t(Key::MsgUpdateLatest).to_string()
        );

        let mut available = Notice::default();
        available.settled(update::Outcome::Newer("0.13.0".to_string()), 20);
        let line = written(lang, &available);
        assert!(line.ends_with("0.13.0"), "{line}");
        assert!(line.contains(lang.t(Key::MsgUpdateAvailable)));

        let mut offline = Notice::default();
        offline.settled(update::Outcome::Unreachable, 30);
        assert_eq!(
            written(lang, &offline),
            lang.t(Key::MsgUpdateUnreachable).to_string(),
            "an offline machine must not read as an up-to-date one"
        );
    }

    #[test]
    fn the_newest_news_is_the_version_just_moved_to() {
        let lang = Lang::En;
        let mut notice = Notice::default();
        notice.settled(update::Outcome::Newer("0.14.0".to_string()), 60);
        notice.updated_to = Some("0.13.0".to_string());
        let line = written(lang, &notice);
        assert!(line.starts_with(lang.t(Key::MsgUpdatedTo)), "{line}");
        assert!(line.contains("0.13.0"), "{line}");
        assert!(
            !line.contains("0.14.0"),
            "the version just installed comes before one that is merely offered"
        );
    }

    #[test]
    fn the_download_line_says_a_share_and_a_failure_says_what_to_do() {
        let lang = Lang::En;
        assert_eq!(
            install_line(lang, &Install::default()),
            None,
            "nothing asked, nothing to say"
        );

        let mut coming = Install::default();
        coming.start();
        coming.progress(6 * 1024 * 1024, Some(12 * 1024 * 1024));
        let line = install_line(lang, &coming).unwrap_or_default();
        assert!(
            line.starts_with(lang.t(Key::MsgUpdateDownloading)),
            "{line}"
        );
        assert!(line.contains("50%"), "{line}");
        assert!(line.contains("6.0 / 12.0 MB"), "{line}");

        let mut broken = Install::default();
        broken.failed(Failure::Checksum);
        assert_eq!(
            install_line(lang, &broken),
            Some(lang.t(Key::MsgUpdateFailedSum).to_string())
        );

        // The machine's own words are kept in brackets: a failure that repeats is a bug to
        // report, and "no" alone cannot be reported.
        let mut stuck = Install::default();
        stuck.failed(Failure::Local("Access is denied. (os error 5)".to_string()));
        let line = install_line(lang, &stuck).unwrap_or_default();
        assert!(line.contains("os error 5"), "{line}");
        assert!(
            line.starts_with(lang.t(Key::MsgUpdateFailedPlace)),
            "{line}"
        );
    }

    #[test]
    fn the_sentence_is_written_in_the_shops_own_language() {
        let mut notice = Notice::default();
        notice.settled(update::Outcome::Newer("0.13.0".to_string()), 5);
        for lang in Lang::ALL {
            let line = written(*lang, &notice);
            assert_eq!(line.trim(), line, "padding in {lang:?}");
            assert!(line.ends_with("0.13.0"));
        }
        assert_ne!(written(Lang::En, &notice), written(Lang::Hi, &notice));
    }
}
