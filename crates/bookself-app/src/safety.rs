//! Backup, restore and "check my books": the safety net, with a list you can read.
//!
//! The engine does the work — `backup::create`, `backup::list`, `backup::rotate`,
//! `backup::restore`, `integrity::doctor` — and this screen owns the folder, the
//! retention setting and the list. Restoring replaces the file the window has open, so
//! the call is handed back to the caller, which closes the connection, restores and
//! reopens: no screen ever writes over a database it is reading.

use crate::i18n::{Key, Lang};
use bookself_core::models::Company;
use bookself_core::users::{Need, Role};
use bookself_core::{appdirs, backup, db, integrity};
use eframe::egui;
use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// Keys this screen keeps in `app_meta`, so the settings travel with the books.
const KEEP_KEY: &str = "backup_keep";
const AUTO_KEY: &str = "backup_auto";

/// What the caller has to do, because it owns the connection and the file path.
pub enum Action {
    /// Write a backup now and rotate down to `keep`.
    BackUp { keep: usize },
    /// Replace the books file with this backup.
    Restore(PathBuf),
}

struct Row {
    path: PathBuf,
    name: String,
    size: String,
}

pub struct Safety {
    rows: Vec<Row>,
    selected: Option<PathBuf>,
    keep: String,
    auto: bool,
    checks: Option<integrity::DoctorReport>,
    outcome: Option<String>,
    loaded: bool,
}

impl Safety {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            selected: None,
            keep: backup::DEFAULT_KEEP.to_string(),
            auto: true,
            checks: None,
            outcome: None,
            loaded: false,
        }
    }

    /// Say something happened (a file written, an error) -- the caller did the work.
    pub fn report(&mut self, message: String) {
        self.outcome = Some(message);
    }

    /// Reload the list and the settings on the next draw.
    pub fn invalidate(&mut self) {
        self.loaded = false;
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
        role: Role,
    ) -> Option<Action> {
        let folder = backup_dir();
        if !self.loaded {
            self.load(conn, folder.as_path());
        }

        let mut back_up = false;
        let mut restore = false;
        let mut save = false;
        let mut check = false;

        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::NavSafety));
            ui.separator();
            ui.label(lang.t(Key::FieldFolder));
            ui.monospace(folder.display().to_string());
        });
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            if ui.button(lang.t(Key::ActionBackUpNow)).clicked() {
                back_up = true;
            }
            ui.separator();
            ui.label(lang.t(Key::FieldKeep));
            ui.add(
                egui::TextEdit::singleline(&mut self.keep)
                    .desired_width(50.0)
                    .hint_text("10"),
            );
            ui.checkbox(&mut self.auto, lang.t(Key::FieldAutoBackup));
            if ui.button(lang.t(Key::ActionSaveSettings)).clicked() {
                save = true;
            }
        });
        ui.add_space(6.0);

        if self.rows.is_empty() {
            ui.label(lang.t(Key::MsgNoBackups));
        } else {
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("backup-list")
                        .num_columns(2)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            for row in &self.rows {
                                let picked = self.selected.as_deref() == Some(row.path.as_path());
                                if ui.selectable_label(picked, row.name.as_str()).clicked() {
                                    self.selected = Some(row.path.clone());
                                }
                                ui.monospace(row.size.as_str());
                                ui.end_row();
                            }
                        });
                });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(lang.t(Key::ActionRestore)).clicked() {
                    restore = self.selected.is_some();
                }
                if self.selected.is_none() {
                    ui.label(lang.t(Key::MsgSelectBackup));
                }
            });
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::HeadingDoctor));
            if ui.button(lang.t(Key::ActionCheckNow)).clicked() {
                check = true;
            }
        });
        if let Some(report) = self.checks.as_ref() {
            let colour = if report.ok() {
                egui::Color32::from_rgb(24, 116, 60)
            } else {
                egui::Color32::from_rgb(176, 42, 24)
            };
            ui.colored_label(colour, report.summary());
            for failed in report.failures() {
                ui.label(format!("{}: {}", failed.name, failed.detail));
            }
        }

        if save {
            self.save_settings(conn, lang);
        }
        if check {
            match integrity::doctor(conn, Some(company.id)) {
                Ok(report) => self.checks = Some(report),
                Err(error) => self.outcome = Some(error.to_string()),
            }
        }
        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }

        // Taking a copy is harmless; putting one back over the books is the owner's call, and
        // so is taking one: the button that copies the file is the same button a restore
        // starts from, and a person who may not restore has no business copying either.
        if back_up || restore {
            if !role.may(Need::Backup) {
                self.outcome = Some(lang.t(Key::MsgNotAllowed).to_string());
                return None;
            }
        }
        if back_up {
            let keep = self.keep_count();
            return Some(Action::BackUp { keep });
        }
        if restore {
            if let Some(path) = self.selected.clone() {
                return Some(Action::Restore(path));
            }
        }
        None
    }

    /// Read the settings and the file list. Called when the screen is first drawn and
    /// after anything changes.
    fn load(&mut self, conn: &Connection, folder: &Path) {
        if let Ok(Some(keep)) = db::meta_get(conn, KEEP_KEY) {
            if !keep.trim().is_empty() {
                self.keep = keep;
            }
        }
        if let Ok(Some(auto)) = db::meta_get(conn, AUTO_KEY) {
            self.auto = auto != "0";
        }
        self.rows = rows(folder);
        self.loaded = true;
    }

    fn save_settings(&mut self, conn: &Connection, lang: Lang) {
        let keep = self.keep_count();
        if db::meta_set(conn, KEEP_KEY, &keep.to_string()).is_ok()
            && db::meta_set(conn, AUTO_KEY, if self.auto { "1" } else { "0" }).is_ok()
        {
            self.keep = keep.to_string();
            self.outcome = Some(lang.t(Key::MsgSettingsSaved).to_string());
        }
    }

    /// The retention count, never zero: keeping no backup is not a setting.
    fn keep_count(&self) -> usize {
        self.keep
            .trim()
            .parse::<usize>()
            .unwrap_or(backup::DEFAULT_KEEP)
            .max(1)
    }
}

impl Default for Safety {
    fn default() -> Self {
        Self::new()
    }
}

/// `%APPDATA%\Bookself\backups`, the folder `bookself --backup` writes to as well.
pub fn backup_dir() -> PathBuf {
    let _ = appdirs::ensure_dirs();
    appdirs::backup_dir()
}

/// Newest first, with the size beside each name.
fn rows(folder: &Path) -> Vec<Row> {
    let mut rows: Vec<Row> = backup::list(folder)
        .unwrap_or_default()
        .into_iter()
        .map(|path| {
            let size = std::fs::metadata(&path)
                .map(|meta| backup::human_size(meta.len()))
                .unwrap_or_default();
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            Row { path, name, size }
        })
        .collect();
    rows.reverse();
    rows
}
