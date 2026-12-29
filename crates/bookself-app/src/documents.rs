//! The two documents of F3b: an order each way, and the delivery challan.
//!
//! A document carries goods and a party and no money, so this screen cannot post a rupee:
//! it collects the goods, hands them to `voucher::document`, and shows what came back. An
//! order moves nothing; a challan takes the quantity off the shelf, and the shelf underneath
//! the list is the stock book's own figure, not a second count (`docs/order-scope.md`).
//!
//! What this screen deliberately does not do: print (m52), or turn an order into a bill
//! (m51). A challan sits here marked **waiting** until a bill names it.

use crate::calendar;
use crate::i18n::{Key, Lang};
use crate::print;
use bookself_core::document_html::DocumentPaper;
use bookself_core::models::{Company, Voucher, VoucherType};
use bookself_core::stock;
use bookself_core::{items, money, voucher};
use eframe::egui;
use rusqlite::Connection;

/// Which of the two lists is on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Orders,
    Challans,
}

/// One line of the document being typed, already parsed: the text is gone by now.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DraftLine {
    item: String,
    /// Milli-units, always positive: the document decides which way the goods go.
    quantity: i64,
    /// Paise per whole unit.
    rate: i64,
}

impl DraftLine {
    /// What this line is worth, in paise, rounded half up -- the engine's own arithmetic.
    fn amount(&self) -> i64 {
        items::value_of(self.quantity, self.rate)
    }
}

/// What the screen is asking the window to do next.
///
/// Only one request leaves this file: a **bill** is the entry form's business, so the form is
/// filled from the paper and the window switches to it. Turning an order into a challan stays
/// here, because a challan is this screen's own document.
#[derive(Debug, Clone)]
pub enum DocRequest {
    /// Fill the bill form from this document and go there.
    BillFrom(Voucher),
}

/// Which of a document's three papers the shopkeeper asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Paper {
    /// The A4 sheet: filed, and handed to a customer.
    Sheet,
    /// The 58 mm roll: what travels with the goods.
    Roll,
    /// The plain-text copy: for a printer that wants bytes.
    Text,
}

/// One frame's result: whether the books changed, and what to do next.
#[derive(Debug, Clone, Default)]
pub struct DocOutcome {
    pub changed: bool,
    pub request: Option<DocRequest>,
}

/// One row of the list under the form.
struct Row {
    voucher: Voucher,
    /// Paise the goods on the paper are worth. Never a tax, never a total.
    goods: i64,
    /// How many lines the paper carries.
    lines: usize,
}

pub struct Documents {
    tab: Tab,
    /// Which kind of order is being typed: a sales order or a purchase order.
    order_kind: VoucherType,
    party: String,
    date: String,
    narration: String,
    item: String,
    quantity: String,
    rate: String,
    drafts: Vec<DraftLine>,
    rows: Vec<Row>,
    /// Why the next cancel happens. The engine refuses a blank reason, so a shopkeeper who
    /// leaves the box empty is told by the books themselves rather than by a silent no-op.
    cancel_reason: String,
    outcome: Option<String>,
    loaded_for: Option<i64>,
}

/// The draft lines of a document, read off another paper's lines.
///
/// A document stores its goods signed -- a challan's lines are negative, an order's positive --
/// but the form always types a positive quantity: the kind of document decides the direction,
/// never the number in the box.
fn drafts_from(lines: &[stock::ItemLine]) -> Vec<DraftLine> {
    lines
        .iter()
        .map(|line| DraftLine {
            item: line.item_name.clone(),
            quantity: line.quantity.abs(),
            rate: line.rate,
        })
        .collect()
}

impl Documents {
    pub fn new() -> Self {
        Self {
            tab: Tab::Orders,
            order_kind: VoucherType::SalesOrder,
            party: String::new(),
            date: String::new(),
            narration: String::new(),
            item: String::new(),
            quantity: String::new(),
            rate: String::new(),
            drafts: Vec::new(),
            rows: Vec::new(),
            cancel_reason: String::new(),
            outcome: None,
            loaded_for: None,
        }
    }

    /// The list is per company, so switching company reloads it.
    pub fn invalidate(&mut self) {
        self.loaded_for = None;
    }

    /// Draw the screen. The outcome says whether the books changed, and whether the window
    /// should carry a paper across to the bill form.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
    ) -> DocOutcome {
        if self.loaded_for != Some(company.id) {
            self.refresh(conn, company);
        }
        let shelf = items::list(conn, company.id, true).unwrap_or_default();

        let mut changed = false;
        let mut clear = false;
        let mut add = false;
        let mut remove: Option<usize> = None;
        let mut post = false;
        let mut cancel: Option<i64> = None;
        let mut bill_from: Option<Voucher> = None;
        let mut challan_from: Option<Voucher> = None;
        let mut paper_job: Option<(i64, Paper)> = None;

        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::NavDocuments));
            ui.separator();
            if ui
                .selectable_label(self.tab == Tab::Orders, lang.t(Key::DocTabOrders))
                .clicked()
                && self.tab != Tab::Orders
            {
                self.tab = Tab::Orders;
                self.drafts.clear();
                self.refresh(conn, company);
            }
            if ui
                .selectable_label(self.tab == Tab::Challans, lang.t(Key::DocTabChallans))
                .clicked()
                && self.tab != Tab::Challans
            {
                self.tab = Tab::Challans;
                self.drafts.clear();
                self.refresh(conn, company);
            }
            ui.separator();
            if ui.button(lang.t(Key::ActionClear)).clicked() {
                clear = true;
            }
        });
        ui.add_space(4.0);

        // The list first: what has already been written, newest last.
        if self.rows.is_empty() {
            ui.label(lang.t(Key::MsgNoRows));
        } else {
            egui::ScrollArea::vertical()
                .id_salt("documents-list")
                .max_height(220.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("documents")
                        .num_columns(7)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong(lang.t(Key::ColumnVoucher));
                            ui.strong(lang.t(Key::ColumnDate));
                            ui.strong(lang.t(Key::FieldParty));
                            ui.strong(lang.t(Key::ColumnItem));
                            ui.strong(lang.t(Key::ColumnAmount));
                            ui.strong(lang.t(Key::ColumnStatus));
                            ui.label("");
                            ui.end_row();

                            for row in &self.rows {
                                ui.monospace(row.voucher.number.as_str());
                                ui.label(row.voucher.date.as_str());
                                ui.label(row.voucher.party.as_deref().unwrap_or("-"));
                                ui.monospace(row.lines.to_string());
                                ui.monospace(money::format_amount(row.goods));
                                let status = match (
                                    &row.voucher.billed_as,
                                    row.voucher.voucher_type.is_challan(),
                                ) {
                                    (Some(number), _) => {
                                        format!("{} {number}", lang.t(Key::DocBilledAs))
                                    }
                                    (None, true) => lang.t(Key::DocWaiting).to_string(),
                                    // An order waits for its goods, not for a bill.
                                    (None, false) => "-".to_string(),
                                };
                                ui.label(status);
                                let live = row.voucher.cancelled_at.is_none();
                                ui.horizontal(|ui| {
                                    if live {
                                        if ui.button(lang.t(Key::ActionMakeBill)).clicked() {
                                            bill_from = Some(row.voucher.clone());
                                        }
                                        if row.voucher.voucher_type.is_order()
                                            && ui.button(lang.t(Key::ActionMakeChallan)).clicked()
                                        {
                                            challan_from = Some(row.voucher.clone());
                                        }
                                        if ui.button(lang.t(Key::ActionCancelVoucher)).clicked() {
                                            cancel = Some(row.voucher.id);
                                        }
                                    }
                                    // A cancelled document still prints: the paper is the
                                    // record of goods that moved, and it says on its face that
                                    // it was cancelled.
                                    if ui.button(lang.t(Key::PaperA4)).clicked() {
                                        paper_job = Some((row.voucher.id, Paper::Sheet));
                                    }
                                    if ui.button(lang.t(Key::PaperRoll)).clicked() {
                                        paper_job = Some((row.voucher.id, Paper::Roll));
                                    }
                                    if ui.button(lang.t(Key::PaperText)).clicked() {
                                        paper_job = Some((row.voucher.id, Paper::Text));
                                    }
                                });
                                ui.end_row();
                            }
                        });
                });
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldCancelReason));
            ui.add(
                egui::TextEdit::singleline(&mut self.cancel_reason)
                    .hint_text(lang.t(Key::HintCancelReason))
                    .desired_width(260.0),
            );
            ui.label(lang.t(Key::MsgDocumentNoMoney));
        });

        ui.separator();
        ui.horizontal(|ui| {
            if self.tab == Tab::Orders {
                ui.label(lang.t(Key::ColumnType));
                egui::ComboBox::from_id_salt("documents-order-kind")
                    .selected_text(crate::vouchers::type_label(self.order_kind, lang))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.order_kind,
                            VoucherType::SalesOrder,
                            lang.t(Key::NavSalesOrder),
                        );
                        ui.selectable_value(
                            &mut self.order_kind,
                            VoucherType::PurchaseOrder,
                            lang.t(Key::NavPurchaseOrder),
                        );
                    });
            } else {
                ui.label(lang.t(Key::NavDeliveryChallan));
            }
        });
        ui.add_space(4.0);

        egui::Grid::new("documents-form")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(lang.t(Key::FieldParty));
                ui.add(
                    egui::TextEdit::singleline(&mut self.party)
                        .hint_text(lang.t(Key::HintParty))
                        .desired_width(260.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldDocDate));
                calendar::date_field(
                    ui,
                    "document-date",
                    lang,
                    &mut self.date,
                    "2026-04-01",
                    120.0,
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
        ui.label(lang.t(Key::HeadingItemLines));
        egui::Grid::new("documents-lines")
            .num_columns(4)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(lang.t(Key::ColumnItem));
                ui.label(lang.t(Key::ColumnQty));
                ui.label(lang.t(Key::ColumnRate));
                ui.label("");
                ui.end_row();

                ui.horizontal(|ui| {
                    let label = if self.item.is_empty() {
                        lang.t(Key::ActionChoose).to_string()
                    } else {
                        self.item.clone()
                    };
                    egui::ComboBox::from_id_salt("documents-item")
                        .selected_text(label.as_str())
                        .show_ui(ui, |ui| {
                            for item in &shelf {
                                ui.selectable_value(
                                    &mut self.item,
                                    item.name.clone(),
                                    item.name.as_str(),
                                );
                            }
                        });
                });
                ui.add(
                    egui::TextEdit::singleline(&mut self.quantity)
                        .hint_text(lang.t(Key::HintLineQty))
                        .desired_width(90.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.rate)
                        .hint_text(lang.t(Key::HintLineRate))
                        .desired_width(110.0),
                );
                if ui.button(lang.t(Key::ActionAddLine)).clicked() {
                    add = true;
                }
                ui.end_row();
            });

        if self.drafts.is_empty() {
            ui.label(lang.t(Key::MsgNoLines));
        } else {
            egui::Grid::new("documents-drafts")
                .num_columns(5)
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for (index, line) in self.drafts.iter().enumerate() {
                        ui.label(line.item.as_str());
                        ui.monospace(items::quantity_text(line.quantity));
                        ui.monospace(money::format_amount(line.rate));
                        ui.monospace(money::format_amount(line.amount()));
                        if ui.button(lang.t(Key::ActionRemoveLine)).clicked() {
                            remove = Some(index);
                        }
                        ui.end_row();
                    }
                });
        }

        ui.add_space(4.0);
        let post_label = if self.tab == Tab::Challans {
            lang.t(Key::NavDeliveryChallan)
        } else {
            lang.t(Key::ActionPost)
        };
        ui.horizontal(|ui| {
            if ui.button(post_label).clicked() {
                post = true;
            }
        });

        if clear {
            self.start_new();
        }
        if add {
            self.add_line(lang);
        }
        if let Some(index) = remove {
            if index < self.drafts.len() {
                self.drafts.remove(index);
            }
        }
        if let Some(id) = cancel {
            match voucher::cancel(conn, id, self.cancel_reason.trim()) {
                Ok(()) => {
                    self.outcome = Some(lang.t(Key::MsgCancelled).to_string());
                    self.cancel_reason.clear();
                    changed = true;
                }
                Err(error) => self.outcome = Some(error.to_string()),
            }
        }
        if let Some(order) = challan_from {
            self.draft_from_order(conn, &order, lang);
        }
        if let Some((id, paper)) = paper_job {
            self.write_paper(conn, company, id, paper, lang);
        }
        if post && self.post(conn, company, lang) {
            changed = true;
        }
        if changed {
            self.refresh(conn, company);
        }
        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
        DocOutcome {
            changed,
            request: bill_from.map(DocRequest::BillFrom),
        }
    }

    /// Write one of a document's three papers, and open the two that are read on screen.
    ///
    /// The paper itself is the engine's (`document_html`); this only puts the file where a
    /// shopkeeper can find it again, the same way a bill is written.
    fn write_paper(
        &mut self,
        conn: &Connection,
        company: &Company,
        id: i64,
        paper: Paper,
        lang: Lang,
    ) {
        let labels = print::doc_labels(lang);
        let document = match DocumentPaper::build(conn, company, id) {
            Ok(document) => document,
            Err(error) => {
                self.outcome = Some(format!("{} {error}", lang.t(Key::MsgBillRefused)));
                return;
            }
        };
        let written = match paper {
            Paper::Sheet => print::write_document(&document, &labels),
            Paper::Roll => print::write_document_thermal(&document, &labels),
            Paper::Text => print::write_document_text(&document, &labels),
        };
        match written {
            Ok(path) => {
                let mut line = format!("{} {}", lang.t(Key::MsgPaperWritten), path.display());
                // The text copy is for a printer, not a person: it is written, not opened.
                if paper != Paper::Text {
                    if let Err(error) = print::open_in_browser(&path) {
                        line.push_str(&format!(" -- {error}"));
                    }
                }
                self.outcome = Some(line);
            }
            Err(error) => {
                self.outcome = Some(format!("{} {error}", lang.t(Key::MsgBillRefused)));
            }
        }
    }

    /// Take an order's paper and put its goods in the challan draft: the shop sends what it
    /// asked for, and the order is left where it is -- an order is not consumed by sending
    /// the goods (`docs/order-scope.md`, decision 2).
    fn draft_from_order(&mut self, conn: &Connection, order: &Voucher, lang: Lang) {
        let lines = stock::lines_of(conn, order.id).unwrap_or_default();
        self.tab = Tab::Challans;
        self.party = order.party.clone().unwrap_or_default();
        self.narration = order.number.clone();
        self.drafts = drafts_from(&lines);
        self.outcome = Some(format!(
            "{} {}",
            lang.t(Key::MsgLinesFromDocument),
            order.number
        ));
    }

    /// The kind this screen posts right now: the challan, or whichever order is chosen.
    fn kind(&self) -> VoucherType {
        match self.tab {
            Tab::Challans => VoucherType::DeliveryChallan,
            Tab::Orders => self.order_kind,
        }
    }

    /// Parse the three boxes into a draft line and put it in the table.
    fn add_line(&mut self, lang: Lang) -> bool {
        let name = self.item.trim().to_string();
        if name.is_empty() {
            self.outcome = Some(lang.t(Key::MsgLineItemRequired).to_string());
            return false;
        }
        if self.drafts.iter().any(|line| line.item == name) {
            self.outcome = Some(lang.t(Key::MsgLineAlreadyThere).to_string());
            return false;
        }
        let quantity = match items::parse_quantity(&self.quantity) {
            Ok(quantity) => quantity,
            Err(error) => {
                self.outcome = Some(error.to_string());
                return false;
            }
        };
        let rate = match money::parse_amount(&self.rate) {
            Ok(rate) => rate,
            Err(error) => {
                self.outcome = Some(error.to_string());
                return false;
            }
        };
        self.drafts.push(DraftLine {
            item: name,
            quantity,
            rate,
        });
        self.quantity.clear();
        true
    }

    /// Hand the document to the engine and say what came back.
    fn post(&mut self, conn: &Connection, company: &Company, lang: Lang) -> bool {
        if self.drafts.is_empty() {
            self.outcome = Some(lang.t(Key::MsgNoLines).to_string());
            return false;
        }
        let kind = self.kind();
        // The lines borrow the draft's own names, so they are copied out of `self` first: the
        // outcome below is written back into it.
        let drafts = self.drafts.clone();
        let lines: Vec<stock::NewLine<'_>> = drafts
            .iter()
            .map(|line| stock::NewLine::new(line.item.as_str(), line.quantity, line.rate))
            .collect();
        let input = voucher::DocumentInput {
            kind,
            party: self.party.trim(),
            date: Some(self.date.trim()),
            narration: self.narration.trim(),
            number: None,
        };

        match voucher::document(conn, company, &input, &lines) {
            Ok(posted) => {
                let key = if kind.is_challan() {
                    Key::MsgChallanPosted
                } else {
                    Key::MsgOrderPosted
                };
                let mut line = format!("{} {}", lang.t(key), posted.voucher.number);
                for note in &posted.notes {
                    line.push_str(&format!(" -- {note}"));
                }
                self.outcome = Some(line);
                self.start_new();
                true
            }
            Err(error) => {
                self.outcome = Some(error.to_string());
                false
            }
        }
    }

    fn start_new(&mut self) {
        self.party.clear();
        self.date.clear();
        self.narration.clear();
        self.quantity.clear();
        self.rate.clear();
        self.drafts.clear();
    }

    /// Read the two lists this company has. Both are asked for every time: a document is
    /// cheap to list and the shop wants to see the challan it just wrote.
    fn refresh(&mut self, conn: &Connection, company: &Company) {
        let kind = match self.tab {
            Tab::Challans => VoucherType::DeliveryChallan,
            Tab::Orders => self.order_kind,
        };
        let filter = voucher::VoucherFilter {
            kind: Some(kind),
            limit: Some(200),
            include_cancelled: true,
            ..voucher::VoucherFilter::default()
        };
        let mut rows = Vec::new();
        if let Ok(found) = voucher::list(conn, company.id, &filter) {
            for document in found {
                let lines = stock::lines_of(conn, document.id).unwrap_or_default();
                rows.push(Row {
                    goods: lines.iter().map(|line| line.amount).sum(),
                    lines: lines.len(),
                    voucher: document,
                });
            }
        }
        self.rows = rows;
        self.loaded_for = Some(company.id);
    }
}

impl Default for Documents {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_line_is_worth_the_engines_own_figure() {
        let line = DraftLine {
            item: "Sugar 1kg".to_string(),
            quantity: 2_500,
            rate: 4_500,
        };
        assert_eq!(line.amount(), 11_250, "2.5 kg at 45.00");
    }

    #[test]
    fn a_challan_line_comes_back_into_the_form_as_a_positive_quantity() {
        let lines = vec![stock::ItemLine {
            item_id: 1,
            item_name: "Sugar 1kg".to_string(),
            unit: "kg".to_string(),
            quantity: -2_000,
            rate: 4_500,
            amount: 9_000,
            base_rate: 4_500,
            base_amount: 9_000,
        }];
        let drafts = drafts_from(&lines);
        assert_eq!(drafts.len(), 1);
        assert_eq!(
            drafts[0].quantity, 2_000,
            "the form types the goods, not the sign"
        );
        assert_eq!(drafts[0].rate, 4_500);
        assert_eq!(drafts[0].item, "Sugar 1kg");
    }

    #[test]
    fn the_screen_posts_the_kind_its_own_tab_says_it_does() {
        let mut screen = Documents::new();
        assert_eq!(screen.kind(), VoucherType::SalesOrder);
        screen.order_kind = VoucherType::PurchaseOrder;
        assert_eq!(screen.kind(), VoucherType::PurchaseOrder);
        screen.tab = Tab::Challans;
        assert_eq!(
            screen.kind(),
            VoucherType::DeliveryChallan,
            "the challan tab is a challan whatever the order picker says"
        );
    }
}
