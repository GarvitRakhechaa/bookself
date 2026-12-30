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
        books_path: &Path,
        font: Option<&Path>,
    ) -> Changes {
        if !self.loaded {
            self.refresh();
        }

        let data = appdirs::data_dir();
        let backups = appdirs::backup_dir();
        let exports = data.join("exports");
        let logs = diagnostics::log_dir();

        let mut open: Option<std::path::PathBuf> = None;
        let mut note = false;
        let mut chosen: Option<Lang> = None;
        let mut picked_theme: Option<Theme> = None;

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
