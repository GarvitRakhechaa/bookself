//! Ledger masters: create, edit, delete -- with the engine's guard rails on show.
//!
//! The same screen moves a shop's books in and out: `masters-*.json` carries the vocabulary
//! (the chart, the ledgers, the items) and `vouchers-*.json` carries the transactions. The
//! picker lists both, and the import sends a file to the right engine by the `format` the
//! file carries, because a shopkeeper should not have to know which one they downloaded.
//!
//! `ledger::update` refuses a group change that would move a used ledger across
//! natures, and `ledger::delete` refuses while entries exist. The window does not
//! repeat those rules; it shows the message the engine returned, so there is exactly
//! one place where the rule lives.

use crate::i18n::{Key, Lang};
use bookself_core::masters as core_masters;
use bookself_core::vouchers as core_vouchers;
use bookself_core::models::{Company, Group, Ledger};
use bookself_core::{appdirs, dates, ledger, money};
use eframe::egui;
use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// The form below the table is either making a new ledger or changing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Creating,
    Editing(i64),
}

pub struct Masters {
    rows: Vec<Ledger>,
    groups: Vec<Group>,
    mode: Mode,
    name: String,
    group: String,
    opening: String,
    gstin: String,
    state: String,
    outcome: Option<String>,
    /// The masters files sitting in the exports folder, newest name last.
    files: Vec<PathBuf>,
    /// Which of them the picker has chosen.
    chosen: usize,
    loaded_for: Option<i64>,
}

impl Masters {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            groups: Vec::new(),
            mode: Mode::Creating,
            name: String::new(),
            group: String::new(),
            opening: String::new(),
            gstin: String::new(),
            state: String::new(),
            outcome: None,
            files: Vec::new(),
            chosen: 0,
            loaded_for: None,
        }
    }

    /// The list is per company, so switching company reloads it.
    pub fn invalidate(&mut self) {
        self.loaded_for = None;
    }

    /// `true` when something was written, so the caller can reload the books.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
    ) -> bool {
        if self.loaded_for != Some(company.id) {
            self.refresh(conn, company);
        }

        let mut changed = false;
        let mut edit: Option<Ledger> = None;
        let mut remove: Option<i64> = None;
        let mut save = false;
        let mut export = false;
        let mut export_vouchers = false;
        let mut import = false;
        let mut clear = false;

        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::HeadingMasters));
            ui.separator();
            if ui.button(lang.t(Key::ActionNewLedger)).clicked() {
                clear = true;
            }
            if ui.button(lang.t(Key::ActionExportMasters)).clicked() {
                export = true;
            }
            if ui.button(lang.t(Key::ActionExportVouchers)).clicked() {
                export_vouchers = true;
            }
            ui.separator();
            ui.label(lang.t(Key::FieldImportFile));
            if self.files.is_empty() {
                ui.label(lang.t(Key::MsgNoImportFile));
            } else {
                let mut pick = self.chosen;
                let selected = self
                    .files
                    .get(pick)
                    .map(|path| file_label(path))
                    .unwrap_or_default();
                egui::ComboBox::from_id_salt("masters-file")
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for (index, path) in self.files.iter().enumerate() {
                            ui.selectable_value(&mut pick, index, file_label(path));
                        }
                    });
                self.chosen = pick;
                if ui.button(lang.t(Key::ActionImportFile)).clicked() {
                    import = true;
                }
            }
        });
        if export {
            self.outcome = Some(match write_masters(conn, company) {
                Ok(path) => format!("{} {}", lang.t(Key::MsgExported), path.display()),
                Err(error) => error,
            });
        }
        if export_vouchers {
            self.outcome = Some(match write_vouchers(conn, company) {
                Ok(path) => format!("{} {}", lang.t(Key::MsgExported), path.display()),
                Err(error) => error,
            });
        }
        if import {
            self.outcome = Some(match self.files.get(self.chosen).cloned() {
                Some(path) => import_file(conn, company, &path, lang),
                None => lang.t(Key::MsgNoImportFile).to_string(),
            });
            // The table above is now out of date, and so is the file list.
            self.refresh(conn, company);
            changed = true;
        }
        ui.add_space(4.0);

        if self.rows.is_empty() {
            ui.label(lang.t(Key::NoLedgerYet));
        } else {
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("masters")
                        .num_columns(6)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong(lang.t(Key::ColumnLedger));
                            ui.strong(lang.t(Key::ColumnGroup));
                            ui.strong(lang.t(Key::FieldOpening));
                            ui.strong(lang.t(Key::FieldGstin));
                            ui.label("");
                            ui.label("");
                            ui.end_row();

                            for row in &self.rows {
                                ui.label(row.name.as_str());
                                ui.label(row.group_name.as_str());
                                ui.monospace(money::format_amount(row.opening_balance));
                                ui.label(row.gstin.as_deref().unwrap_or("-"));
                                if ui.button(lang.t(Key::ActionEdit)).clicked() {
                                    edit = Some(row.clone());
                                }
                                if ui.button(lang.t(Key::ActionDelete)).clicked() {
                                    remove = Some(row.id);
                                }
                                ui.end_row();
                            }
                        });
                });
        }

        ui.separator();
        let heading = match self.mode {
            Mode::Creating => lang.t(Key::ActionNewLedger),
            Mode::Editing(_) => lang.t(Key::HeadingLedgerForm),
        };
        let action = match self.mode {
            Mode::Creating => lang.t(Key::ActionCreate),
            Mode::Editing(_) => lang.t(Key::ActionSave),
        };
        ui.heading(heading);
        ui.add_space(4.0);

        egui::Grid::new("masters-form")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(lang.t(Key::FieldLedgerName));
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text(lang.t(Key::HintLedgerName))
                        .desired_width(220.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldGroup));
                egui::ComboBox::from_id_salt("masters-group")
                    .selected_text(self.group.clone())
                    .show_ui(ui, |ui| {
                        for group in &self.groups {
                            ui.selectable_value(
                                &mut self.group,
                                group.name.clone(),
                                group.name.as_str(),
                            );
                        }
                    });
                ui.end_row();

                ui.label(lang.t(Key::FieldOpening));
                ui.add(
                    egui::TextEdit::singleline(&mut self.opening)
                        .hint_text(lang.t(Key::HintOpening))
                        .desired_width(140.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldGstin));
                ui.add(
                    egui::TextEdit::singleline(&mut self.gstin)
                        .hint_text(lang.t(Key::HintGstin))
                        .desired_width(220.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldStateCode));
                ui.add(
                    egui::TextEdit::singleline(&mut self.state)
                        .hint_text(lang.t(Key::HintStateCode))
                        .desired_width(80.0),
                );
                ui.end_row();
            });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(action).clicked() {
                save = true;
            }
            if self.mode != Mode::Creating && ui.button(lang.t(Key::ActionClear)).clicked() {
                clear = true;
            }
        });

        if clear {
            self.start_creating();
        }
        if let Some(row) = edit {
            self.start_editing(&row);
        }
        if let Some(id) = remove {
            match ledger::delete(conn, id) {
                Ok(()) => {
                    self.outcome = Some(lang.t(Key::MsgLedgerDeleted).to_string());
                    changed = true;
                }
                Err(error) => {
                    self.outcome = Some(format!("{} {}", lang.t(Key::MsgCannotDelete), error));
                }
            }
        }
        if save && self.save(conn, company, lang) {
            changed = true;
        }
        if changed {
            self.refresh(conn, company);
            self.start_creating();
        }
        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
        changed
    }

    fn save(&mut self, conn: &Connection, company: &Company, lang: Lang) -> bool {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            self.outcome = Some(lang.t(Key::MsgNameRequired).to_string());
            return false;
        }
        let opening = match self.amount() {
            Ok(amount) => amount,
            Err(message) => {
                self.outcome = Some(message);
                return false;
            }
        };
        let gstin = optional(&self.gstin);
        let state = optional(&self.state);

        let result = match self.mode {
            Mode::Creating => ledger::create(
                conn,
                company.id,
                &ledger::NewLedger {
                    name: &name,
                    group: &self.group,
                    opening,
                    gstin: gstin.as_deref(),
                    state_code: state.as_deref(),
                },
            ),
            Mode::Editing(id) => ledger::update(
                conn,
                id,
                &ledger::LedgerUpdate {
                    name: Some(&name),
                    group: Some(&self.group),
                    opening: Some(opening),
                    // An empty string clears the field, which is what a person who
                    // just deleted the text means.
                    gstin: Some(gstin.as_deref().unwrap_or("")),
                    state_code: Some(state.as_deref().unwrap_or("")),
                },
            ),
        };

        match result {
            Ok(row) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::MsgLedgerSaved), row.name));
                true
            }
            Err(error) => {
                self.outcome = Some(error.to_string());
                false
            }
        }
    }

    /// A blank opening balance is zero, which is what most ledgers have.
    fn amount(&self) -> Result<i64, String> {
        let text = self.opening.trim();
        if text.is_empty() {
            return Ok(0);
        }
        money::parse_amount(text).map_err(|error| error.to_string())
    }

    fn start_creating(&mut self) {
        self.mode = Mode::Creating;
        self.name.clear();
        self.opening.clear();
        self.gstin.clear();
        self.state.clear();
        if self.group.is_empty() {
            self.group = self
                .groups
                .first()
                .map(|group| group.name.clone())
                .unwrap_or_default();
        }
    }

    fn start_editing(&mut self, row: &Ledger) {
        self.mode = Mode::Editing(row.id);
        self.name = row.name.clone();
        self.group = row.group_name.clone();
        self.opening = money::format_plain(row.opening_balance);
        self.gstin = row.gstin.clone().unwrap_or_default();
        self.state = row.state_code.clone().unwrap_or_default();
    }

    fn refresh(&mut self, conn: &Connection, company: &Company) {
        self.rows = ledger::list(conn, company.id, None).unwrap_or_default();
        self.groups = ledger::list_groups(conn, company.id).unwrap_or_default();
        if self.group.is_empty() {
            self.group = self
                .groups
                .first()
                .map(|group| group.name.clone())
                .unwrap_or_default();
        }
        self.files = import_files();
        if self.chosen >= self.files.len() {
            self.chosen = 0;
        }
        self.loaded_for = Some(company.id);
    }
}

impl Default for Masters {
    fn default() -> Self {
        Self::new()
    }
}

/// A trimmed optional field: blank means "not set", not `Some("")`.
fn optional(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Write the masters as JSON into the exports folder beside the books.
///
/// The bytes come from the engine's own document, and the folder is the one every other
/// export uses, so a user who backs up `%APPDATA%\Bookself` keeps this file too. Writing
/// is the caller's job by design -- the engine never touches the disk.
fn write_masters(conn: &Connection, company: &Company) -> Result<PathBuf, String> {
    let document = core_masters::Masters::read(conn, company).map_err(|error| error.to_string())?;
    let json = document.to_json().map_err(|error| error.to_string())?;
    let folder = appdirs::exports_dir();
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let path = folder.join(document.file_name(&dates::today(), "json"));
    std::fs::write(&path, json).map_err(|error| error.to_string())?;
    Ok(path)
}

/// Write the vouchers as JSON into the exports folder beside the books.
///
/// Same folder, same rule: the bytes come from the engine's own document, and writing is the
/// caller's job -- the engine never touches the disk.
fn write_vouchers(conn: &Connection, company: &Company) -> Result<PathBuf, String> {
    let document =
        core_vouchers::Vouchers::read(conn, company).map_err(|error| error.to_string())?;
    let json = document.to_json().map_err(|error| error.to_string())?;
    let folder = appdirs::exports_dir();
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let path = folder.join(document.file_name(&dates::today(), "json"));
    std::fs::write(&path, json).map_err(|error| error.to_string())?;
    Ok(path)
}

/// Read whichever file the picker is on and bring it into the books.
///
/// The window does the reading and the engine does the judging: every rule about what may
/// come in lives in `bookself_core::masters::import` and `bookself_core::vouchers::import`,
/// so the same file behaves the same way whether it is imported from here or by a script.
/// Which of the two runs is decided by the `format` the file itself carries.
fn import_file(conn: &Connection, company: &Company, path: &Path, lang: Lang) -> String {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => return error.to_string(),
    };
    let format = match core_vouchers::format_of(&text) {
        Ok(format) => format,
        Err(error) => return error.to_string(),
    };

    if format == core_vouchers::FORMAT {
        let document = match core_vouchers::Vouchers::from_json(&text) {
            Ok(document) => document,
            Err(error) => return error.to_string(),
        };
        return match core_vouchers::import(conn, company, &document) {
            Ok(outcome) => lang.vouchers_imported(
                outcome.vouchers_imported,
                outcome.cancelled_imported,
                outcome.documents_left,
            ),
            Err(error) => error.to_string(),
        };
    }

    let document = match core_masters::Masters::from_json(&text) {
        Ok(document) => document,
        Err(error) => return error.to_string(),
    };
    match core_masters::import(conn, company, &document) {
        Ok(outcome) => lang.masters_imported(
            outcome.ledgers_added,
            outcome.ledgers_unchanged,
            outcome.items_added,
            outcome.items_unchanged,
        ),
        Err(error) => error.to_string(),
    }
}

/// The name shown in the import file picker.
fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The `masters-*.json` and `vouchers-*.json` files in the exports folder, newest name last.
fn import_files() -> Vec<PathBuf> {
    let folder = appdirs::exports_dir();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension()
                        .map(|extension| extension.eq_ignore_ascii_case("json"))
                        .unwrap_or(false)
                        && path
                            .file_name()
                            .map(|name| {
                                let name = name.to_string_lossy();
                                name.starts_with("masters-") || name.starts_with("vouchers-")
                            })
                            .unwrap_or(false)
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}
