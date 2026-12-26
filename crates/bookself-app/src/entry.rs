//! The voucher entry screen: fill a form, read the numbers the engine will post,
//! then post through the engine.
//!
//! No arithmetic lives here. The tax split and the total come from
//! `voucher::quote_sale` / `voucher::quote_purchase`, the number comes from
//! `voucher::next_number_preview`, and the post goes through `voucher::sale` /
//! `voucher::purchase` -- the same calls `tests/entry.rs` in the core crate pins down.
//! If the window and the books ever disagree, the core is right.

use crate::i18n::{Key, Lang};
use bookself_core::models::{Company, VoucherType};
use bookself_core::voucher::{self, GstQuote, PurchaseInput, SaleInput};
use bookself_core::{chart, company as companies, dates, ledger, money};
use eframe::egui;
use rusqlite::Connection;

/// Which voucher the form is building.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Sale,
    Purchase,
}

impl Kind {
    /// The tab and heading text.
    pub fn heading(self, lang: Lang) -> &'static str {
        match self {
            Self::Sale => lang.t(Key::NavSale),
            Self::Purchase => lang.t(Key::NavPurchase),
        }
    }

    /// The chart group a new party ledger lands in; also the list the picker offers.
    fn party_group(self) -> &'static str {
        match self {
            Self::Sale => chart::GROUP_DEBTORS,
            Self::Purchase => chart::GROUP_CREDITORS,
        }
    }

    fn party_label(self, lang: Lang) -> &'static str {
        match self {
            Self::Sale => lang.t(Key::FieldParty),
            Self::Purchase => lang.t(Key::FieldSupplier),
        }
    }

    fn voucher_type(self) -> VoucherType {
        match self {
            Self::Sale => VoucherType::Sale,
            Self::Purchase => VoucherType::Purchase,
        }
    }
}

/// What the preview panel has to show.
enum Preview {
    /// Not enough typed in yet.
    Waiting,
    /// The engine refused the input; show its words, not ours.
    Refused(String),
    Quoted(GstQuote),
}

/// The entry form's own state. The database is the truth for everything else.
pub struct Entry {
    kind: Kind,
    date: String,
    party: String,
    state: String,
    rate_bp: i64,
    amount: String,
    narration: String,
    /// Notes from the last post ("created new ledger ..."), kept next to the form.
    notes: Vec<String>,
    /// The last thing the engine said: a posted number, or an error.
    outcome: Option<String>,
    /// Which company the date was seeded from, so typing is never overwritten.
    seeded_for: Option<i64>,
}

impl Entry {
    pub fn new() -> Self {
        Self {
            kind: Kind::Sale,
            date: String::new(),
            party: String::new(),
            state: String::new(),
            rate_bp: 1800,
            amount: String::new(),
            narration: String::new(),
            notes: Vec::new(),
            outcome: None,
            seeded_for: None,
        }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Switch between the sale and purchase form, keeping what was typed.
    pub fn set_kind(&mut self, kind: Kind) {
        if self.kind != kind {
            self.kind = kind;
            self.notes.clear();
            self.outcome = None;
        }
    }

    /// Seed the date once per company: the first day of its financial year unless
    /// today already falls inside it. Called on every reload, so it must not stomp
    /// on a half-typed date -- hence the `seeded_for` guard.
    pub fn sync_date(&mut self, company: &Company) {
        if self.seeded_for == Some(company.id) {
            return;
        }
        self.seeded_for = Some(company.id);
        self.date = default_date(company);
    }

    /// Draw the form. Returns true when a voucher was posted, so the caller reloads.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
    ) -> bool {
        let choices = self.party_choices(conn, company);
        let number = voucher::next_number_preview(conn, company, self.kind.voucher_type())
            .unwrap_or_else(|error| error.to_string());
        let mut post_clicked = false;
        let mut clear_clicked = false;

        ui.horizontal(|ui| {
            ui.heading(self.kind.heading(lang));
            ui.separator();
            ui.label(lang.t(Key::RowNextNumber));
            ui.monospace(number);
        });
        ui.add_space(6.0);

        egui::Grid::new("voucher-entry")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label(lang.t(Key::ColumnDate));
                ui.add(
                    egui::TextEdit::singleline(&mut self.date)
                        .hint_text("2026-04-01")
                        .desired_width(120.0),
                );
                ui.end_row();

                ui.label(self.kind.party_label(lang));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.party)
                            .hint_text(lang.t(Key::HintParty))
                            .desired_width(240.0),
                    );
                    egui::ComboBox::from_id_salt("entry-party")
                        .selected_text(lang.t(Key::ActionChoose))
                        .show_ui(ui, |ui| {
                            if choices.is_empty() {
                                ui.label(lang.t(Key::NoLedgerYet));
                            }
                            for name in &choices {
                                ui.selectable_value(&mut self.party, name.clone(), name.as_str());
                            }
                        });
                });
                ui.end_row();

                ui.label(lang.t(Key::FieldPlaceOfSupply));
                ui.add(
                    egui::TextEdit::singleline(&mut self.state)
                        .hint_text(lang.t(Key::HintStateCode))
                        .desired_width(80.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldGstRate));
                let rate_text = format!("{} %", self.rate_bp / 100);
                egui::ComboBox::from_id_salt("entry-rate")
                    .selected_text(rate_text)
                    .show_ui(ui, |ui| {
                        for percent in [0_i64, 5, 12, 18, 28] {
                            ui.selectable_value(
                                &mut self.rate_bp,
                                percent * 100,
                                format!("{percent} %"),
                            );
                        }
                    });
                ui.end_row();

                ui.label(lang.t(Key::FieldTaxable));
                ui.add(
                    egui::TextEdit::singleline(&mut self.amount)
                        .hint_text(lang.t(Key::HintAmount))
                        .desired_width(160.0),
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

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(lang.t(Key::ActionPost)).clicked() {
                post_clicked = true;
            }
            if ui.button(lang.t(Key::ActionClear)).clicked() {
                clear_clicked = true;
            }
        });

        ui.separator();
        ui.heading(lang.t(Key::HeadingPreview));
        ui.add_space(4.0);

        let preview = self.preview(conn, company);
        match &preview {
            Preview::Waiting => {
                ui.label(lang.t(Key::MsgQuoteWaiting));
            }
            Preview::Refused(message) => {
                ui.colored_label(egui::Color32::from_rgb(176, 42, 24), message.as_str());
            }
            Preview::Quoted(quote) => self.quote_panel(ui, quote, lang),
        }

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }

        if clear_clicked {
            self.clear();
        }
        if post_clicked {
            return self.post(conn, company, lang);
        }
        false
    }

    /// The totals and the two sides, in the order the voucher will be stored.
    fn quote_panel(&self, ui: &mut egui::Ui, quote: &GstQuote, lang: Lang) {
        egui::Grid::new("entry-summary")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(lang.t(Key::RowTaxable));
                ui.monospace(money::format_amount(quote.taxable));
                ui.end_row();
                ui.label(lang.t(Key::RowGst));
                ui.monospace(money::format_amount(quote.tax()));
                ui.end_row();
                ui.label(lang.t(Key::RowGrandTotal));
                ui.monospace(money::format_amount(quote.total));
                ui.end_row();
            });

        ui.add_space(6.0);
        let rows = self.legs(quote);
        let mut debit = 0_i64;
        let mut credit = 0_i64;
        egui::Grid::new("entry-legs")
            .num_columns(3)
            .striped(true)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for (name, is_debit, amount) in &rows {
                    ui.label(name.as_str());
                    ui.label(if *is_debit {
                        lang.t(Key::SideDebit)
                    } else {
                        lang.t(Key::SideCredit)
                    });
                    ui.monospace(money::format_amount(*amount));
                    ui.end_row();
                }
            });
        for (_, is_debit, amount) in &rows {
            if *is_debit {
                debit += amount;
            } else {
                credit += amount;
            }
        }

        ui.add_space(4.0);
        let verdict = format!(
            "{} {}   {} {}",
            lang.t(Key::SideDebit),
            money::format_amount(debit),
            lang.t(Key::SideCredit),
            money::format_amount(credit)
        );
        if debit == credit {
            ui.colored_label(egui::Color32::from_rgb(24, 116, 60), verdict);
        } else {
            ui.colored_label(egui::Color32::from_rgb(176, 42, 24), verdict);
        }

        for note in &quote.notes {
            ui.label(note.as_str());
        }
        for note in &self.notes {
            ui.label(note.as_str());
        }
    }

    /// The voucher legs, named the way the chart of accounts names them.
    fn legs(&self, quote: &GstQuote) -> Vec<(String, bool, i64)> {
        let party = self.party.trim().to_string();
        let mut rows = Vec::with_capacity(6);
        match self.kind {
            Kind::Sale => {
                rows.push((party, true, quote.total));
                rows.push((chart::LEDGER_SALES.to_string(), false, quote.taxable));
                if quote.cgst > 0 {
                    rows.push((chart::LEDGER_CGST_OUTPUT.to_string(), false, quote.cgst));
                    rows.push((chart::LEDGER_SGST_OUTPUT.to_string(), false, quote.sgst));
                }
                if quote.igst > 0 {
                    rows.push((chart::LEDGER_IGST_OUTPUT.to_string(), false, quote.igst));
                }
            }
            Kind::Purchase => {
                rows.push((chart::LEDGER_PURCHASE.to_string(), true, quote.taxable));
                if quote.cgst > 0 {
                    rows.push((chart::LEDGER_CGST_INPUT.to_string(), true, quote.cgst));
                    rows.push((chart::LEDGER_SGST_INPUT.to_string(), true, quote.sgst));
                }
                if quote.igst > 0 {
                    rows.push((chart::LEDGER_IGST_INPUT.to_string(), true, quote.igst));
                }
                rows.push((party, false, quote.total));
            }
        }
        rows
    }

    /// Ask the engine what this entry would do. Reads only; nothing is written.
    fn preview(&self, conn: &Connection, company: &Company) -> Preview {
        let party = self.party.trim();
        if party.is_empty() || self.amount.trim().is_empty() {
            return Preview::Waiting;
        }
        let taxable = match money::parse_amount(&self.amount) {
            Ok(paise) => paise,
            Err(error) => return Preview::Refused(error.to_string()),
        };
        let state = optional(&self.state);
        let date = optional(&self.date);
        let quoted = match self.kind {
            Kind::Sale => voucher::quote_sale(
                conn,
                company,
                &SaleInput {
                    party,
                    taxable,
                    gst_rate_bp: self.rate_bp,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    ..Default::default()
                },
            ),
            Kind::Purchase => voucher::quote_purchase(
                conn,
                company,
                &PurchaseInput {
                    supplier: party,
                    taxable,
                    gst_rate_bp: self.rate_bp,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    ..Default::default()
                },
            ),
        };
        match quoted {
            Ok(quote) => Preview::Quoted(quote),
            Err(error) => Preview::Refused(error.to_string()),
        }
    }

    /// Post through the engine. Returns true when the books changed.
    fn post(&mut self, conn: &Connection, company: &Company, lang: Lang) -> bool {
        let taxable = match money::parse_amount(&self.amount) {
            Ok(paise) => paise,
            Err(error) => {
                self.outcome = Some(error.to_string());
                return false;
            }
        };
        let state = optional(&self.state);
        let date = optional(&self.date);
        let party = self.party.trim();
        let narration = self.narration.trim();
        let posted = match self.kind {
            Kind::Sale => voucher::sale(
                conn,
                company,
                &SaleInput {
                    party,
                    taxable,
                    gst_rate_bp: self.rate_bp,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
            ),
            Kind::Purchase => voucher::purchase(
                conn,
                company,
                &PurchaseInput {
                    supplier: party,
                    taxable,
                    gst_rate_bp: self.rate_bp,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
            ),
        };
        match posted {
            Ok(posted) => {
                self.outcome = Some(format!(
                    "{} {}   {}",
                    lang.t(Key::MsgVoucherPosted),
                    posted.voucher.number,
                    money::format_amount(posted.voucher.total())
                ));
                self.notes = posted.notes;
                self.amount.clear();
                self.narration.clear();
                true
            }
            Err(error) => {
                self.outcome = Some(error.to_string());
                false
            }
        }
    }

    /// Blank the amount, the narration and the last result; the party and date stay,
    /// because the next entry is usually for the same party.
    fn clear(&mut self) {
        self.amount.clear();
        self.narration.clear();
        self.notes.clear();
        self.outcome = None;
    }

    /// The ledgers the picker offers: debtors for a sale, creditors for a purchase.
    fn party_choices(&self, conn: &Connection, company: &Company) -> Vec<String> {
        ledger::list(conn, company.id, Some(self.kind.party_group()))
            .map(|list| list.into_iter().map(|ledger| ledger.name).collect())
            .unwrap_or_default()
    }
}

impl Default for Entry {
    fn default() -> Self {
        Self::new()
    }
}

/// The first day of the company's financial year, unless today is already inside it.
fn default_date(company: &Company) -> String {
    let today = dates::today();
    match companies::fiscal_year_range(company) {
        Ok((start, end)) => {
            if dates::within(&today, &start, &end) {
                today
            } else {
                start
            }
        }
        Err(_) => today,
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
