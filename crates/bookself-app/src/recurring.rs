//! The recurring vouchers screen: what comes round again, and the button that posts it.
//!
//! The engine does the work ([`bookself_core::recurring`]): a template holds the ledgers, the
//! amount, the cadence and the date it next falls due, and `post_due` posts the ones that have
//! arrived **through the entry form's own door**, so the number series, the GST split and the
//! audit trail are the same ones the rest of the app has. This screen adds no arithmetic and
//! no rule of its own: it shows the templates, offers the button, and repeats whatever the
//! engine said -- including the templates it refused, one reason each.
//!
//! Nothing here posts by itself. A shop that came back from a month away finds its rent
//! waiting on this tab, and presses a button.

use crate::i18n::{Key, Lang};
use crate::vouchers::type_label;
use bookself_core::models::{Company, VoucherType};
use bookself_core::recurring::{self as core_recurring, Recurring as Template};
use bookself_core::{dates, money};
use eframe::egui;
use rusqlite::Connection;

/// A transfer and a journal are two legs; a sale and a purchase are a party and a rate.
fn two_legs(kind: VoucherType) -> bool {
    matches!(
        kind,
        VoucherType::Receipt | VoucherType::Payment | VoucherType::Contra | VoucherType::Journal
    )
}

pub struct Recurring {
    rows: Vec<Template>,
    /// The templates whose date has arrived, counted on the same reload as the rows.
    due: usize,
    // The form: a template about to be made.
    label: String,
    kind: VoucherType,
    first_ledger: String,
    second_ledger: String,
    amount: String,
    every_days: String,
    next_due: String,
    narration: String,
    outcome: Option<String>,
    /// The templates the last press could not post, with the engine's own reason.
    refusals: Vec<(String, String)>,
    loaded_for: Option<i64>,
}

impl Recurring {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            due: 0,
            label: String::new(),
            kind: VoucherType::Payment,
            first_ledger: String::new(),
            second_ledger: String::new(),
            amount: String::new(),
            every_days: "30".to_string(),
            next_due: dates::today(),
            narration: String::new(),
            outcome: None,
            refusals: Vec::new(),
            loaded_for: None,
        }
    }

    /// The list is per company, so switching company reloads it.
    pub fn invalidate(&mut self) {
        self.loaded_for = None;
    }

    /// `true` when something was posted or changed, so the caller can reload the books.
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
        let mut post = false;
        let mut pause: Option<(i64, bool)> = None;
        let mut remove: Option<i64> = None;
        let mut save = false;

        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::HeadingRecurring));
            ui.separator();
            if ui.button(lang.t(Key::ActionPostDue)).clicked() {
                post = true;
            }
            if self.due == 0 {
                ui.label(lang.t(Key::MsgNothingDue));
            } else {
                ui.label(lang.recurring_due(self.due));
            }
        });
        ui.add_space(4.0);

        if let Some(outcome) = self.outcome.as_deref() {
            ui.label(outcome);
        }
        for (label, reason) in &self.refusals {
            ui.monospace(format!("{label}: {reason}"));
        }
        if self.outcome.is_some() || !self.refusals.is_empty() {
            ui.add_space(2.0);
        }

        if self.rows.is_empty() {
            ui.label(lang.t(Key::MsgNoRecurring));
        } else {
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("recurring")
                        .num_columns(9)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong(lang.t(Key::FieldRecurringLabel));
                            ui.strong(lang.t(Key::ColumnType));
                            ui.strong(lang.t(Key::ColumnLedger));
                            ui.strong(lang.t(Key::ColumnAmount));
                            ui.strong(lang.t(Key::FieldEveryDays));
                            ui.strong(lang.t(Key::FieldNextDue));
                            ui.strong(lang.t(Key::ColumnVoucher));
                            ui.label("");
                            ui.label("");
                            ui.end_row();

                            for row in &self.rows {
                                let legs = if row.second_ledger.trim().is_empty() {
                                    row.first_ledger.clone()
                                } else {
                                    format!("{} / {}", row.first_ledger, row.second_ledger)
                                };
                                ui.label(row.label.as_str());
                                ui.label(type_label(row.voucher_type, lang));
                                ui.label(legs);
                                ui.monospace(money::format_amount(row.amount));
                                ui.monospace(row.every_days.to_string());
                                ui.monospace(row.next_due.as_str());
                                ui.label(row.last_voucher.as_deref().unwrap_or("-"));
                                let action = if row.is_active {
                                    lang.t(Key::ActionPause)
                                } else {
                                    lang.t(Key::ActionResume)
                                };
                                if ui.button(action).clicked() {
                                    pause = Some((row.id, !row.is_active));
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
        ui.heading(lang.t(Key::HeadingRecurringForm));
        ui.add_space(4.0);

        egui::Grid::new("recurring-form")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(lang.t(Key::FieldRecurringLabel));
                ui.add(
                    egui::TextEdit::singleline(&mut self.label)
                        .hint_text(lang.t(Key::HintRecurringLabel))
                        .desired_width(220.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::ColumnType));
                egui::ComboBox::from_id_salt("recurring-kind")
                    .selected_text(type_label(self.kind, lang))
                    .show_ui(ui, |ui| {
                        for kind in core_recurring::REPEATABLE {
                            ui.selectable_value(&mut self.kind, kind, type_label(kind, lang));
                        }
                    });
                ui.end_row();

                let first = if two_legs(self.kind) {
                    lang.t(Key::FieldFrom)
                } else {
                    lang.t(Key::FieldParty)
                };
                ui.label(first);
                ui.add(
                    egui::TextEdit::singleline(&mut self.first_ledger)
                        .hint_text(lang.t(Key::HintParty))
                        .desired_width(220.0),
                );
                ui.end_row();

                if two_legs(self.kind) {
                    ui.label(lang.t(Key::FieldTo));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.second_ledger)
                            .hint_text(lang.t(Key::HintParty))
                            .desired_width(220.0),
                    );
                    ui.end_row();
                }

                ui.label(lang.t(Key::ColumnAmount));
                ui.add(
                    egui::TextEdit::singleline(&mut self.amount)
                        .hint_text(lang.t(Key::HintAmount))
                        .desired_width(140.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldEveryDays));
                ui.add(
                    egui::TextEdit::singleline(&mut self.every_days)
                        .hint_text("30")
                        .desired_width(80.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldNextDue));
                ui.add(
                    egui::TextEdit::singleline(&mut self.next_due)
                        .hint_text("2026-04-05")
                        .desired_width(120.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldNarration));
                ui.add(
                    egui::TextEdit::singleline(&mut self.narration)
                        .hint_text(lang.t(Key::HintNarration))
                        .desired_width(320.0),
                );
                ui.end_row();
            });

        ui.add_space(4.0);
        if ui.button(lang.t(Key::ActionCreate)).clicked() {
            save = true;
        }

        if post {
            match core_recurring::post_due(conn, company, &dates::today()) {
                Ok(outcome) => {
                    changed = !outcome.posted.is_empty();
                    self.refusals = outcome.refused.clone();
                    self.outcome = Some(lang.recurring_posted(
                        outcome.posted.len(),
                        outcome.refused.len(),
                    ));
                }
                Err(error) => {
                    self.refusals.clear();
                    self.outcome = Some(error.to_string());
                }
            }
            self.refresh(conn, company);
        }

        if let Some((id, active)) = pause {
            self.outcome = Some(match core_recurring::set_active(conn, company.id, id, active) {
                Ok(template) => lang.recurring_paused(&template.label, active),
                Err(error) => error.to_string(),
            });
            self.refresh(conn, company);
            changed = true;
        }

        if let Some(id) = remove {
            self.outcome = Some(match core_recurring::delete(conn, company.id, id) {
                Ok(()) => lang.t(Key::MsgRecurringDeleted).to_string(),
                Err(error) => error.to_string(),
            });
            self.refresh(conn, company);
            changed = true;
        }

        if save {
            // The call first, the message after: `create` borrows the form, `start_creating`
            // borrows it mutably, and a shop that typed a wrong amount should get the engine's
            // sentence rather than an empty form.
            let made = self.create(conn, company);
            self.outcome = Some(match made {
                Ok(label) => {
                    self.start_creating();
                    lang.recurring_created(&label)
                }
                Err(message) => message,
            });
            self.refresh(conn, company);
            changed = true;
        }

        changed
    }

    /// Make the template the form describes. The engine judges it; this only hands it over.
    fn create(&self, conn: &Connection, company: &Company) -> Result<String, String> {
        let input = core_recurring::NewRecurring {
            label: &self.label,
            voucher_type: self.kind,
            first_ledger: &self.first_ledger,
            second_ledger: if two_legs(self.kind) {
                Some(self.second_ledger.as_str())
            } else {
                None
            },
            state_code: None,
            rate_bp: 0,
            // A figure the engine will refuse is a figure the shopkeeper should see refused;
            // zero is what a blank amount parses to, and the engine names it.
            amount: money::parse_amount(&self.amount).unwrap_or(0),
            narration: &self.narration,
            every_days: self.every_days.trim().parse::<i64>().unwrap_or(0),
            next_due: &self.next_due,
        };
        let template =
            core_recurring::create(conn, company, &input).map_err(|error| error.to_string())?;
        Ok(template.label)
    }

    /// A blank form, dated today: the shop's next template usually starts now.
    fn start_creating(&mut self) {
        self.label.clear();
        self.first_ledger.clear();
        self.second_ledger.clear();
        self.amount.clear();
        self.every_days = "30".to_string();
        self.next_due = dates::today();
        self.narration.clear();
    }

    /// Read the templates, and count the ones that have come due today.
    fn refresh(&mut self, conn: &Connection, company: &Company) {
        self.rows = core_recurring::list(conn, company.id).unwrap_or_default();
        self.due = core_recurring::due_on(conn, company.id, &dates::today())
            .map(|due| due.len())
            .unwrap_or(0);
        self.loaded_for = Some(company.id);
    }
}

impl Default for Recurring {
    fn default() -> Self {
        Self::new()
    }
}
