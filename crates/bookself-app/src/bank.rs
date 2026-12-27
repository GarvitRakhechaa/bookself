//! The bank screen: read a statement file, match it against one ledger, read the three lists.
//!
//! The engine does the work — [`BankStatement::parse`] and
//! [`bank_statement::reconcile`] — and this screen owns only the file path, the ledger and
//! the tolerance in days.
//!
//! **Nothing here posts.** A bank line reading `UPI/RAM TRADERS/4471` is a fact about the
//! bank; which ledger it belongs to, and whether it was a sale or a loan, is a judgement
//! about the shop. So the screen shows what matched and what did not, and the bookkeeper
//! posts the entry through the same voucher forms as always. An import button that guessed
//! would be a machine writing into the books, which is the one thing this app does not do.

use crate::books::is_cash_or_bank;
use crate::i18n::{Key, Lang};
use bookself_core::bank_statement::{self, BankStatement, Reconciliation};
use bookself_core::models::Company;
use bookself_core::{ledger, money};
use eframe::egui;
use rusqlite::Connection;

/// The window a reconciliation starts with: a cheque written on Friday usually clears on
/// Monday, so three days is the usual Indian answer.
const DEFAULT_WINDOW: &str = "3";

/// The widest window the screen accepts. A month of drift is not a reconciliation, it is a
/// guess: past this the two sides are being forced together.
const MAX_WINDOW: i64 = 90;

pub struct Bank {
    /// The statement file: typed, because every other path in this app is (the backups
    /// folder, the exports folder), and a file dialog is one more thing to fail at.
    path: String,
    ledger: String,
    window: String,
    statement: Option<BankStatement>,
    result: Option<Reconciliation>,
    /// The last thing that happened: a file read, the engine's complaint, or nothing.
    outcome: Option<String>,
    loaded_for: Option<i64>,
}

impl Bank {
    pub fn new() -> Self {
        Self {
            path: String::new(),
            ledger: String::new(),
            window: DEFAULT_WINDOW.to_string(),
            statement: None,
            result: None,
            outcome: None,
            loaded_for: None,
        }
    }

    /// Draw the screen. Reading and reconciling are the only two actions, and neither
    /// writes to the books, so there is nothing for the caller to reload.
    pub fn ui(&mut self, ui: &mut egui::Ui, conn: &Connection, company: &Company, lang: Lang) {
        if self.loaded_for != Some(company.id) {
            self.loaded_for = Some(company.id);
            self.statement = None;
            self.result = None;
            self.outcome = None;
            if self.window.trim().is_empty() {
                self.window = DEFAULT_WINDOW.to_string();
            }
        }

        let mut read = false;
        let mut reconcile = false;

        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::HeadingBankStatement));
            ui.separator();
            ui.label(lang.t(Key::FieldStatementFile));
            ui.add(
                egui::TextEdit::singleline(&mut self.path)
                    .hint_text("statement.csv")
                    .desired_width(320.0),
            );
            if ui.button(lang.t(Key::ActionReadFile)).clicked() {
                read = true;
            }
            ui.separator();
            ui.label(lang.t(Key::FieldWindowDays));
            ui.add(
                egui::TextEdit::singleline(&mut self.window)
                    .hint_text(DEFAULT_WINDOW)
                    .desired_width(40.0),
            );
        });

        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldLedger));
            ui.add(
                egui::TextEdit::singleline(&mut self.ledger)
                    .hint_text(lang.t(Key::HintLedgerName))
                    .desired_width(240.0),
            );
            egui::ComboBox::from_id_salt("bank-ledger")
                .selected_text(lang.t(Key::ActionChoose))
                .show_ui(ui, |ui| {
                    for name in ledger_choices(conn, company) {
                        ui.selectable_value(&mut self.ledger, name.clone(), name.as_str());
                    }
                });
            // Reading a fresh file invalidates the old reconciliation, so the button says
            // so by going quiet until there is a statement on screen.
            if ui
                .add_enabled(
                    self.statement.is_some(),
                    egui::Button::new(lang.t(Key::ActionReconcile)),
                )
                .clicked()
            {
                reconcile = true;
            }
        });

        if read {
            self.read(lang);
        }
        if reconcile {
            self.reconcile(conn, company, lang);
        }

        ui.separator();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.result.as_ref() {
                Some(result) => body(ui, result, lang),
                None => {
                    ui.label(lang.t(Key::MsgStatementFirst));
                }
            });

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
    }

    /// Read the file the path box names, and say what came out of it.
    fn read(&mut self, lang: Lang) {
        self.result = None;
        let path = self.path.trim().to_string();
        if path.is_empty() {
            self.statement = None;
            self.outcome = Some(lang.t(Key::MsgStatementFirst).to_string());
            return;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                self.statement = None;
                self.outcome = Some(format!("{} {error}", lang.t(Key::FieldStatementFile)));
                return;
            }
        };
        match BankStatement::parse(&text) {
            Ok(statement) => {
                let (money_in, money_out) = statement.totals();
                self.outcome = Some(lang.statement_read(
                    statement.lines.len(),
                    &money::format_amount(money_in),
                    &money::format_amount(money_out),
                ));
                self.statement = Some(statement);
            }
            Err(error) => {
                self.statement = None;
                self.outcome = Some(error.to_string());
            }
        }
    }

    /// Match the statement on screen against the ledger the picker names.
    fn reconcile(&mut self, conn: &Connection, company: &Company, lang: Lang) {
        let Some(statement) = self.statement.as_ref() else {
            self.outcome = Some(lang.t(Key::MsgStatementFirst).to_string());
            return;
        };
        let name = self.ledger.trim();
        if name.is_empty() {
            self.outcome = Some(lang.t(Key::MsgStatementFirst).to_string());
            return;
        }
        let window = match self.window.trim().parse::<i64>() {
            Ok(days) if (0..=MAX_WINDOW).contains(&days) => days,
            _ => {
                self.outcome = Some(lang.t(Key::MsgWindowDays).to_string());
                return;
            }
        };
        match bank_statement::reconcile(conn, company.id, name, statement, window) {
            Ok(result) => {
                self.result = Some(result);
                self.outcome = None;
            }
            Err(error) => {
                self.result = None;
                self.outcome = Some(error.to_string());
            }
        }
    }
}

impl Default for Bank {
    fn default() -> Self {
        Self::new()
    }
}

/// The ledgers a statement can belong to: the cash and bank ones first, because that is
/// what a bank statement is, and everything else after, because a wrong pick is still a
/// pick the engine can refuse.
fn ledger_choices(conn: &Connection, company: &Company) -> Vec<String> {
    let mut choices: Vec<String> = Vec::new();
    let Ok(list) = ledger::list(conn, company.id, None) else {
        return choices;
    };
    for wanted in [true, false] {
        for account in &list {
            if is_cash_or_bank(account) == wanted {
                choices.push(account.name.clone());
            }
        }
    }
    choices
}

fn body(ui: &mut egui::Ui, result: &Reconciliation, lang: Lang) {
    let (matched, only_statement, only_books) = result.counts();
    ui.label(lang.reconciled(matched, only_statement, only_books));

    ui.horizontal(|ui| {
        ui.label(lang.t(Key::FieldStatementClosing));
        match result.statement_closing {
            Some(closing) => ui.monospace(money::format_amount(closing)),
            None => ui.monospace("-"),
        };
        ui.separator();
        ui.label(lang.t(Key::FieldBookClosing));
        ui.monospace(money::format_amount(result.book_closing));
    });
    let difference = result
        .difference()
        .map(money::format_amount)
        .unwrap_or_default();
    ui.label(lang.difference_line(&difference));
    ui.add_space(6.0);

    ui.heading(lang.t(Key::HeadingMatched));
    let rows = result
        .matched
        .iter()
        .map(|hit| {
            [
                hit.statement.date.clone(),
                hit.book.voucher.clone(),
                hit.statement.narration.clone(),
                money::format_amount(hit.statement.amount),
                hit.gap_days.to_string(),
            ]
        })
        .collect();
    table(ui, "bank-matched", rows, lang);

    ui.add_space(6.0);
    ui.heading(lang.t(Key::HeadingOnlyStatement));
    let rows = result
        .only_in_statement
        .iter()
        .map(|line| {
            [
                line.date.clone(),
                String::new(),
                line.narration.clone(),
                money::format_amount(line.amount),
                String::new(),
            ]
        })
        .collect();
    table(ui, "bank-statement-only", rows, lang);

    ui.add_space(6.0);
    ui.heading(lang.t(Key::HeadingOnlyBooks));
    let rows = result
        .only_in_books
        .iter()
        .map(|line| {
            [
                line.date.clone(),
                line.voucher.clone(),
                line.particulars.clone(),
                money::format_amount(line.amount),
                String::new(),
            ]
        })
        .collect();
    table(ui, "bank-books-only", rows, lang);
}

/// One five-column list, or the words that say there is nothing in it.
fn table(ui: &mut egui::Ui, id: &str, rows: Vec<[String; 5]>, lang: Lang) {
    if rows.is_empty() {
        ui.label(lang.t(Key::MsgNothingOnSide));
        return;
    }
    let headers = [
        lang.t(Key::ColumnDate),
        lang.t(Key::ColumnVoucher),
        lang.t(Key::FieldNarration),
        lang.t(Key::ColumnAmount),
        lang.t(Key::ColumnGapDays),
    ];
    egui::Grid::new(id)
        .num_columns(5)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for header in headers {
                ui.strong(header);
            }
            ui.end_row();
            for row in rows {
                for cell in row {
                    ui.label(cell);
                }
                ui.end_row();
            }
        });
}
