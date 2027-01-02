//! The physical count: what the shelf actually holds, against what the books say.
//!
//! The stock journal entry form asks a shopkeeper to already know the difference -- type
//! `-2.5` for the 2.5 that is broken. A count asks the opposite question. The screen lists
//! every item at the quantity the books believe (`stock::positions`), the shopkeeper types
//! what is really there, and the difference of each row becomes one signed stock journal
//! line through the same engine call the entry form posts. No money moves, no ledger line
//! is written, and the rate stays the shelf's moving average, exactly as a stock journal
//! has always worked (m113).
//!
//! The one rule that makes this screen safe: **a blank box is not a zero.** It means the
//! item was not counted, so the row is skipped. Taking a blank as zero would write off
//! every item nobody walked to the shelf to check.

use crate::calendar;
use crate::i18n::{Key, Lang};
use bookself_core::items;
use bookself_core::models::Company;
use bookself_core::stock;
use bookself_core::voucher::{self, StockJournalInput};
use eframe::egui;
use rusqlite::Connection;

/// One item on the count list: what the books say, and what was typed beside it.
struct Row {
    item: String,
    unit: String,
    /// Milli-units the books believe are on the shelf, signed.
    book: i64,
    /// The counted quantity as typed. Blank means not counted -- never zero.
    counted: String,
}

/// One line the count will post: an item and its signed difference, in milli-units.
/// Positive brings goods back in, negative takes them out, like every stock journal line.
#[derive(Debug, PartialEq, Eq)]
struct PlanLine {
    item: String,
    difference: i64,
}

/// Work out which stock journal lines this count posts, without writing anything.
///
/// A blank box skips its row. A row whose counted quantity matches the books posts
/// nothing either. Anything else posts the difference, counted minus book. A quantity
/// that does not parse -- a negative, or words -- stops the whole count with the item
/// named, rather than posting half a shelf and calling it counted.
fn plan(rows: &[Row]) -> Result<Vec<PlanLine>, String> {
    let mut out = Vec::new();
    for row in rows {
        let text = row.counted.trim();
        if text.is_empty() {
            continue;
        }
        let counted =
            items::parse_quantity(text).map_err(|error| format!("{}: {error}", row.item))?;
        let difference = counted - row.book;
        if difference != 0 {
            out.push(PlanLine {
                item: row.item.clone(),
                difference,
            });
        }
    }
    Ok(out)
}

/// The difference column for one row: signed, as `+2.5` / `-2.5` / `0`.
fn difference_text(row: &Row) -> String {
    let text = row.counted.trim();
    if text.is_empty() {
        return "-".to_string();
    }
    match items::parse_quantity(text) {
        Ok(counted) => {
            let difference = counted - row.book;
            if difference > 0 {
                format!("+{}", items::quantity_text(difference))
            } else {
                items::quantity_text(difference)
            }
        }
        Err(_) => "?".to_string(),
    }
}

/// The physical count screen's state, kept between frames like every other screen's.
pub struct Count {
    date: String,
    reason: String,
    rows: Vec<Row>,
    outcome: Option<String>,
    loaded_for: Option<i64>,
}

impl Count {
    pub fn new() -> Self {
        Self {
            date: String::new(),
            reason: String::new(),
            rows: Vec::new(),
            outcome: None,
            loaded_for: None,
        }
    }

    /// The list is per company, so switching company reloads it; reopening the screen
    /// re-reads the shelf the books believe in.
    pub fn invalidate(&mut self) {
        self.loaded_for = None;
    }

    /// Fill the list from the stock book: every active item at its book quantity, with
    /// an empty box beside it. Typed counts do not survive a reload -- the shelf may
    /// have moved since they were typed.
    fn refresh(&mut self, conn: &Connection, company: &Company) {
        self.rows = stock::positions(conn, company.id, true)
            .unwrap_or_default()
            .into_iter()
            .map(|position| Row {
                item: position.item_name,
                unit: position.unit,
                book: position.qty,
                counted: String::new(),
            })
            .collect();
        self.loaded_for = Some(company.id);
    }

    /// Draw the screen. Returns whether the books changed, so the window reloads.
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
        let mut post_clicked = false;

        ui.heading(lang.t(Key::NavPhysicalCount));
        ui.weak(lang.t(Key::MsgCountBlank));
        ui.add_space(8.0);

        egui::Grid::new("physical-count-head")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                let date_label = ui.label(lang.t(Key::ColumnDate));
                calendar::date_field(ui, "count-date", lang, &mut self.date, "2026-04-01", 120.0)
                    .labelled_by(date_label.id);
                ui.end_row();

                let reason_label = ui.label(lang.t(Key::FieldNarration));
                ui.add(egui::TextEdit::singleline(&mut self.reason).desired_width(320.0))
                    .labelled_by(reason_label.id);
                ui.end_row();
            });

        ui.add_space(8.0);

        if self.rows.is_empty() {
            ui.label(lang.t(Key::MsgCountNoItems));
        } else {
            egui::ScrollArea::vertical()
                .id_salt("physical-count-list")
                .max_height(320.0)
                .show(ui, |ui| {
                    egui::Grid::new("physical-count-lines")
                        .num_columns(4)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong(lang.t(Key::ColumnItem));
                            ui.strong(lang.t(Key::ColumnBookQty));
                            ui.strong(lang.t(Key::ColumnCounted));
                            ui.strong(lang.t(Key::ColumnDifference));
                            ui.end_row();
                            for row in &mut self.rows {
                                ui.label(row.item.as_str());
                                let book = if row.unit.is_empty() {
                                    items::quantity_text(row.book)
                                } else {
                                    format!("{} {}", items::quantity_text(row.book), row.unit)
                                };
                                ui.monospace(book);
                                ui.add(
                                    egui::TextEdit::singleline(&mut row.counted)
                                        .desired_width(90.0),
                                );
                                ui.monospace(difference_text(row));
                                ui.end_row();
                            }
                        });
                });

            ui.add_space(8.0);

            // What posting would do right now, read off the same plan the button posts:
            // the button only wakes up when there is a difference to write.
            let planned = plan(&self.rows);
            let can_post = matches!(&planned, Ok(lines) if !lines.is_empty());
            let any_counted = self.rows.iter().any(|row| !row.counted.trim().is_empty());
            match &planned {
                Err(error) => {
                    ui.label(error.as_str());
                }
                Ok(lines) if lines.is_empty() && any_counted => {
                    ui.weak(lang.t(Key::MsgCountMatches));
                }
                _ => {}
            }
            if ui
                .add_enabled(can_post, egui::Button::new(lang.t(Key::ActionPostCount)))
                .clicked()
            {
                post_clicked = true;
            }
        }

        if post_clicked {
            changed = self.post(conn, company, lang);
        }

        if let Some(outcome) = self.outcome.as_deref() {
            ui.label(outcome);
        }
        changed
    }

    /// Post the count as one stock journal: the differences, at the shelf's own average
    /// rate, with the reason the shopkeeper typed -- or the screen's own name when the
    /// box was left blank. Afterwards the list is re-read, so the book column shows the
    /// shelf the count just left behind.
    fn post(&mut self, conn: &Connection, company: &Company, lang: Lang) -> bool {
        let lines = match plan(&self.rows) {
            Ok(lines) if !lines.is_empty() => lines,
            Ok(_) => {
                self.outcome = Some(lang.t(Key::MsgCountMatches).to_string());
                return false;
            }
            Err(error) => {
                self.outcome = Some(error);
                return false;
            }
        };
        let signed: Vec<stock::SignedLine<'_>> = lines
            .iter()
            .map(|line| stock::SignedLine {
                item: line.item.as_str(),
                quantity: line.difference,
                rate: None,
            })
            .collect();
        let date = self.date.trim().to_string();
        let reason = self.reason.trim();
        let narration = if reason.is_empty() {
            lang.t(Key::NavPhysicalCount).to_string()
        } else {
            reason.to_string()
        };
        match voucher::stock_journal(
            conn,
            company,
            &StockJournalInput {
                date: (!date.is_empty()).then_some(date.as_str()),
                narration: &narration,
                number: None,
            },
            &signed,
        ) {
            Ok(posted) => {
                self.outcome = Some(format!(
                    "{} {}",
                    lang.t(Key::MsgVoucherPosted),
                    posted.voucher.number
                ));
                self.reason.clear();
                self.refresh(conn, company);
                true
            }
            Err(error) => {
                self.outcome = Some(error.to_string());
                false
            }
        }
    }
}

impl Default for Count {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(item: &str, book: i64, counted: &str) -> Row {
        Row {
            item: item.to_string(),
            unit: "pcs".to_string(),
            book,
            counted: counted.to_string(),
        }
    }

    #[test]
    fn a_blank_box_is_skipped_not_taken_as_zero() {
        // The shelf believes in 10; nobody counted this item. Posting a count with a
        // blank here must not write the 10 off.
        let rows = vec![row("Soap", 10_000, "")];
        assert_eq!(plan(&rows), Ok(vec![]));
    }

    #[test]
    fn a_count_that_matches_the_books_posts_nothing() {
        let rows = vec![row("Soap", 10_000, "10"), row("Oil", 2_500, "2.5")];
        assert_eq!(plan(&rows), Ok(vec![]));
    }

    #[test]
    fn a_short_count_posts_the_difference_outwards() {
        let rows = vec![row("Soap", 10_000, "7.5")];
        assert_eq!(
            plan(&rows),
            Ok(vec![PlanLine {
                item: "Soap".to_string(),
                difference: -2_500,
            }])
        );
    }

    #[test]
    fn an_excess_count_posts_the_difference_inwards() {
        let rows = vec![row("Soap", 10_000, "12")];
        assert_eq!(
            plan(&rows),
            Ok(vec![PlanLine {
                item: "Soap".to_string(),
                difference: 2_000,
            }])
        );
    }

    #[test]
    fn only_the_differing_rows_are_posted() {
        let rows = vec![
            row("Soap", 10_000, "10"),
            row("Oil", 5_000, "4"),
            row("Rice", 8_000, ""),
        ];
        assert_eq!(
            plan(&rows),
            Ok(vec![PlanLine {
                item: "Oil".to_string(),
                difference: -1_000,
            }])
        );
    }

    #[test]
    fn a_negative_count_is_refused_and_named() {
        let rows = vec![row("Soap", 10_000, "-1")];
        let error = plan(&rows).expect_err("a negative count cannot post");
        assert!(
            error.contains("Soap"),
            "the refusal names the item: {error}"
        );
    }

    #[test]
    fn words_instead_of_a_count_are_refused() {
        let rows = vec![row("Soap", 10_000, "ten")];
        assert!(plan(&rows).is_err());
    }

    #[test]
    fn the_difference_column_shows_the_sign() {
        assert_eq!(difference_text(&row("Soap", 10_000, "12")), "+2");
        assert_eq!(difference_text(&row("Soap", 10_000, "7.5")), "-2.5");
        assert_eq!(difference_text(&row("Soap", 10_000, "10")), "0");
        assert_eq!(difference_text(&row("Soap", 10_000, "")), "-");
        assert_eq!(difference_text(&row("Soap", 10_000, "ten")), "?");
    }
}
