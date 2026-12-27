//! The voucher entry screens: one form per voucher type, each quoting the engine
//! before anything is written.
//!
//! No arithmetic lives here. For a sale, purchase, credit note or debit note the tax
//! split and the total come from `voucher::quote_sale`, `quote_purchase`,
//! `quote_credit_note` or `quote_debit_note`; for a receipt, payment,
//! contra or journal the two legs come from `voucher::quote_transfer` /
//! `voucher::quote_journal`. The number comes from `voucher::next_number_preview`, and
//! the post goes through the same builder the quote mirrored. If the window and the
//! books ever disagree, the books are right.

use crate::i18n::{Key, Lang};
use bookself_core::models::{Company, Side, VoucherType};
use bookself_core::voucher::{
    self, GstQuote, JournalInput, LegQuote, Posted, PurchaseInput, SaleInput, TransferInput,
};
use bookself_core::{chart, company as companies, dates, ledger, money, Result};
use eframe::egui;
use rusqlite::Connection;

/// Which voucher the form is building.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Sale,
    /// A sale, returned: the same form, the opposite posting.
    CreditNote,
    Purchase,
    /// A purchase, returned: the same form, the opposite posting.
    DebitNote,
    Receipt,
    Payment,
    Contra,
    Journal,
}

impl Kind {
    /// Every tab, in the order an accountant reads them.
    pub const ALL: [Kind; 8] = [
        Kind::Sale,
        Kind::CreditNote,
        Kind::Purchase,
        Kind::DebitNote,
        Kind::Receipt,
        Kind::Payment,
        Kind::Contra,
        Kind::Journal,
    ];

    /// The tab and heading text.
    pub fn heading(self, lang: Lang) -> &'static str {
        match self {
            Self::Sale => lang.t(Key::NavSale),
            Self::CreditNote => lang.t(Key::NavCreditNote),
            Self::Purchase => lang.t(Key::NavPurchase),
            Self::DebitNote => lang.t(Key::NavDebitNote),
            Self::Receipt => lang.t(Key::NavReceipt),
            Self::Payment => lang.t(Key::NavPayment),
            Self::Contra => lang.t(Key::NavContra),
            Self::Journal => lang.t(Key::NavJournal),
        }
    }

    /// Goods vouchers carry GST and a party; the other four are two legs of one amount.
    /// A note is a goods voucher with the sides swapped.
    fn is_goods(self) -> bool {
        matches!(
            self,
            Self::Sale | Self::CreditNote | Self::Purchase | Self::DebitNote
        )
    }

    fn voucher_type(self) -> VoucherType {
        match self {
            Self::Sale => VoucherType::Sale,
            Self::CreditNote => VoucherType::CreditNote,
            Self::Purchase => VoucherType::Purchase,
            Self::DebitNote => VoucherType::DebitNote,
            Self::Receipt => VoucherType::Receipt,
            Self::Payment => VoucherType::Payment,
            Self::Contra => VoucherType::Contra,
            Self::Journal => VoucherType::Journal,
        }
    }

    /// The first ledger's label: the party for goods, the credited account for a
    /// receipt/payment/contra, the debit account for a journal.
    fn first_label(self, lang: Lang) -> &'static str {
        match self {
            Self::Sale | Self::CreditNote => lang.t(Key::FieldParty),
            Self::Purchase | Self::DebitNote => lang.t(Key::FieldSupplier),
            Self::Receipt => lang.t(Key::FieldFrom),
            Self::Payment => lang.t(Key::FieldPaidFrom),
            Self::Contra => lang.t(Key::FieldFromAccount),
            Self::Journal => lang.t(Key::FieldDebitAccount),
        }
    }

    /// The second ledger's label. Only read for the four two-leg vouchers.
    fn second_label(self, lang: Lang) -> &'static str {
        match self {
            Self::Receipt => lang.t(Key::FieldTo),
            Self::Payment => lang.t(Key::FieldPaidTo),
            Self::Contra => lang.t(Key::FieldToAccount),
            _ => lang.t(Key::FieldCreditAccount),
        }
    }

    /// Chart groups the first picker offers; empty means every ledger.
    fn first_groups(self) -> &'static [&'static str] {
        match self {
            Self::Sale | Self::CreditNote => &[chart::GROUP_DEBTORS],
            Self::Purchase | Self::DebitNote => &[chart::GROUP_CREDITORS],
            Self::Receipt => &[chart::GROUP_DEBTORS],
            Self::Payment | Self::Contra => &[chart::GROUP_CASH, chart::GROUP_BANK],
            Self::Journal => &[],
        }
    }

    /// Chart groups the second picker offers; empty means every ledger.
    fn second_groups(self) -> &'static [&'static str] {
        match self {
            Self::Receipt | Self::Contra => &[chart::GROUP_CASH, chart::GROUP_BANK],
            Self::Payment => &[chart::GROUP_CREDITORS],
            _ => &[],
        }
    }
}

/// What the preview panel has to show.
enum Preview {
    /// Not enough typed in yet.
    Waiting,
    /// The engine refused the input; show its words, not ours.
    Refused(String),
    /// A sale or purchase: taxable, tax split, total.
    Goods(GstQuote),
    /// A receipt, payment, contra or journal: two legs.
    Legs(LegQuote),
}

/// The entry form's own state. The database is the truth for everything else.
pub struct Entry {
    kind: Kind,
    date: String,
    /// Party for goods; the credited ledger for a transfer; the debit ledger for a
    /// journal.
    first: String,
    /// The other ledger, for the four two-leg vouchers.
    second: String,
    /// Place of supply, goods only.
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
            first: String::new(),
            second: String::new(),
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

    /// Switch voucher type, keeping what was typed.
    pub fn set_kind(&mut self, kind: Kind) {
        if self.kind != kind {
            self.kind = kind;
            self.notes.clear();
            self.outcome = None;
        }
    }

    /// Seed the date once per company: the first day of its financial year unless
    /// today already falls inside it. Called on every reload, so it must not stomp on
    /// a half-typed date -- hence the `seeded_for` guard.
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
        let first_choices = self.choices(conn, company, true);
        let second_choices = self.choices(conn, company, false);
        let goods = self.kind.is_goods();
        let number = voucher::next_number_preview(conn, company, self.kind.voucher_type())
            .unwrap_or_else(|error| error.to_string());
        let mut post_clicked = false;
        let mut clear_clicked = false;
        // Alt+S posts, so a voucher can be entered without reaching for the mouse.
        let post_key = ui.input(|input| input.modifiers.alt && input.key_pressed(egui::Key::S));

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

                ui.label(self.kind.first_label(lang));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.first)
                            .hint_text(lang.t(Key::HintLedgerName))
                            .desired_width(240.0),
                    );
                    picker(ui, "entry-first", lang, &first_choices, &mut self.first);
                });
                ui.end_row();

                if goods {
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
                } else {
                    ui.label(self.kind.second_label(lang));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.second)
                                .hint_text(lang.t(Key::HintLedgerName))
                                .desired_width(240.0),
                        );
                        picker(ui, "entry-second", lang, &second_choices, &mut self.second);
                    });
                    ui.end_row();
                }

                ui.label(if goods {
                    lang.t(Key::FieldTaxable)
                } else {
                    lang.t(Key::ColumnAmount)
                });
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
            if ui.button(lang.t(Key::ActionPost)).clicked() || post_key {
                post_clicked = true;
            }
            ui.weak(lang.t(Key::KeysAltS));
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
            Preview::Goods(quote) => {
                summary(ui, quote, lang);
                ui.add_space(6.0);
                let rows = self.goods_legs(quote);
                draw_legs(ui, "entry-legs", &rows, lang);
                for note in &quote.notes {
                    ui.label(note.as_str());
                }
            }
            Preview::Legs(quote) => {
                let rows = leg_rows(quote);
                draw_legs(ui, "entry-legs", &rows, lang);
                for note in &quote.notes {
                    ui.label(note.as_str());
                }
            }
        }

        for note in &self.notes {
            ui.label(note.as_str());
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

    /// Ask the engine what this entry would do. Reads only; nothing is written.
    fn preview(&self, conn: &Connection, company: &Company) -> Preview {
        if self.first.trim().is_empty() || self.amount.trim().is_empty() {
            return Preview::Waiting;
        }
        if !self.kind.is_goods() && self.second.trim().is_empty() {
            return Preview::Waiting;
        }
        let quoted = if self.kind.is_goods() {
            self.quote_goods(conn, company).map(Preview::Goods)
        } else {
            self.quote_legs(conn, company).map(Preview::Legs)
        };
        match quoted {
            Ok(preview) => preview,
            Err(error) => Preview::Refused(error.to_string()),
        }
    }

    fn quote_goods(&self, conn: &Connection, company: &Company) -> Result<GstQuote> {
        let taxable = money::parse_amount(&self.amount)?;
        let state = optional(&self.state);
        let date = optional(&self.date);
        match self.kind {
            Kind::CreditNote => voucher::quote_credit_note(
                conn,
                company,
                &SaleInput {
                    party: self.first.trim(),
                    taxable,
                    gst_rate_bp: self.rate_bp,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    ..Default::default()
                },
            ),
            Kind::DebitNote => voucher::quote_debit_note(
                conn,
                company,
                &PurchaseInput {
                    supplier: self.first.trim(),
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
                    supplier: self.first.trim(),
                    taxable,
                    gst_rate_bp: self.rate_bp,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    ..Default::default()
                },
            ),
            _ => voucher::quote_sale(
                conn,
                company,
                &SaleInput {
                    party: self.first.trim(),
                    taxable,
                    gst_rate_bp: self.rate_bp,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    ..Default::default()
                },
            ),
        }
    }

    fn quote_legs(&self, conn: &Connection, company: &Company) -> Result<LegQuote> {
        let amount = money::parse_amount(&self.amount)?;
        let date = optional(&self.date);
        match self.kind {
            Kind::Journal => voucher::quote_journal(
                conn,
                company,
                &JournalInput {
                    debit: self.first.trim(),
                    credit: self.second.trim(),
                    amount,
                    date: date.as_deref(),
                    narration: self.narration.trim(),
                    ..Default::default()
                },
            ),
            _ => voucher::quote_transfer(
                conn,
                company,
                &TransferInput {
                    from: self.first.trim(),
                    to: self.second.trim(),
                    amount,
                    date: date.as_deref(),
                    narration: self.narration.trim(),
                    ..Default::default()
                },
            ),
        }
    }

    /// Post through the engine. Returns true when the books changed.
    fn post(&mut self, conn: &Connection, company: &Company, lang: Lang) -> bool {
        let posted = if self.kind.is_goods() {
            self.submit_goods(conn, company)
        } else {
            self.submit_legs(conn, company)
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

    fn submit_goods(&self, conn: &Connection, company: &Company) -> Result<Posted> {
        let taxable = money::parse_amount(&self.amount)?;
        let state = optional(&self.state);
        let date = optional(&self.date);
        let narration = self.narration.trim();
        match self.kind {
            Kind::CreditNote => voucher::credit_note(
                conn,
                company,
                &SaleInput {
                    party: self.first.trim(),
                    taxable,
                    gst_rate_bp: self.rate_bp,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
            ),
            Kind::DebitNote => voucher::debit_note(
                conn,
                company,
                &PurchaseInput {
                    supplier: self.first.trim(),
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
                    supplier: self.first.trim(),
                    taxable,
                    gst_rate_bp: self.rate_bp,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
            ),
            _ => voucher::sale(
                conn,
                company,
                &SaleInput {
                    party: self.first.trim(),
                    taxable,
                    gst_rate_bp: self.rate_bp,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
            ),
        }
    }

    fn submit_legs(&self, conn: &Connection, company: &Company) -> Result<Posted> {
        let amount = money::parse_amount(&self.amount)?;
        let date = optional(&self.date);
        let narration = self.narration.trim();
        match self.kind {
            Kind::Receipt => voucher::receipt(
                conn,
                company,
                &TransferInput {
                    from: self.first.trim(),
                    to: self.second.trim(),
                    amount,
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
            ),
            Kind::Payment => voucher::payment(
                conn,
                company,
                &TransferInput {
                    from: self.first.trim(),
                    to: self.second.trim(),
                    amount,
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
            ),
            Kind::Contra => voucher::contra(
                conn,
                company,
                &TransferInput {
                    from: self.first.trim(),
                    to: self.second.trim(),
                    amount,
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
            ),
            _ => voucher::journal(
                conn,
                company,
                &JournalInput {
                    debit: self.first.trim(),
                    credit: self.second.trim(),
                    amount,
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
            ),
        }
    }

    /// The voucher legs, named the way the chart of accounts names them.
    ///
    /// Four goods forms, two pairs of mirrors: a credit note is the sale drawn backwards
    /// and a debit note is the purchase, so the preview shows the sides the engine will
    /// post rather than the parent voucher's.
    fn goods_legs(&self, quote: &GstQuote) -> Vec<(String, Side, i64)> {
        let party = self.first.trim().to_string();
        let mut rows = Vec::with_capacity(6);
        match self.kind {
            Kind::Sale => {
                rows.push((party, Side::Debit, quote.total));
                rows.push((chart::LEDGER_SALES.to_string(), Side::Credit, quote.taxable));
                push_tax(
                    &mut rows,
                    quote,
                    Side::Credit,
                    chart::LEDGER_CGST_OUTPUT,
                    chart::LEDGER_SGST_OUTPUT,
                    chart::LEDGER_IGST_OUTPUT,
                );
            }
            Kind::CreditNote => {
                rows.push((chart::LEDGER_SALES.to_string(), Side::Debit, quote.taxable));
                push_tax(
                    &mut rows,
                    quote,
                    Side::Debit,
                    chart::LEDGER_CGST_OUTPUT,
                    chart::LEDGER_SGST_OUTPUT,
                    chart::LEDGER_IGST_OUTPUT,
                );
                rows.push((party, Side::Credit, quote.total));
            }
            Kind::Purchase => {
                rows.push((
                    chart::LEDGER_PURCHASE.to_string(),
                    Side::Debit,
                    quote.taxable,
                ));
                push_tax(
                    &mut rows,
                    quote,
                    Side::Debit,
                    chart::LEDGER_CGST_INPUT,
                    chart::LEDGER_SGST_INPUT,
                    chart::LEDGER_IGST_INPUT,
                );
                rows.push((party, Side::Credit, quote.total));
            }
            Kind::DebitNote => {
                rows.push((
                    chart::LEDGER_PURCHASE.to_string(),
                    Side::Credit,
                    quote.taxable,
                ));
                push_tax(
                    &mut rows,
                    quote,
                    Side::Credit,
                    chart::LEDGER_CGST_INPUT,
                    chart::LEDGER_SGST_INPUT,
                    chart::LEDGER_IGST_INPUT,
                );
                rows.push((party, Side::Debit, quote.total));
            }
            // Two-leg vouchers never reach here: `is_goods` decides which preview runs.
            _ => {}
        }
        rows
    }

    /// Blank the amount, the narration and the last result; the ledgers and the date
    /// stay, because the next entry is usually for the same party.
    fn clear(&mut self) {
        self.amount.clear();
        self.narration.clear();
        self.notes.clear();
        self.outcome = None;
    }

    /// The ledgers a picker offers: filtered by chart group, every ledger when the
    /// group list is empty.
    fn choices(&self, conn: &Connection, company: &Company, first: bool) -> Vec<String> {
        let groups = if first {
            self.kind.first_groups()
        } else {
            self.kind.second_groups()
        };
        ledger::list(conn, company.id, None)
            .map(|list| {
                list.into_iter()
                    .filter(|ledger| {
                        groups.is_empty()
                            || groups
                                .iter()
                                .any(|group| ledger.group_name.eq_ignore_ascii_case(group))
                    })
                    .map(|ledger| ledger.name)
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Default for Entry {
    fn default() -> Self {
        Self::new()
    }
}

/// The tax lines of a goods voucher: CGST and SGST together, or IGST, on the side the
/// voucher posts them to. The chart ledgers come from the caller, so an input tax voucher
/// and an output tax voucher share this one rule.
fn push_tax(
    rows: &mut Vec<(String, Side, i64)>,
    quote: &GstQuote,
    side: Side,
    cgst: &str,
    sgst: &str,
    igst: &str,
) {
    if quote.cgst > 0 {
        rows.push((cgst.to_string(), side, quote.cgst));
        rows.push((sgst.to_string(), side, quote.sgst));
    }
    if quote.igst > 0 {
        rows.push((igst.to_string(), side, quote.igst));
    }
}

/// A ledger picker that fills the text field next to it.
fn picker(ui: &mut egui::Ui, id: &str, lang: Lang, choices: &[String], target: &mut String) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(lang.t(Key::ActionChoose))
        .show_ui(ui, |ui| {
            if choices.is_empty() {
                ui.label(lang.t(Key::NoLedgerYet));
            }
            for name in choices {
                ui.selectable_value(target, name.clone(), name.as_str());
            }
        });
}

/// Taxable, GST and total, for the two goods vouchers.
fn summary(ui: &mut egui::Ui, quote: &GstQuote, lang: Lang) {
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
}

/// The Dr/Cr legs, debits first, plus the proof that both sides agree.
fn draw_legs(ui: &mut egui::Ui, id: &str, rows: &[(String, Side, i64)], lang: Lang) {
    egui::Grid::new(id)
        .num_columns(3)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for (name, side, amount) in rows {
                ui.label(name.as_str());
                ui.label(side_label(*side, lang));
                ui.monospace(money::format_amount(*amount));
                ui.end_row();
            }
        });

    let debit: i64 = rows
        .iter()
        .filter(|(_, side, _)| *side == Side::Debit)
        .map(|(_, _, amount)| *amount)
        .sum();
    let credit: i64 = rows
        .iter()
        .filter(|(_, side, _)| *side == Side::Credit)
        .map(|(_, _, amount)| *amount)
        .sum();

    ui.add_space(4.0);
    let verdict = format!(
        "{} {}   {} {}",
        lang.t(Key::SideDebit),
        money::format_amount(debit),
        lang.t(Key::SideCredit),
        money::format_amount(credit)
    );
    let colour = if debit == credit {
        egui::Color32::from_rgb(24, 116, 60)
    } else {
        egui::Color32::from_rgb(176, 42, 24)
    };
    ui.colored_label(colour, verdict);
}

/// A quote's two legs as display rows, debits first.
fn leg_rows(quote: &LegQuote) -> Vec<(String, Side, i64)> {
    let mut rows: Vec<(String, Side, i64)> = quote
        .legs
        .iter()
        .map(|leg| (leg.ledger.clone(), leg.side, leg.amount))
        .collect();
    rows.sort_by_key(|(_, side, _)| u8::from(*side != Side::Debit));
    rows
}

fn side_label(side: Side, lang: Lang) -> &'static str {
    match side {
        Side::Debit => lang.t(Key::SideDebit),
        Side::Credit => lang.t(Key::SideCredit),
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
