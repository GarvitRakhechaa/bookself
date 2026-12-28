//! The edit log on screen: what changed, when, and by what.
//!
//! A read-only list, newest first, over a window of business days. Nothing here writes: the
//! lines are written by the engine's own writes (`bookself_core::editlog`), which is why a
//! refused change can never appear on it.

use crate::i18n::{Key, Lang};
use bookself_core::dates;
use bookself_core::editlog::{self, Action, Entry, Kind};
use bookself_core::models::Company;
use eframe::egui;
use rusqlite::Connection;

/// How many lines the screen asks for. The log is a history, not a ledger: a window of a
/// financial year is what a shop reads, and the newest are the ones it reads first.
const LIMIT: usize = 300;

pub struct EditLogView {
    from: String,
    to: String,
    rows: Vec<Entry>,
    /// The company the rows were read for, so switching books reloads them.
    loaded_for: Option<i64>,
    /// The engine's complaint, if reading the log failed.
    outcome: Option<String>,
}

impl EditLogView {
    pub fn new() -> Self {
        Self {
            from: String::new(),
            to: String::new(),
            rows: Vec::new(),
            loaded_for: None,
            outcome: None,
        }
    }

    /// Draw the screen. Returns nothing: the log is read-only.
    pub fn ui(&mut self, ui: &mut egui::Ui, conn: &Connection, company: &Company, lang: Lang) {
        let mut reload = false;
        if self.loaded_for != Some(company.id) {
            self.loaded_for = Some(company.id);
            // A blank range means the year so far, like every other screen in the window.
            self.from = company.fiscal_year_start.clone();
            self.to = dates::today();
            reload = true;
        }

        ui.heading(lang.t(Key::NavEditLog));
        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldDateFrom));
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.from)
                        .hint_text("2026-04-01")
                        .desired_width(100.0),
                )
                .changed()
            {
                reload = true;
            }
            ui.label(lang.t(Key::FieldDateTo));
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.to)
                        .hint_text("2027-03-31")
                        .desired_width(100.0),
                )
                .changed()
            {
                reload = true;
            }
            if ui.button(lang.t(Key::ActionRun)).clicked() {
                reload = true;
            }
        });
        ui.weak(lang.t(Key::MsgEditLogHint));

        if reload {
            match editlog::list(
                conn,
                company.id,
                Some(self.from.as_str()),
                Some(self.to.as_str()),
                LIMIT,
            ) {
                Ok(rows) => {
                    self.rows = rows;
                    self.outcome = None;
                }
                Err(error) => {
                    self.rows.clear();
                    self.outcome = Some(error.to_string());
                }
            }
        }

        ui.separator();
        if self.rows.is_empty() {
            ui.label(lang.t(Key::MsgNoChanges));
        } else {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("edit-log")
                        .num_columns(6)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            for heading in [
                                Key::ColumnWhen,
                                Key::ColumnWho,
                                Key::ColumnWhat,
                                Key::ColumnAction,
                                Key::ColumnName,
                                Key::ColumnDetail,
                            ] {
                                ui.strong(lang.t(heading));
                            }
                            ui.end_row();

                            for row in &self.rows {
                                ui.label(row.at.as_str());
                                // A file from before the people existed has no name on its
                                // lines, and says so with a dash rather than inventing one.
                                ui.label(who(row.user.as_str()));
                                ui.label(kind_label(row.kind, lang));
                                ui.label(action_label(row.action, lang));
                                ui.label(row.label.as_str());
                                ui.label(row.detail.as_str());
                                ui.end_row();
                            }
                        });
                });
        }

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
    }
}

impl Default for EditLogView {
    fn default() -> Self {
        Self::new()
    }
}

/// The name on the line, or a dash when the file did not know who was typing.
fn who(user: &str) -> &str {
    let user = user.trim();
    if user.is_empty() {
        "-"
    } else {
        user
    }
}

/// What kind of thing the line is about, in the shopkeeper's words.
fn kind_label(kind: Kind, lang: Lang) -> &'static str {
    match kind {
        Kind::Ledger => lang.t(Key::FieldLedger),
        Kind::Item => lang.t(Key::FieldItem),
        Kind::Voucher => lang.t(Key::ColumnVoucher),
        Kind::Company => lang.t(Key::NavShop),
    }
}

/// What was done to it.
fn action_label(action: Action, lang: Lang) -> &'static str {
    match action {
        Action::Created => lang.t(Key::LogCreated),
        Action::Altered => lang.t(Key::LogAltered),
        Action::Deleted => lang.t(Key::LogDeleted),
        Action::Cancelled => lang.t(Key::MsgCancelled),
    }
}
