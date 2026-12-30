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
//!
//! A goods voucher may carry item lines. The window parses the numbers once, on the way
//! in, and hands the lines to the engine straight through `stock`: the value it posts is
//! the total those lines add up to, before any discount, so the invoice detail and the
//! ledger cannot be two different numbers.
//!
//! A bill may also give a discount and round its total. Both are the engine's arithmetic
//! (`voucher::Discount`), taken off the top before the tax and put on the Round Off ledger;
//! the form only decides what to ask for.

use crate::calendar;
use crate::i18n::{Key, Lang};
use crate::keys;
use bookself_core::models::{Company, Side, Voucher, VoucherType};
use bookself_core::voucher::{
    self, Charges, Discount, GstQuote, JournalInput, LegQuote, Posted, PurchaseInput, SaleInput,
    StockJournalInput, TransferInput,
};
use bookself_core::{chart, company as companies, dates, items, ledger, money, stock, Result};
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
    /// Goods move and no money does: the stock journal (m113).
    StockJournal,
}

impl Kind {
    /// Every tab, in the order an accountant reads them.
    ///
    /// The stock journal is the ninth and the odd one out: it is the only form here that asks
    /// for no ledger, no amount and no tax, because it posts nothing to the books (m113).
    pub const ALL: [Kind; 9] = [
        Kind::Sale,
        Kind::CreditNote,
        Kind::Purchase,
        Kind::DebitNote,
        Kind::Receipt,
        Kind::Payment,
        Kind::Contra,
        Kind::Journal,
        Kind::StockJournal,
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
            Self::StockJournal => lang.t(Key::NavStockJournal),
        }
    }

    /// Goods vouchers carry GST and a party; the other four are two legs of one amount.
    /// A note is a goods voucher with the sides swapped.
    /// Which way the goods move. The voucher decides, never the line: a sale and a debit
    /// note take goods out, a purchase and a credit note bring them back in.
    fn flow(self) -> stock::Flow {
        match self {
            Self::Sale | Self::DebitNote => stock::Flow::Out,
            Self::Purchase | Self::CreditNote => stock::Flow::In,
            _ => stock::Flow::Out,
        }
    }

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
            Self::StockJournal => VoucherType::StockJournal,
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
            // A stock journal has no first account at all; the label is here so the enum stays
            // a table, and the journal's own form never asks for it (m113).
            Self::StockJournal => lang.t(Key::FieldItem),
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
            Self::Journal | Self::StockJournal => &[],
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

/// How the bill gives its discount, as the form asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum DiscountKind {
    #[default]
    None,
    /// A percentage of the gross value, to two decimals.
    Percent,
    /// Rupees, typed the way a shopkeeper types money.
    Amount,
}

impl DiscountKind {
    fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::None => lang.t(Key::DiscountNone),
            Self::Percent => lang.t(Key::DiscountPercent),
            Self::Amount => lang.t(Key::DiscountAmount),
        }
    }
}

/// One item line as it sits in the form: the item's name and the two numbers, already
/// parsed. Nothing on this struct is arithmetic the books would care to recompute.
#[derive(Debug, Clone)]
struct Draft {
    item: String,
    /// Milli-units, always positive: the voucher decides the direction.
    quantity: i64,
    /// Paise per whole unit.
    rate: i64,
}

/// One line of a stock journal as it sits in the form: the item's name and a **signed**
/// quantity. Positive brings goods in, negative takes them out, and the rate is the shelf's own
/// average, worked out by the engine when the journal posts (m113).
#[derive(Debug, Clone)]
struct JournalDraft {
    item: String,
    /// Signed milli-units. Never zero.
    quantity: i64,
}

/// Which form a document turns into when its paper is carried here.
///
/// A sales order and a delivery challan both become a **sale** -- that is the money those
/// goods are waiting for -- and a purchase order becomes a purchase. Nothing else has a
/// document to come from.
fn bill_kind_for(document: VoucherType) -> Option<Kind> {
    match document {
        VoucherType::SalesOrder | VoucherType::DeliveryChallan => Some(Kind::Sale),
        VoucherType::PurchaseOrder => Some(Kind::Purchase),
        _ => None,
    }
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
    /// The discount the bill gives, and what was typed for it.
    discount_kind: DiscountKind,
    discount_value: String,
    /// Round the total to the rupee. On by default: a shop bill ends in whole rupees, and
    /// the paisa it moves is on the Round Off ledger either way.
    round_off: bool,
    /// The charges a bill adds on top of the goods (m103): freight, packing and forwarding,
    /// testing. They sit **inside** the taxable value, so the GST is charged on them too, and
    /// they are carried by the engine -- this form only types them. Sale only: a purchase
    /// whose supplier charged freight is a purchase of a bigger number, and the supplier's
    /// bill is not this shop's to write.
    transport: String,
    packing: String,
    testing: String,
    /// The TCS rate as the shopkeeper types it: blank or `0` is none, `0.1` is 0.1%.
    /// Collected after the tax, on its own ledger, never in the returns (m103).
    tcs_rate: String,
    /// The currency the bill is **written** in. Empty is rupees, the books' own: a bill in
    /// another currency is posted through the engine's foreign door, its legs in rupees and its
    /// own figures kept beside them (`docs/forex-scope.md`).
    currency: String,
    /// Rupees per unit of that currency, as the shopkeeper types it: `83.25`.
    fx_rate: String,
    narration: String,
    /// The item lines of a goods voucher, in the order they were added.
    lines: Vec<Draft>,
    /// The line being typed: item, quantity, rate.
    line_item: String,
    line_qty: String,
    line_rate: String,
    /// Notes from the last post ("created new ledger ..."), kept next to the form.
    notes: Vec<String>,
    /// The last thing the engine said: a posted number, or an error.
    outcome: Option<String>,
    /// What kind of thing that was, so the line can say it in colour: `Some(true)` for a
    /// voucher that posted, `Some(false)` for a refusal, `None` for a note that is neither --
    /// "these lines came off a challan". A shopkeeper should not have to read a sentence to
    /// the end to know whether his bill was saved (m104).
    outcome_ok: Option<bool>,
    /// Which company the date was seeded from, so typing is never overwritten.
    seeded_for: Option<i64>,
    /// The delivery challan this bill is being written for, when the shop came here from one.
    /// Once the voucher posts, the challan is named on it and stops moving the goods
    /// (`docs/order-scope.md`, decision 4).
    source_challan: Option<i64>,
    /// The stock journal's own draft lines: an item and a signed quantity each (m113).
    journal: Vec<JournalDraft>,
    /// The journal line being typed. There is no rate to type: the shelf says what a unit is
    /// worth, and the engine reads it there when the journal posts.
    journal_item: String,
    journal_qty: String,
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
            discount_kind: DiscountKind::None,
            discount_value: String::new(),
            round_off: true,
            transport: String::new(),
            packing: String::new(),
            testing: String::new(),
            tcs_rate: String::new(),
            currency: String::new(),
            fx_rate: String::new(),
            narration: String::new(),
            lines: Vec::new(),
            line_item: String::new(),
            line_qty: String::new(),
            line_rate: String::new(),
            notes: Vec::new(),
            outcome: None,
            outcome_ok: None,
            seeded_for: None,
            source_challan: None,
            journal: Vec::new(),
            journal_item: String::new(),
            journal_qty: String::new(),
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
            self.quiet();
        }
    }

    /// Fill this form from an order or a challan.
    ///
    /// The party and the goods come off the paper and nothing else does: the money is the
    /// shopkeeper's to type, so the taxable figure and the discount are left alone. The
    /// engine takes the taxable value from the lines once there are any, so the two cannot
    /// disagree. A challan is remembered here and named on the voucher the moment it posts.
    pub fn prefill_from_document(&mut self, conn: &Connection, document: &Voucher, lang: Lang) {
        let Some(kind) = bill_kind_for(document.voucher_type) else {
            self.say(
                format!(
                    "{} is a {}",
                    document.number,
                    document.voucher_type.as_str().replace('_', " ")
                ),
                Some(false),
            );
            return;
        };
        self.kind = kind;
        self.first = document.party.clone().unwrap_or_default();
        self.narration = document.number.clone();
        self.lines = stock::lines_of(conn, document.id)
            .unwrap_or_default()
            .iter()
            .map(|line| Draft {
                item: line.item_name.clone(),
                quantity: line.quantity.abs(),
                rate: line.rate,
            })
            .collect();
        self.amount.clear();
        self.notes.clear();
        self.source_challan = if document.voucher_type.is_challan() {
            Some(document.id)
        } else {
            None
        };
        self.say(
            format!("{} {}", lang.t(Key::MsgLinesFromDocument), document.number),
            None,
        );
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
        let has_lines = !self.lines.is_empty();
        let lines_total = self.lines_total();
        let number = voucher::next_number_preview(conn, company, self.kind.voucher_type())
            .unwrap_or_else(|error| error.to_string());
        let mut post_clicked = false;
        let mut clear_clicked = false;
        // Alt+S posts, so a voucher can be entered without reaching for the mouse. Which chord
        // that is, is the key map's business (`keys::MAP`), not this form's: the form only asks
        // whether the chord it is looking at is the one that posts.
        let post_key = ui.input(|input| {
            let mods = keys::Mods::of(
                input.modifiers.command || input.modifiers.ctrl,
                input.modifiers.alt,
            );
            input.key_pressed(egui::Key::S) && keys::posts(mods, egui::Key::S)
        });

        ui.horizontal(|ui| {
            ui.heading(self.kind.heading(lang));
            ui.separator();
            ui.label(lang.t(Key::RowNextNumber));
            ui.monospace(number);
        });
        ui.add_space(6.0);

        // The stock journal is not a money voucher and shares none of the grid below: no party,
        // no second account, no tax, no discount. Its own form says the one thing it has to say
        // -- what moved, and which way (m113).
        if self.kind == Kind::StockJournal {
            return self.journal_ui(ui, conn, company, lang, post_key);
        }

        // Every field in this grid is labelled by the label drawn beside it in the same row.
        // Without that binding a text field reaches the accessibility tree with no name at
        // all -- a screen reader says "text field" three times and nothing tells them apart --
        // and a test can only find a field by counting, which breaks the day the form grows a
        // row. `labelled_by` is a relation rather than a name, so it is the screen reader and
        // `labelled_by` in the test that read it; `get_by_label` would not.
        egui::Grid::new("voucher-entry")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                let date_label = ui.label(lang.t(Key::ColumnDate));
                calendar::date_field(ui, "entry-date", lang, &mut self.date, "2026-04-01", 120.0)
                    .labelled_by(date_label.id);
                ui.end_row();

                let first_label = ui.label(self.kind.first_label(lang));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.first)
                            .hint_text(lang.t(Key::HintLedgerName))
                            .desired_width(240.0),
                    )
                    .labelled_by(first_label.id);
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
                    // The engine's own list, never a copy of it. This was a second list --
                    // 0, 5, 12, 18, 28 -- which quietly dropped the two slabs a jeweller
                    // lives on: 0.25% on cut gems and 3% on gold. The item master accepted
                    // them and this form could not say them, so a 3% item posted against an
                    // 18% bill with nothing but a printed note saying one of the two was
                    // wrong. The label goes through `rate_text` for the same reason: a
                    // quarter of a percent is not 0%.
                    let rate_text = format!("{} %", money::rate_text(self.rate_bp));
                    egui::ComboBox::from_id_salt("entry-rate")
                        .selected_text(rate_text)
                        .show_ui(ui, |ui| {
                            for slab in voucher::GST_RATES_BP {
                                ui.selectable_value(
                                    &mut self.rate_bp,
                                    slab,
                                    format!("{} %", money::rate_text(slab)),
                                );
                            }
                        });
                    ui.end_row();

                    // The bill's currency, and the rate it converts at. The list is the
                    // engine's own (`fx::SEED`), so a currency this build cannot convert is
                    // not offered; the rate is typed, never fetched (D3).
                    ui.label(lang.t(Key::FieldCurrency));
                    ui.horizontal(|ui| {
                        let shown = if self.currency.trim().is_empty() {
                            bookself_core::fx::BASE.to_string()
                        } else {
                            self.currency.to_ascii_uppercase()
                        };
                        egui::ComboBox::from_id_salt("entry-currency")
                            .selected_text(shown)
                            .show_ui(ui, |ui| {
                                for (code, _decimals, _symbol, is_base) in bookself_core::fx::SEED {
                                    let value = if is_base {
                                        String::new()
                                    } else {
                                        code.to_string()
                                    };
                                    ui.selectable_value(&mut self.currency, value, code);
                                }
                            });
                        if !self.currency.trim().is_empty() {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.fx_rate)
                                    .hint_text(lang.t(Key::HintRate))
                                    .desired_width(120.0),
                            );
                        }
                    });
                    ui.end_row();

                    ui.label(lang.t(Key::FieldDiscount));
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("entry-discount-kind")
                            .selected_text(self.discount_kind.label(lang))
                            .show_ui(ui, |ui| {
                                for kind in [
                                    DiscountKind::None,
                                    DiscountKind::Percent,
                                    DiscountKind::Amount,
                                ] {
                                    ui.selectable_value(
                                        &mut self.discount_kind,
                                        kind,
                                        kind.label(lang),
                                    );
                                }
                            });
                        if self.discount_kind != DiscountKind::None {
                            let hint = match self.discount_kind {
                                DiscountKind::Percent => "2.5",
                                _ => lang.t(Key::HintAmount),
                            };
                            ui.add(
                                egui::TextEdit::singleline(&mut self.discount_value)
                                    .hint_text(hint)
                                    .desired_width(90.0),
                            );
                        }
                    });
                    ui.end_row();

                    ui.label(lang.t(Key::FieldRoundOff));
                    ui.checkbox(&mut self.round_off, lang.t(Key::MsgRoundOffHint));
                    ui.end_row();

                    // What the bill adds on top of the goods (m103). They go in **before** the
                    // tax and the TCS **after** it, and the preview under the form shows both
                    // already worked out by the engine -- nothing on this screen does arithmetic.
                    if matches!(self.kind, Kind::Sale) {
                        ui.label(lang.t(Key::FieldTransportCharges));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.transport)
                                    .hint_text(lang.t(Key::HintAmount))
                                    .desired_width(90.0),
                            );
                            ui.label(lang.t(Key::FieldPackingCharges));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.packing)
                                    .hint_text(lang.t(Key::HintAmount))
                                    .desired_width(90.0),
                            );
                        });
                        ui.end_row();

                        ui.label(lang.t(Key::FieldTestingCharges));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.testing)
                                    .hint_text(lang.t(Key::HintAmount))
                                    .desired_width(90.0),
                            );
                            ui.label(lang.t(Key::FieldTcsRate));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.tcs_rate)
                                    .hint_text("0.1")
                                    .desired_width(60.0),
                            );
                        });
                        ui.end_row();
                    }
                } else {
                    let second_label = ui.label(self.kind.second_label(lang));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.second)
                                .hint_text(lang.t(Key::HintLedgerName))
                                .desired_width(240.0),
                        )
                        .labelled_by(second_label.id);
                        picker(ui, "entry-second", lang, &second_choices, &mut self.second);
                    });
                    ui.end_row();
                }

                let amount_label = ui.label(if goods {
                    lang.t(Key::FieldTaxable)
                } else {
                    lang.t(Key::ColumnAmount)
                });
                if goods && has_lines {
                    ui.monospace(money::format_amount(lines_total));
                } else {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.amount)
                            .hint_text(lang.t(Key::HintAmount))
                            .desired_width(160.0),
                    )
                    .labelled_by(amount_label.id);
                }
                ui.end_row();

                let narration_label = ui.label(lang.t(Key::FieldNarration));
                ui.add(
                    egui::TextEdit::singleline(&mut self.narration)
                        .hint_text(lang.t(Key::HintNarration))
                        .desired_width(320.0),
                )
                .labelled_by(narration_label.id);
                ui.end_row();
            });

        if goods {
            ui.add_space(8.0);
            ui.heading(lang.t(Key::HeadingItemLines));
            let item_choices = shelf_choices(conn, company);
            let mut add_clicked = false;
            ui.horizontal(|ui| {
                ui.label(lang.t(Key::FieldItem));
                ui.add(
                    egui::TextEdit::singleline(&mut self.line_item)
                        .hint_text(lang.t(Key::HintItemName))
                        .desired_width(200.0),
                );
                item_picker(
                    ui,
                    "entry-line-item",
                    lang,
                    &item_choices,
                    &mut self.line_item,
                );
                ui.label(lang.t(Key::ColumnQty));
                ui.add(
                    egui::TextEdit::singleline(&mut self.line_qty)
                        .hint_text(lang.t(Key::HintLineQty))
                        .desired_width(70.0),
                );
                ui.label(lang.t(Key::ColumnRate));
                ui.add(
                    egui::TextEdit::singleline(&mut self.line_rate)
                        .hint_text(lang.t(Key::HintLineRate))
                        .desired_width(90.0),
                );
                if ui.button(lang.t(Key::ActionAddLine)).clicked() {
                    add_clicked = true;
                }
            });
            if add_clicked {
                self.add_line(lang);
            }

            if self.lines.is_empty() {
                ui.weak(lang.t(Key::MsgNoLines));
            } else {
                let mut remove: Option<usize> = None;
                egui::Grid::new("entry-lines")
                    .num_columns(5)
                    .striped(true)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.strong(lang.t(Key::ColumnItem));
                        ui.strong(lang.t(Key::ColumnQty));
                        ui.strong(lang.t(Key::ColumnRate));
                        ui.strong(lang.t(Key::ColumnAmount));
                        ui.label("");
                        ui.end_row();
                        for (index, draft) in self.lines.iter().enumerate() {
                            ui.label(draft.item.as_str());
                            ui.monospace(items::quantity_text(draft.quantity));
                            ui.monospace(money::format_amount(draft.rate));
                            ui.monospace(money::format_amount(items::value_of(
                                draft.quantity,
                                draft.rate,
                            )));
                            if ui.button(lang.t(Key::ActionRemoveLine)).clicked() {
                                remove = Some(index);
                            }
                            ui.end_row();
                        }
                    });
                if let Some(index) = remove {
                    self.lines.remove(index);
                }
                ui.horizontal(|ui| {
                    ui.strong(lang.t(Key::RowLinesTotal));
                    ui.monospace(money::format_amount(self.lines_total()));
                    ui.weak(lang.t(Key::MsgTaxableFromLines));
                });
            }
        }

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
                // The engine refused the voucher before it was posted, so this is the same red
                // the outcome line uses -- in the shade the window is drawn in (m105).
                let dark = ui.visuals().dark_mode;
                ui.colored_label(crate::gui::bad_colour(dark), message.as_str());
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

        // At the foot of the preview, under the legs it describes: whatever the bill says it
        // is written in, what was posted here is rupees (docs/forex-scope.md, F2).
        ui.add_space(4.0);
        ui.weak(lang.t(Key::MsgAllAmountsInr));
        for note in &self.notes {
            ui.label(note.as_str());
        }
        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            // Green when the voucher posted, red when the engine refused, plain when it is
            // neither. The two colours are the ones the dashboard already uses for "the books
            // are happy" and "they are not", so the window has one pair of meanings (m104).
            let dark = ui.visuals().dark_mode;
            match self.outcome_ok {
                Some(true) => ui.colored_label(crate::gui::ok_colour(dark), outcome),
                Some(false) => ui.colored_label(crate::gui::bad_colour(dark), outcome),
                None => ui.label(outcome),
            };
        }

        if clear_clicked {
            self.clear();
        }
        if post_clicked {
            return self.post(conn, company, lang);
        }
        false
    }

    /// The stock journal's own form: goods move, and no money does (m113).
    ///
    /// It shares the entry screen with the eight money vouchers and none of their grid: a
    /// journal has no party, no second account, no tax, no discount and no amount to balance.
    /// It has a date, what it was for, and a list of items with a signed quantity -- and the
    /// rate is the shelf's own average, shown read-only, because a bag that broke was worth what
    /// the books already said it was worth.
    fn journal_ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
        post_key: bool,
    ) -> bool {
        let item_choices = shelf_choices(conn, company);
        let mut post_clicked = false;
        let mut clear_clicked = false;
        let mut add_clicked = false;

        egui::Grid::new("stock-journal-entry")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                let date_label = ui.label(lang.t(Key::ColumnDate));
                calendar::date_field(ui, "entry-date", lang, &mut self.date, "2026-04-01", 120.0)
                    .labelled_by(date_label.id);
                ui.end_row();

                let narration_label = ui.label(lang.t(Key::FieldNarration));
                ui.add(
                    egui::TextEdit::singleline(&mut self.narration)
                        .hint_text(lang.t(Key::MsgStockJournalHint))
                        .desired_width(320.0),
                )
                .labelled_by(narration_label.id);
                ui.end_row();
            });

        ui.add_space(8.0);
        ui.heading(lang.t(Key::HeadingItemLines));
        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldItem));
            ui.add(
                egui::TextEdit::singleline(&mut self.journal_item)
                    .hint_text(lang.t(Key::HintItemName))
                    .desired_width(200.0),
            );
            item_picker(
                ui,
                "entry-journal-item",
                lang,
                &item_choices,
                &mut self.journal_item,
            );
            ui.label(lang.t(Key::FieldJournalQty));
            ui.add(
                egui::TextEdit::singleline(&mut self.journal_qty)
                    .hint_text(lang.t(Key::HintJournalQty))
                    .desired_width(90.0),
            );
            if ui.button(lang.t(Key::ActionAddLine)).clicked() {
                add_clicked = true;
            }
        });
        if add_clicked {
            self.add_journal_line(lang);
        }
        ui.weak(lang.t(Key::MsgStockJournalSign));

        if self.journal.is_empty() {
            ui.weak(lang.t(Key::MsgNoLines));
        } else {
            let mut remove: Option<usize> = None;
            egui::Grid::new("stock-journal-lines")
                .num_columns(4)
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.strong(lang.t(Key::ColumnItem));
                    ui.strong(lang.t(Key::ColumnQty));
                    ui.strong(lang.t(Key::ColumnRate));
                    ui.label("");
                    ui.end_row();
                    for (index, draft) in self.journal.iter().enumerate() {
                        ui.label(draft.item.as_str());
                        ui.monospace(items::quantity_text(draft.quantity));
                        // The rate is the shelf's, read where it stands: nothing on this screen
                        // lets a shopkeeper price his own breakage (m113).
                        match journal_rate(conn, company, draft.item.as_str()) {
                            Ok(rate) => {
                                ui.monospace(money::format_amount(rate));
                            }
                            Err(error) => {
                                ui.weak(error.to_string());
                            }
                        }
                        if ui.button(lang.t(Key::ActionRemoveLine)).clicked() {
                            remove = Some(index);
                        }
                        ui.end_row();
                    }
                });
            if let Some(index) = remove {
                self.journal.remove(index);
            }
        }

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
        // The one thing a shopkeeper has to know before he presses Post: this moves the shelf
        // and touches no ledger at all (m113).
        ui.label(lang.t(Key::MsgStockJournalNote));
        for note in &self.notes {
            ui.label(note.as_str());
        }
        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            let dark = ui.visuals().dark_mode;
            match self.outcome_ok {
                Some(true) => ui.colored_label(crate::gui::ok_colour(dark), outcome),
                Some(false) => ui.colored_label(crate::gui::bad_colour(dark), outcome),
                None => ui.label(outcome),
            };
        }

        if clear_clicked {
            self.clear();
        }
        if post_clicked {
            return self.post_journal(conn, company, lang);
        }
        false
    }

    /// Take the journal line being typed onto the list.
    fn add_journal_line(&mut self, lang: Lang) {
        let item = self.journal_item.trim().to_string();
        if item.is_empty() {
            self.say(lang.t(Key::MsgLineItemRequired).to_string(), Some(false));
            return;
        }
        if self
            .journal
            .iter()
            .any(|draft| draft.item.eq_ignore_ascii_case(&item))
        {
            self.say(lang.t(Key::MsgLineAlreadyThere).to_string(), Some(false));
            return;
        }
        let quantity = match journal_quantity(&self.journal_qty) {
            Ok(quantity) => quantity,
            Err(error) => {
                self.say(error.to_string(), Some(false));
                return;
            }
        };
        self.journal.push(JournalDraft { item, quantity });
        self.journal_item.clear();
        self.journal_qty.clear();
        self.quiet();
    }

    /// Post the journal, and say what the engine said.
    ///
    /// The line is green or red like every other post: a shopkeeper should not have to read a
    /// sentence to the end to know whether his breakage is written (m113).
    fn post_journal(&mut self, conn: &Connection, company: &Company, lang: Lang) -> bool {
        match self.submit_journal(conn, company) {
            Ok(posted) => {
                // No amount on this line: a journal posts no money, and printing "0.00" beside
                // a posted voucher would read like a voucher worth nothing (m113).
                self.say(
                    format!(
                        "{} {}",
                        lang.t(Key::MsgVoucherPosted),
                        posted.voucher.number
                    ),
                    Some(true),
                );
                self.notes = posted.notes;
                self.journal.clear();
                self.journal_item.clear();
                self.journal_qty.clear();
                self.narration.clear();
                true
            }
            Err(error) => {
                self.say(error.to_string(), Some(false));
                false
            }
        }
    }

    /// Hand the typed lines to the engine. The rate is the engine's to find, not the form's.
    fn submit_journal(&self, conn: &Connection, company: &Company) -> Result<Posted> {
        let lines: Vec<stock::SignedLine<'_>> = self
            .journal
            .iter()
            .map(|draft| stock::SignedLine {
                item: draft.item.as_str(),
                quantity: draft.quantity,
                rate: None,
            })
            .collect();
        // `optional` hands back an owned string (it trims), so it is bound first and borrowed
        // from for as long as the call needs it.
        let date = optional(&self.date);
        voucher::stock_journal(
            conn,
            company,
            &StockJournalInput {
                date: date.as_deref(),
                narration: self.narration.trim(),
                number: None,
            },
            &lines,
        )
    }

    /// Ask the engine what this entry would do. Reads only; nothing is written.
    fn preview(&self, conn: &Connection, company: &Company) -> Preview {
        let waiting_for_amount = if self.kind.is_goods() {
            self.amount.trim().is_empty() && self.lines.is_empty()
        } else {
            self.amount.trim().is_empty()
        };
        if self.first.trim().is_empty() || waiting_for_amount {
            return Preview::Waiting;
        }
        if !self.kind.is_goods() && self.second.trim().is_empty() {
            return Preview::Waiting;
        }
        if self.kind.is_goods() {
            // The lines are checked by the engine before anything is quoted, so an
            // unknown, a retired or a repeated item is refused in the engine's own words.
            let lines = self.item_lines();
            if let Err(error) = stock::prepare(conn, company, &lines, self.kind.flow()) {
                return Preview::Refused(error.to_string());
            }
            // A currency with no rate is refused while it is being typed, not at the post.
            if let Err(error) = self.foreign() {
                return Preview::Refused(error.to_string());
            }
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
        let gross = self.stated_taxable()?;
        let discount = self.discount()?;
        let state = optional(&self.state);
        let date = optional(&self.date);
        let quoted = match self.kind {
            Kind::CreditNote => voucher::quote_credit_note(
                conn,
                company,
                &SaleInput {
                    party: self.first.trim(),
                    taxable: gross,
                    gst_rate_bp: self.rate_bp,
                    discount,
                    round_off: self.round_off,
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
                    taxable: gross,
                    gst_rate_bp: self.rate_bp,
                    discount,
                    round_off: self.round_off,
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
                    taxable: gross,
                    gst_rate_bp: self.rate_bp,
                    discount,
                    round_off: self.round_off,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    ..Default::default()
                },
            ),
            // A sale carries the charges and the TCS (m103). The engine works both out, so
            // the preview and the post cannot disagree about them.
            _ => voucher::quote_sale_charged(
                conn,
                company,
                &SaleInput {
                    party: self.first.trim(),
                    taxable: gross,
                    gst_rate_bp: self.rate_bp,
                    discount,
                    round_off: self.round_off,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    ..Default::default()
                },
                self.charges()?,
                self.tcs_bp()?,
            ),
        }?;

        // A bill in another currency is previewed in rupees, at the rate on the form: the
        // figures the post will write, to the paisa (docs/forex-scope.md).
        match self.foreign()? {
            Some((code, rate)) => voucher::quote_at_rate(conn, quoted, &code, rate),
            None => Ok(quoted),
        }
    }

    /// The currency this bill is written in, when it is not rupees, and the rate typed for it.
    ///
    /// A currency with no rate is refused here rather than at the post, so the preview says so
    /// while the shopkeeper is still typing (D3).
    fn foreign(&self) -> Result<Option<(String, i64)>> {
        let code = self.currency.trim();
        if code.is_empty() || code.eq_ignore_ascii_case(bookself_core::fx::BASE) {
            return Ok(None);
        }
        let rate = bookself_core::fx::parse_rate(&self.fx_rate)?;
        Ok(Some((code.to_ascii_uppercase(), rate)))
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
                let mut line = format!(
                    "{} {}   {}",
                    lang.t(Key::MsgVoucherPosted),
                    posted.voucher.number,
                    money::format_amount(posted.voucher.total())
                );
                // The bill that bills a challan is named on the challan here, in the same
                // breath as the post: the goods have already left the shelf, and from now on
                // the bill is the paper that moves them (docs/order-scope.md, decision 4).
                if let Some(challan_id) = self.source_challan.take() {
                    match voucher::mark_billed(conn, company.id, challan_id, &posted.voucher.number)
                    {
                        Ok(challan) => line.push_str(&format!(
                            " -- {} {}",
                            lang.t(Key::MsgChallanBilled),
                            challan.number
                        )),
                        Err(error) => line.push_str(&format!(" -- {error}")),
                    }
                }
                self.say(line, Some(true));
                self.notes = posted.notes;
                self.amount.clear();
                self.narration.clear();
                self.lines.clear();
                // The charges and the TCS rate belonged to the bill just posted, not to the
                // next one: a freight figure that silently followed the form would be added
                // to a customer who never paid it.
                self.transport.clear();
                self.packing.clear();
                self.testing.clear();
                self.tcs_rate.clear();
                true
            }
            Err(error) => {
                self.say(error.to_string(), Some(false));
                false
            }
        }
    }

    fn submit_goods(&self, conn: &Connection, company: &Company) -> Result<Posted> {
        let gross = self.stated_taxable()?;
        let discount = self.discount()?;
        let lines = self.item_lines();
        let state = optional(&self.state);
        let date = optional(&self.date);
        let narration = self.narration.trim();

        // A bill in another currency posts through the engine's foreign door, and it carries
        // its item lines like any other bill: the lines are what the invoice says, in that
        // money, and the shelf moves at the rupees they became (docs/forex-scope.md).
        if let Some((code, rate)) = self.foreign()? {
            return match self.kind {
                Kind::CreditNote => voucher::credit_note_with_items_in_currency(
                    conn,
                    company,
                    &SaleInput {
                        party: self.first.trim(),
                        taxable: gross,
                        gst_rate_bp: self.rate_bp,
                        discount,
                        round_off: self.round_off,
                        place_of_supply: state.as_deref(),
                        date: date.as_deref(),
                        narration,
                        ..Default::default()
                    },
                    &lines,
                    &code,
                    rate,
                ),
                Kind::DebitNote => voucher::debit_note_with_items_in_currency(
                    conn,
                    company,
                    &PurchaseInput {
                        supplier: self.first.trim(),
                        taxable: gross,
                        gst_rate_bp: self.rate_bp,
                        discount,
                        round_off: self.round_off,
                        place_of_supply: state.as_deref(),
                        date: date.as_deref(),
                        narration,
                        ..Default::default()
                    },
                    &lines,
                    &code,
                    rate,
                ),
                Kind::Purchase => voucher::purchase_with_items_in_currency(
                    conn,
                    company,
                    &PurchaseInput {
                        supplier: self.first.trim(),
                        taxable: gross,
                        gst_rate_bp: self.rate_bp,
                        discount,
                        round_off: self.round_off,
                        place_of_supply: state.as_deref(),
                        date: date.as_deref(),
                        narration,
                        ..Default::default()
                    },
                    &lines,
                    &code,
                    rate,
                ),
                _ => voucher::sale_with_items_in_currency(
                    conn,
                    company,
                    &SaleInput {
                        party: self.first.trim(),
                        taxable: gross,
                        gst_rate_bp: self.rate_bp,
                        discount,
                        round_off: self.round_off,
                        place_of_supply: state.as_deref(),
                        date: date.as_deref(),
                        narration,
                        ..Default::default()
                    },
                    &lines,
                    &code,
                    rate,
                ),
            };
        }

        match self.kind {
            Kind::CreditNote => voucher::credit_note_with_items(
                conn,
                company,
                &SaleInput {
                    party: self.first.trim(),
                    taxable: gross,
                    gst_rate_bp: self.rate_bp,
                    discount,
                    round_off: self.round_off,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
                &lines,
            ),
            Kind::DebitNote => voucher::debit_note_with_items(
                conn,
                company,
                &PurchaseInput {
                    supplier: self.first.trim(),
                    taxable: gross,
                    gst_rate_bp: self.rate_bp,
                    discount,
                    round_off: self.round_off,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
                &lines,
            ),
            Kind::Purchase => voucher::purchase_with_items(
                conn,
                company,
                &PurchaseInput {
                    supplier: self.first.trim(),
                    taxable: gross,
                    gst_rate_bp: self.rate_bp,
                    discount,
                    round_off: self.round_off,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
                &lines,
            ),
            _ => voucher::sale_with_items_charged(
                conn,
                company,
                &SaleInput {
                    party: self.first.trim(),
                    taxable: gross,
                    gst_rate_bp: self.rate_bp,
                    discount,
                    round_off: self.round_off,
                    place_of_supply: state.as_deref(),
                    date: date.as_deref(),
                    narration,
                    ..Default::default()
                },
                &lines,
                self.charges()?,
                self.tcs_bp()?,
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
                // TCS is a leg of its own, after the tax, on its own liability ledger. It is
                // read back out of the engine's own quote -- what the total holds that the
                // value, the tax and the rounding do not -- so the preview balances on exactly
                // the figures the post will write (m103).
                let tcs = quote.total - quote.taxable - quote.tax() - quote.round_off;
                if tcs > 0 {
                    rows.push((chart::LEDGER_TCS_PAYABLE.to_string(), Side::Credit, tcs));
                }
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
        // The paisa the rounding moved, on the side that balances the voucher: the party's
        // leg is the rounded one, so a total rounded up sits opposite to it.
        if quote.round_off != 0 {
            let party_side = match self.kind {
                Kind::Sale | Kind::DebitNote => Side::Debit,
                _ => Side::Credit,
            };
            let side = if quote.round_off > 0 {
                party_side.opposite()
            } else {
                party_side
            };
            rows.push((
                chart::LEDGER_ROUND_OFF.to_string(),
                side,
                quote.round_off.abs(),
            ));
        }
        rows
    }

    /// Blank the amount, the narration and the last result; the ledgers and the date
    /// stay, because the next entry is usually for the same party.
    fn clear(&mut self) {
        self.amount.clear();
        self.narration.clear();
        self.currency.clear();
        self.fx_rate.clear();
        self.lines.clear();
        self.line_item.clear();
        self.line_qty.clear();
        self.line_rate.clear();
        self.journal.clear();
        self.journal_item.clear();
        self.journal_qty.clear();
        self.notes.clear();
        self.quiet();
    }

    /// The item lines as the engine takes them: a name and two numbers each.
    fn item_lines(&self) -> Vec<stock::NewLine<'_>> {
        self.lines
            .iter()
            .map(|draft| stock::NewLine::new(draft.item.as_str(), draft.quantity, draft.rate))
            .collect()
    }

    /// The discount the form is asking for, in the engine's own terms.
    ///
    /// A blank figure is no discount: a shopkeeper who picks "Percent" and types nothing has
    /// not decided yet, and a bill is never refused for that.
    fn discount(&self) -> Result<Discount> {
        let text = self.discount_value.trim();
        match self.discount_kind {
            DiscountKind::None => Ok(Discount::None),
            DiscountKind::Percent => {
                if text.is_empty() {
                    return Ok(Discount::None);
                }
                Ok(Discount::Percent(percent_to_bp(text)?))
            }
            DiscountKind::Amount => {
                if text.is_empty() {
                    return Ok(Discount::None);
                }
                Ok(Discount::Amount(money::parse_amount(text)?))
            }
        }
    }

    /// The charges the form is asking for, in the engine's own terms (m103).
    ///
    /// A blank box is no charge: a bill is never refused because the shopkeeper has not decided
    /// yet. A figure that is not money is refused here, while he is still typing.
    fn charges(&self) -> Result<Charges> {
        let charges = Charges {
            transport: charge_box(&self.transport)?,
            packing: charge_box(&self.packing)?,
            testing: charge_box(&self.testing)?,
        };
        charges.checked()
    }

    /// The TCS rate the form is asking for, in basis points. Blank is none, which is the
    /// default and what nearly every bill carries.
    fn tcs_bp(&self) -> Result<i64> {
        let text = self.tcs_rate.trim();
        if text.is_empty() {
            return Ok(0);
        }
        voucher::checked_tcs_rate(percent_to_bp(text)?)
    }

    /// Say something on the outcome line, and say what kind of thing it is.
    fn say(&mut self, text: String, ok: Option<bool>) {
        self.outcome = Some(text);
        self.outcome_ok = ok;
    }

    /// Take the outcome line back to empty, and forget what kind of thing it was.
    fn quiet(&mut self) {
        self.outcome = None;
        self.outcome_ok = None;
    }

    /// What the lines add up to, in paise: the bill's taxable value once there are any.
    fn lines_total(&self) -> i64 {
        self.lines
            .iter()
            .map(|draft| items::value_of(draft.quantity, draft.rate))
            .sum()
    }

    /// The taxable value this voucher will post: the lines' total when the bill is
    /// itemised, the typed figure otherwise.
    fn stated_taxable(&self) -> Result<i64> {
        if self.lines.is_empty() {
            money::parse_amount(&self.amount)
        } else {
            Ok(self.lines_total())
        }
    }

    /// Add the typed row to the bill.
    ///
    /// The two numbers are parsed here, once, so the table on screen and the engine read
    /// the same figures. A fourth decimal, a word or a blank is refused by the engine and
    /// the window repeats what it said.
    fn add_line(&mut self, lang: Lang) {
        let item = self.line_item.trim().to_string();
        if item.is_empty() {
            self.say(lang.t(Key::MsgLineItemRequired).to_string(), Some(false));
            return;
        }
        if self
            .lines
            .iter()
            .any(|draft| draft.item.eq_ignore_ascii_case(&item))
        {
            self.say(lang.t(Key::MsgLineAlreadyThere).to_string(), Some(false));
            return;
        }
        let quantity = match items::parse_quantity(&self.line_qty) {
            Ok(quantity) => quantity,
            Err(error) => {
                self.say(error.to_string(), Some(false));
                return;
            }
        };
        let rate = match money::parse_amount(&self.line_rate) {
            Ok(rate) => rate,
            Err(error) => {
                self.outcome = Some(error.to_string());
                return;
            }
        };
        self.lines.push(Draft {
            item,
            quantity,
            rate,
        });
        self.line_item.clear();
        self.line_qty.clear();
        self.line_rate.clear();
        self.quiet();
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

/// What the shelf says one unit of this item is worth, in paise.
///
/// The same figure the engine will value the line at, read here only so the form can show it:
/// the average the books already carry, never a rate typed on this screen (m113).
fn journal_rate(conn: &Connection, company: &Company, item: &str) -> Result<i64> {
    let found = items::get(conn, company.id, item)?;
    Ok(stock::position(conn, found.id)?.average_rate())
}

/// A stock journal's quantity as a shopkeeper types it: `2.5` in, `-2.5` out.
///
/// The sign is read here and nowhere else. `items::parse_quantity` refuses a negative on
/// purpose -- on every other voucher the direction is the voucher's business, not the line's --
/// so the minus is peeled off first and put back on the number the engine's parser returns
/// (m113).
fn journal_quantity(text: &str) -> Result<i64> {
    let text = text.trim();
    let (sign, figure) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let quantity = items::parse_quantity(figure)?;
    if quantity == 0 {
        return Err(bookself_core::error::BookselfError::validation(
            "a stock journal line needs a quantity: 2.5 brings goods in, -2.5 takes them out",
        ));
    }
    Ok(sign * quantity)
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

/// Every item still being traded, for the line's picker.
fn shelf_choices(conn: &Connection, company: &Company) -> Vec<String> {
    items::list(conn, company.id, true)
        .map(|list| list.into_iter().map(|item| item.name).collect())
        .unwrap_or_default()
}

/// The item picker beside a line's name field.
fn item_picker(ui: &mut egui::Ui, id: &str, lang: Lang, choices: &[String], target: &mut String) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(lang.t(Key::ActionChoose))
        .show_ui(ui, |ui| {
            if choices.is_empty() {
                ui.label(lang.t(Key::NoItemYet));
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
            if quote.discount > 0 {
                ui.label(lang.t(Key::RowGross));
                ui.monospace(money::format_amount(quote.gross));
                ui.end_row();
                ui.label(lang.t(Key::RowLessDiscount));
                ui.monospace(format!("-{}", money::format_amount(quote.discount)));
                ui.end_row();
            }
            ui.label(lang.t(Key::RowTaxable));
            ui.monospace(money::format_amount(quote.taxable));
            ui.end_row();
            ui.label(lang.t(Key::RowGst));
            ui.monospace(money::format_amount(quote.tax()));
            ui.end_row();
            // TCS, when the bill collects any: without this line the figures above would not
            // add up to the total below, and the shopkeeper would be right to doubt it.
            let tcs = quote.total - quote.taxable - quote.tax() - quote.round_off;
            if tcs > 0 {
                ui.label(lang.t(Key::RowTcs));
                ui.monospace(money::format_amount(tcs));
                ui.end_row();
            }
            if quote.round_off != 0 {
                ui.label(lang.t(Key::RowRoundOff));
                ui.monospace(signed(quote.round_off));
                ui.end_row();
            }
            ui.label(lang.t(Key::RowGrandTotal));
            ui.monospace(money::format_amount(quote.total));
            ui.end_row();
        });
}

/// A figure with the sign it moved by, the way an invoice writes a round-off: `+0.40`.
fn signed(paise: i64) -> String {
    let sign = if paise < 0 { "-" } else { "+" };
    format!("{sign}{}", money::format_amount(paise.abs()))
}

/// A percentage typed by a shopkeeper, in basis points: `2.5` is `250`.
///
/// Two decimals at most, refused rather than rounded away, and no float anywhere: `2.5` is
/// read as two rupees fifty paise of percent, which is what the bill will charge.
fn percent_to_bp(text: &str) -> Result<i64> {
    let text = text.trim().trim_end_matches('%').trim();
    let (whole_text, fraction_text) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (text, ""),
    };
    if whole_text.is_empty() && fraction_text.is_empty() {
        return Err(bookself_core::BookselfError::validation(
            "a percentage needs a number, e.g. 2.5",
        ));
    }
    let whole: i64 = if whole_text.is_empty() {
        0
    } else {
        whole_text.parse().map_err(|_| {
            bookself_core::BookselfError::validation(format!(
                "{text:?} is not a percentage: enter a number like 2.5"
            ))
        })?
    };
    if fraction_text.len() > 2 {
        return Err(bookself_core::BookselfError::validation(format!(
            "{text:?} has more than two decimals: a discount is a percentage to two places"
        )));
    }
    let fraction: i64 = if fraction_text.is_empty() {
        0
    } else {
        let padded = format!("{fraction_text:0<2}");
        padded.parse().map_err(|_| {
            bookself_core::BookselfError::validation(format!(
                "{text:?} is not a percentage: enter a number like 2.5"
            ))
        })?
    };
    let bp = whole
        .checked_mul(100)
        .and_then(|value| value.checked_add(fraction))
        .ok_or_else(|| {
            bookself_core::BookselfError::validation(format!("{text:?} is too large a discount"))
        })?;
    Ok(bp)
}

/// One charge box read as money: blank is nothing, which is what nearly every bill has.
fn charge_box(text: &str) -> Result<i64> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(0);
    }
    money::parse_amount(text)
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
    let dark = ui.visuals().dark_mode;
    let colour = if debit == credit {
        crate::gui::ok_colour(dark)
    } else {
        crate::gui::bad_colour(dark)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_keeps_what_was_typed_and_the_total_is_the_engines() {
        let mut entry = Entry::new();
        entry.line_item = "Rice".to_string();
        entry.line_qty = "2.5".to_string();
        entry.line_rate = "60".to_string();
        entry.add_line(Lang::En);
        entry.line_item = "Sugar".to_string();
        entry.line_qty = "3".to_string();
        entry.line_rate = "45.50".to_string();
        entry.add_line(Lang::En);

        let lines = entry.item_lines();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].item, "Rice");
        assert_eq!(lines[0].quantity, 2_500);
        assert_eq!(lines[0].rate, 6_000);
        assert_eq!(lines[1].quantity, 3_000);
        // 2.5 at 60 is 150 rupees, 3 at 45.50 is 136.50: 286.50 in paise.
        assert_eq!(entry.lines_total(), 28_650);
        // The row is emptied once its line is on the bill.
        assert!(entry.line_item.is_empty());
        assert!(entry.line_qty.is_empty());
        assert!(entry.line_rate.is_empty());
    }

    #[test]
    fn a_line_nobody_can_read_is_refused_and_not_added() {
        let mut entry = Entry::new();
        entry.line_item = "Rice".to_string();
        entry.line_qty = "2.5001".to_string();
        entry.line_rate = "60".to_string();
        entry.add_line(Lang::En);
        assert!(entry.lines.is_empty());
        assert!(entry.outcome.is_some());

        // The same item a second time on one bill is the engine's refusal, said early.
        entry.line_qty = "2".to_string();
        entry.add_line(Lang::En);
        entry.line_item = "rice".to_string();
        entry.line_qty = "1".to_string();
        entry.add_line(Lang::En);
        assert_eq!(entry.lines.len(), 1);
        assert!(entry.outcome.is_some());
    }

    #[test]
    fn a_bill_in_dollars_needs_a_rate_before_it_needs_anything_else() {
        let mut entry = Entry::new();
        // No currency is rupees, the books' own, and rupees need no rate.
        assert!(entry.foreign().expect("rupees").is_none());
        entry.currency = "inr".to_string();
        assert!(entry.foreign().expect("rupees, spelled out").is_none());
        // A currency with no rate is refused as it is typed, not at the post.
        entry.currency = "usd".to_string();
        entry.fx_rate.clear();
        assert!(entry.foreign().is_err());
        // With a rate it is the engine's own reading of it, the code upper-cased.
        entry.fx_rate = "83.25".to_string();
        let (code, rate) = entry.foreign().expect("dollars").expect("a currency");
        assert_eq!(code, "USD");
        assert_eq!(rate, 83_250_000);
    }

    #[test]
    fn a_document_turns_into_the_form_its_money_belongs_in() {
        assert_eq!(bill_kind_for(VoucherType::SalesOrder), Some(Kind::Sale));
        assert_eq!(
            bill_kind_for(VoucherType::DeliveryChallan),
            Some(Kind::Sale),
            "goods that left without a bill are waiting for a sale"
        );
        assert_eq!(
            bill_kind_for(VoucherType::PurchaseOrder),
            Some(Kind::Purchase)
        );
        assert_eq!(bill_kind_for(VoucherType::Sale), None);
    }

    #[test]
    fn the_flow_follows_the_voucher_type() {
        assert_eq!(Kind::Sale.flow(), stock::Flow::Out);
        assert_eq!(Kind::CreditNote.flow(), stock::Flow::In);
        assert_eq!(Kind::Purchase.flow(), stock::Flow::In);
        assert_eq!(Kind::DebitNote.flow(), stock::Flow::Out);
    }
}
