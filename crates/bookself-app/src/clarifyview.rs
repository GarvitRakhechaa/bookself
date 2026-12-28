//! The clarification worksheet on screen: which vouchers have been looked at, and which have
//! not.
//!
//! This screen writes one small thing -- the mark behind
//! [`bookself_core::clarify`] -- and nothing else. It never posts, never cancels and never
//! touches a figure: the total in its own amount column is the voucher's total, read from the
//! books as the day book reads it.
//!
//! The working list is the point of the screen. A shop that wants to check last month's paper
//! picks *still to check*, marks each voucher as it goes, and watches the line above the table
//! count up: `38 of 52 vouchers looked at; 14 still to check.`

use crate::i18n::{Key, Lang};
use crate::vouchers::type_label;
use bookself_core::clarify::{self, Filter, Sheet};
use bookself_core::dates;
use bookself_core::models::Company;
use bookself_core::money;
use eframe::egui;
use rusqlite::Connection;

pub struct ClarifyView {
    from: String,
    to: String,
    filter: Filter,
    sheet: Option<Sheet>,
    /// The voucher the two buttons act on.
    chosen: Option<i64>,
    /// What the person is typing into the mark: the clearing day, and a note.
    cleared_on: String,
    note: String,
    /// The company the sheet was read for, so switching books reloads it.
    loaded_for: Option<i64>,
    /// The engine's word on the last thing that happened -- a mark, or a refusal.
    outcome: Option<String>,
}

impl ClarifyView {
    pub fn new() -> Self {
        Self {
            from: String::new(),
            to: String::new(),
            filter: Filter::All,
            sheet: None,
            chosen: None,
            cleared_on: String::new(),
            note: String::new(),
            loaded_for: None,
            outcome: None,
        }
    }

    /// Forget what is on screen: the books have changed under it (a voucher posted elsewhere,
    /// an import, a cancel) and the sheet has to be read again.
    pub fn invalidate(&mut self) {
        self.sheet = None;
        self.loaded_for = None;
    }

    /// Draw the screen. Returns whether a mark was written, so the shell can reload the books.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
    ) -> bool {
        let mut changed = false;
        let mut reload = false;
        if self.loaded_for != Some(company.id) {
            self.loaded_for = Some(company.id);
            // The financial year to date, like every other screen: the paper a shop checks is
            // the paper of the year it is in.
            self.from = company.fiscal_year_start.clone();
            self.to = dates::today();
            self.chosen = None;
            reload = true;
        }

        let mut asked_to_mark = false;
        let mut asked_to_unmark = false;

        ui.heading(lang.t(Key::NavClarify));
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
        ui.weak(lang.t(Key::MsgClarifyHint));

        ui.horizontal(|ui| {
            for filter in Filter::ALL {
                if ui
                    .selectable_label(self.filter == filter, filter_label(filter, lang))
                    .clicked()
                    && self.filter != filter
                {
                    self.filter = filter;
                    reload = true;
                }
            }
        });

        if reload {
            match clarify::sheet(conn, company.id, &self.from, &self.to, self.filter) {
                Ok(sheet) => {
                    self.sheet = Some(sheet);
                    self.outcome = None;
                }
                Err(error) => {
                    self.sheet = None;
                    self.outcome = Some(error.to_string());
                }
            }
        }

        if let Some(sheet) = self.sheet.as_ref() {
            ui.weak(lang.clarified_line(sheet.marked, sheet.unmarked));
        }
        ui.separator();

        // The table. A row is picked by pressing its voucher; the two buttons below act on the
        // picked row and nothing else, so a mark is never a slip of the mouse.
        let mut pick = self.chosen;
        let mut empty = false;
        if let Some(sheet) = self.sheet.as_ref() {
            empty = sheet.rows.is_empty();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(340.0)
                .show(ui, |ui| {
                    egui::Grid::new("clarify-sheet")
                        .num_columns(5)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            for heading in [
                                Key::ColumnDate,
                                Key::ColumnVoucher,
                                Key::ColumnDetail,
                                Key::ColumnAmount,
                                Key::ColumnLookedAt,
                            ] {
                                ui.strong(lang.t(heading));
                            }
                            ui.end_row();
                            for row in &sheet.rows {
                                ui.monospace(row.voucher.date.as_str());
                                let title = format!(
                                    "{} {}",
                                    type_label(row.voucher.voucher_type, lang),
                                    row.voucher.number
                                );
                                if ui
                                    .selectable_label(pick == Some(row.voucher.id), title)
                                    .clicked()
                                {
                                    pick = Some(row.voucher.id);
                                }
                                ui.weak(row.voucher.narration.as_str());
                                ui.monospace(money::format_amount(row.voucher.total));
                                match row.mark.as_ref() {
                                    Some(mark) => {
                                        let response =
                                            ui.label(lang.looked_at(mark.cleared_text()));
                                        if !mark.note.is_empty() {
                                            let _ = response.on_hover_text(mark.note_text());
                                        }
                                    }
                                    None => {
                                        ui.weak(lang.t(Key::MsgNotLookedAt));
                                    }
                                }
                                ui.end_row();
                            }
                        });
                });
        }
        if empty {
            ui.label(lang.t(Key::MsgNoVouchers));
        }

        if pick != self.chosen {
            self.chosen = pick;
            // The editor starts from what the mark already says, so a correction is an edit
            // rather than a retype.
            let (cleared_on, note) = self
                .sheet
                .as_ref()
                .and_then(|sheet| sheet.rows.iter().find(|row| Some(row.voucher.id) == pick))
                .and_then(|row| row.mark.as_ref())
                .map(|mark| (mark.cleared_text().to_string(), mark.note.clone()))
                .unwrap_or_default();
            self.cleared_on = cleared_on;
            self.note = note;
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldClearedOn));
            ui.add(
                egui::TextEdit::singleline(&mut self.cleared_on)
                    .hint_text("2026-12-26")
                    .desired_width(100.0),
            );
            ui.label(lang.t(Key::FieldNote));
            ui.add(egui::TextEdit::singleline(&mut self.note).desired_width(240.0));
        });
        ui.horizontal(|ui| {
            let has_choice = self.chosen.is_some();
            if ui
                .add_enabled(
                    has_choice,
                    egui::Button::new(lang.t(Key::ActionMarkClarified)),
                )
                .clicked()
            {
                asked_to_mark = true;
            }
            if ui
                .add_enabled(has_choice, egui::Button::new(lang.t(Key::ActionUnmark)))
                .clicked()
            {
                asked_to_unmark = true;
            }
        });

        if asked_to_mark {
            if let Some(id) = self.chosen {
                let number = self.number_of(id);
                self.outcome = Some(
                    match clarify::mark(
                        conn,
                        company.id,
                        id,
                        Some(self.cleared_on.as_str()),
                        self.note.as_str(),
                    ) {
                        Ok(_) => {
                            changed = true;
                            lang.marked_clarified(&number)
                        }
                        Err(error) => error.to_string(),
                    },
                );
                reload = true;
            }
        }
        if asked_to_unmark {
            if let Some(id) = self.chosen {
                let number = self.number_of(id);
                self.outcome = Some(match clarify::unmark(conn, company.id, id) {
                    Ok(true) => {
                        changed = true;
                        self.cleared_on.clear();
                        self.note.clear();
                        lang.mark_taken_off(&number)
                    }
                    Ok(false) => lang.t(Key::MsgNoMark).to_string(),
                    Err(error) => error.to_string(),
                });
                reload = true;
            }
        }
        if reload {
            if let Ok(sheet) = clarify::sheet(conn, company.id, &self.from, &self.to, self.filter) {
                self.sheet = Some(sheet);
            }
        }

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
        changed
    }

    /// The number of a voucher on screen, for the line the screen says after a mark.
    fn number_of(&self, id: i64) -> String {
        self.sheet
            .as_ref()
            .and_then(|sheet| {
                sheet
                    .rows
                    .iter()
                    .find(|row| row.voucher.id == id)
                    .map(|row| row.voucher.number.clone())
            })
            .unwrap_or_default()
    }
}

impl Default for ClarifyView {
    fn default() -> Self {
        Self::new()
    }
}

/// What a filter is called on screen.
fn filter_label(filter: Filter, lang: Lang) -> &'static str {
    match filter {
        Filter::All => lang.t(Key::FilterAll),
        Filter::Marked => lang.t(Key::FilterMarked),
        Filter::Unmarked => lang.t(Key::FilterUnmarked),
    }
}
