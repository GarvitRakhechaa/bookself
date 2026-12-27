//! Ledger masters: create, edit, delete -- with the engine's guard rails on show.
//!
//! `ledger::update` refuses a group change that would move a used ledger across
//! natures, and `ledger::delete` refuses while entries exist. The window does not
//! repeat those rules; it shows the message the engine returned, so there is exactly
//! one place where the rule lives.

use crate::i18n::{Key, Lang};
use bookself_core::masters as core_masters;
use bookself_core::models::{Company, Group, Ledger};
use bookself_core::{appdirs, dates, ledger, money};
use eframe::egui;
use rusqlite::Connection;
use std::path::PathBuf;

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
        });
        if export {
            self.outcome = Some(match write_masters(conn, company) {
                Ok(path) => format!("{} {}", lang.t(Key::MsgExported), path.display()),
                Err(error) => error,
            });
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
