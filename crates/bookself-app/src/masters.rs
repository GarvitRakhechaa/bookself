//! Ledger masters: create, edit, delete -- with the engine's guard rails on show.
//!
//! The toolbar still moves a shop's books in and out, because that is where a shopkeeper looks
//! for it: `masters-*.json` carries the vocabulary (the chart, the ledgers, the items) and
//! `vouchers-*.json` carries the transactions. The files, the folder, the read-before-write
//! check and the words for the outcome all live in [`crate::exchange`] now -- the hub screen
//! and this toolbar are two doors onto the same three functions, not two implementations.
//!
//! `ledger::update` refuses a group change that would move a used ledger across
//! natures, and `ledger::delete` refuses while entries exist. The window does not
//! repeat those rules; it shows the message the engine returned, so there is exactly
//! one place where the rule lives.

use crate::exchange;
use crate::i18n::{Key, Lang};
use bookself_core::models::{Company, Group, Ledger};
use bookself_core::users::{Need, Role};
use bookself_core::{ledger, money};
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
    /// What a bill prints about this party: where it is, where the goods go, and its PAN.
    /// Empty on a ledger nobody has filled in, which is most of them.
    address: String,
    ship_to: String,
    pan: String,
    /// How the shop reaches this party, and the bank money going to them travels through
    /// (schema v21). Written through the same paper door as the address: the engine checks
    /// the phone, the email, the account and the IFSC before anything is stored.
    phone: String,
    email: String,
    bank_name: String,
    bank_account: String,
    bank_ifsc: String,
    /// What the shop allows this party and what it charges when it does not pay (m113 wrote the
    /// columns; this is the form that fills them). Blank means zero, which means no limit and no
    /// interest -- neither changes a figure in the books, so both are written after the ledger,
    /// the way the paper fields are.
    credit: String,
    interest: String,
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
            address: String::new(),
            ship_to: String::new(),
            pan: String::new(),
            phone: String::new(),
            email: String::new(),
            bank_name: String::new(),
            bank_account: String::new(),
            bank_ifsc: String::new(),
            credit: String::new(),
            interest: String::new(),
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
        role: Role,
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
                    .map(|path| exchange::file_label(path))
                    .unwrap_or_default();
                egui::ComboBox::from_id_salt("masters-file")
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for (index, path) in self.files.iter().enumerate() {
                            ui.selectable_value(&mut pick, index, exchange::file_label(path));
                        }
                    });
                self.chosen = pick;
                if ui.button(lang.t(Key::ActionImportFile)).clicked() {
                    import = true;
                }
            }
        });
        if export {
            self.outcome = Some(
                match exchange::write(conn, company, exchange::Kind::Masters) {
                    Ok(path) => format!("{} {}", lang.t(Key::MsgExported), path.display()),
                    Err(error) => error,
                },
            );
        }
        if export_vouchers {
            self.outcome = Some(
                match exchange::write(conn, company, exchange::Kind::Vouchers) {
                    Ok(path) => format!("{} {}", lang.t(Key::MsgExported), path.display()),
                    Err(error) => error,
                },
            );
        }
        if import {
            self.outcome = Some(match self.files.get(self.chosen).cloned() {
                Some(path) => match exchange::import_path(conn, company, &path, lang) {
                    Ok(text) => text,
                    Err(error) => error,
                },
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

                // What prints on a bill about this party. Not asked for when a ledger is made
                // up on the fly during a posting -- `ledger::ensure` does not know an address
                // from a hole in the ground -- but asked for here, where a person is looking
                // at the master.
                ui.label(lang.t(Key::FieldPartyAddress));
                ui.add(
                    egui::TextEdit::multiline(&mut self.address)
                        .hint_text(lang.t(Key::HintPartyAddress))
                        .desired_rows(2)
                        .desired_width(320.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldShipTo));
                ui.add(
                    egui::TextEdit::multiline(&mut self.ship_to)
                        .hint_text(lang.t(Key::HintShipTo))
                        .desired_rows(2)
                        .desired_width(320.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldPartyPan));
                ui.add(
                    egui::TextEdit::singleline(&mut self.pan)
                        .hint_text(lang.t(Key::HintPan))
                        .desired_width(160.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldPhone));
                ui.add(egui::TextEdit::singleline(&mut self.phone).desired_width(200.0));
                ui.end_row();

                ui.label(lang.t(Key::FieldEmail));
                ui.add(egui::TextEdit::singleline(&mut self.email).desired_width(260.0));
                ui.end_row();

                ui.label(lang.t(Key::FieldBankName));
                ui.add(egui::TextEdit::singleline(&mut self.bank_name).desired_width(220.0));
                ui.end_row();

                ui.label(lang.t(Key::FieldBankAccount));
                ui.add(egui::TextEdit::singleline(&mut self.bank_account).desired_width(220.0));
                ui.end_row();

                ui.label(lang.t(Key::FieldBankIfsc));
                ui.add(egui::TextEdit::singleline(&mut self.bank_ifsc).desired_width(160.0));
                ui.end_row();

                // The two figures the bill screen reads before it bills a party over its head
                // (m113 columns, this form the first thing to write them).
                ui.label(lang.t(Key::FieldCreditLimit));
                ui.add(
                    egui::TextEdit::singleline(&mut self.credit)
                        .hint_text(lang.t(Key::HintOpening))
                        .desired_width(140.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldInterestRate));
                ui.add(
                    egui::TextEdit::singleline(&mut self.interest)
                        .hint_text(lang.t(Key::HintOpening))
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
            if !role.may(Need::Delete) {
                self.outcome = Some(lang.t(Key::MsgNotAllowed).to_string());
            } else {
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
        let credit = match blank_is_zero(&self.credit) {
            Ok(value) => value,
            Err(message) => {
                self.outcome = Some(message);
                return false;
            }
        };
        let interest = match blank_is_zero(&self.interest) {
            Ok(value) => value,
            Err(message) => {
                self.outcome = Some(message);
                return false;
            }
        };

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
                // The paper fields are written after the ledger exists, through their own door:
                // they are not part of a ledger -- the posting path never sees them -- and a
                // refused PAN has to be refused here rather than printed on a bill.
                let paper = ledger::PartyPaper {
                    address: Some(self.address.as_str()),
                    ship_to: Some(self.ship_to.as_str()),
                    pan: Some(self.pan.as_str()),
                    phone: Some(self.phone.as_str()),
                    email: Some(self.email.as_str()),
                    bank_name: Some(self.bank_name.as_str()),
                    bank_account: Some(self.bank_account.as_str()),
                    bank_ifsc: Some(self.bank_ifsc.as_str()),
                };
                match ledger::set_party_paper(conn, row.id, &paper) {
                    Ok(_) => {
                        // The credit terms have their own door for the same reason the paper
                        // does: they are not book figures, and a limit the engine refuses is
                        // refused here, while the person is looking at the master. Written only
                        // when a figure moved: the log is supposed to say what changed, and a
                        // save that changed nothing must not leave a line behind.
                        if (row.credit_limit, row.interest_rate) != (credit, interest) {
                            if let Err(error) = ledger::set_credit_terms(
                                conn, company.id, &row.name, credit, interest,
                            ) {
                                self.outcome = Some(error.to_string());
                                return false;
                            }
                        }
                        self.outcome =
                            Some(format!("{} {}", lang.t(Key::MsgLedgerSaved), row.name));
                        true
                    }
                    Err(error) => {
                        self.outcome = Some(error.to_string());
                        false
                    }
                }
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
        self.address.clear();
        self.ship_to.clear();
        self.pan.clear();
        self.phone.clear();
        self.email.clear();
        self.bank_name.clear();
        self.bank_account.clear();
        self.bank_ifsc.clear();
        self.credit.clear();
        self.interest.clear();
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
        self.address = row.address.clone().unwrap_or_default();
        self.ship_to = row.ship_to.clone().unwrap_or_default();
        self.pan = row.pan.clone().unwrap_or_default();
        self.phone = row.phone.clone().unwrap_or_default();
        self.email = row.email.clone().unwrap_or_default();
        self.bank_name = row.bank_name.clone().unwrap_or_default();
        self.bank_account = row.bank_account.clone().unwrap_or_default();
        self.bank_ifsc = row.bank_ifsc.clone().unwrap_or_default();
        // Zero is "nothing set", so it shows as an empty box rather than a figure the person has
        // to delete. Both are typed the way a shopkeeper says them: 18 means eighteen percent.
        self.credit = if row.credit_limit > 0 {
            money::format_plain(row.credit_limit)
        } else {
            String::new()
        };
        self.interest = if row.interest_rate > 0 {
            money::format_plain(row.interest_rate)
        } else {
            String::new()
        };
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
        self.files = exchange::files();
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

/// A figure a person may leave blank: blank is zero, which is what both credit columns mean by
/// "not set". Anything else is read the way every other money box on the screen reads it, so a
/// limit can be typed as `50,000` and an interest rate as `18`.
fn blank_is_zero(text: &str) -> Result<i64, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(0);
    }
    money::parse_amount(trimmed).map_err(|error| error.to_string())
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
