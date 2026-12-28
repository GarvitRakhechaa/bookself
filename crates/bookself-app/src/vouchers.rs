//! The voucher list: what is in the books, and the cancel box that voids a wrong one.
//!
//! Rows come from `voucher::summaries` — one query, no entry lines — and cancelling goes
//! through `voucher::cancel`, so the audit trail keeps a reason the engine validated.
//! The screen never edits a voucher and never deletes one: a wrong entry is voided, and
//! the reports stop counting it.

use crate::i18n::{Key, Lang};
use crate::print;
use bookself_core::bill::Bill;
use bookself_core::models::{Company, VoucherSummary, VoucherType};
use bookself_core::money;
use bookself_core::users::{Need, Role};
use bookself_core::voucher::{self, VoucherFilter};
use eframe::egui;
use rusqlite::Connection;

/// How many rows one page asks for. The day book of a small business fits well inside
/// this; a bigger range is a report, not a list.
const PAGE: i64 = 500;

/// A voucher the box below the list is showing, copied out so the list is free to be
/// reloaded while the box is drawn.
struct Chosen {
    id: i64,
    number: String,
    kind: VoucherType,
    cancelled: bool,
    reason: String,
}

pub struct Vouchers {
    from: String,
    to: String,
    include_cancelled: bool,
    /// Free text: a voucher number, a narration, or a type. Never reaches the database.
    search: String,
    /// The register: one voucher type, or `None` for every voucher in the range. This one
    /// does reach the database -- `voucher::summaries` filters by kind, so the 500-row page
    /// is the register's page, not a page of everything.
    kind: Option<VoucherType>,
    rows: Vec<VoucherSummary>,
    selected: Option<i64>,
    reason: String,
    outcome: Option<String>,
    /// Which company the rows belong to: switching company reloads and clears the box.
    loaded_for: Option<i64>,
    dirty: bool,
}

impl Vouchers {
    pub fn new() -> Self {
        Self {
            from: String::new(),
            to: String::new(),
            include_cancelled: false,
            search: String::new(),
            kind: None,
            rows: Vec::new(),
            selected: None,
            reason: String::new(),
            outcome: None,
            loaded_for: None,
            dirty: true,
        }
    }

    /// Ask for a reload on the next draw: something else in the window changed the books.
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    /// Draw the list and the cancel box. Returns true when a voucher was cancelled, so
    /// the caller can reload the reports behind it.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
        role: Role,
    ) -> bool {
        if self.loaded_for != Some(company.id) {
            self.selected = None;
            self.reason.clear();
            self.outcome = None;
            self.dirty = true;
        }
        if self.dirty {
            self.reload(conn, company);
        }

        let mut cancelled_one = false;

        // A register is the same list with one voucher type kept, so the title says which
        // one: "Sale register", the way a shopkeeper reads it off Tally.
        let title = match self.kind {
            Some(kind) => format!("{} {}", type_label(kind, lang), lang.t(Key::FieldRegister)),
            None => lang.t(Key::NavVouchers).to_string(),
        };
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.separator();
            ui.label(lang.t(Key::FieldDateFrom));
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.from)
                        .hint_text("2026-04-01")
                        .desired_width(100.0),
                )
                .changed()
            {
                self.dirty = true;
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
                self.dirty = true;
            }
            if ui
                .checkbox(
                    &mut self.include_cancelled,
                    lang.t(Key::ActionShowCancelled),
                )
                .changed()
            {
                self.dirty = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldRegister));
            let current = match self.kind {
                Some(kind) => type_label(kind, lang),
                None => lang.t(Key::OptionAllTypes),
            };
            egui::ComboBox::from_id_salt("voucher-register")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(&mut self.kind, None, lang.t(Key::OptionAllTypes))
                        .clicked()
                    {
                        self.dirty = true;
                    }
                    for kind in VoucherType::ALL {
                        if ui
                            .selectable_value(&mut self.kind, Some(kind), type_label(kind, lang))
                            .clicked()
                        {
                            self.dirty = true;
                        }
                    }
                });
            ui.separator();
            ui.label(lang.t(Key::FieldSearch));
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text(lang.t(Key::HintSearch))
                    .desired_width(240.0),
            );
        });
        ui.add_space(6.0);

        // Filtering happens here rather than in SQL: the list on screen is already the
        // page the engine returned, and typing should not cost a query per keystroke.
        let needle = self.search.trim().to_lowercase();
        let rows = &self.rows;
        let shown: Vec<&VoucherSummary> = rows
            .iter()
            .filter(|row| matches_search(row, &needle, lang))
            .collect();
        let mut selected = self.selected;

        if rows.is_empty() {
            if self.kind.is_some() {
                ui.label(lang.t(Key::MsgNoRegister));
            } else {
                ui.label(lang.t(Key::MsgNoVouchers));
            }
        } else if shown.is_empty() {
            ui.label(lang.t(Key::MsgNoMatch));
        } else {
            let mut live_total = 0_i64;
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("voucher-list")
                        .num_columns(6)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong(lang.t(Key::ColumnDate));
                            ui.strong(lang.t(Key::ColumnVoucher));
                            ui.strong(lang.t(Key::ColumnType));
                            ui.strong(lang.t(Key::ColumnNarration));
                            ui.strong(lang.t(Key::ColumnAmount));
                            ui.strong(lang.t(Key::ColumnStatus));
                            ui.end_row();

                            for row in &shown {
                                ui.label(row.date.as_str());
                                let showing = selected == Some(row.id);
                                if ui.selectable_label(showing, row.number.as_str()).clicked() {
                                    selected = Some(row.id);
                                }
                                ui.label(type_label(row.voucher_type, lang));
                                ui.label(short(&row.narration));
                                ui.monospace(money::format_amount(row.total));
                                if row.is_cancelled() {
                                    ui.colored_label(
                                        egui::Color32::from_rgb(176, 42, 24),
                                        lang.t(Key::BadgeCancelled),
                                    );
                                } else {
                                    ui.label("");
                                }
                                ui.end_row();
                            }
                        });
                });
            for row in shown.iter().filter(|row| !row.is_cancelled()) {
                live_total += row.total;
            }
            ui.add_space(4.0);
            ui.label(format!(
                "{} {}   ({} {} / {})",
                lang.t(Key::RowLiveTotal),
                money::format_amount(live_total),
                shown.len(),
                lang.t(Key::NavVouchers),
                rows.len()
            ));
        }
        self.selected = selected;

        ui.separator();
        let chosen = self.selected.and_then(|id| {
            self.rows.iter().find(|row| row.id == id).map(|row| Chosen {
                id: row.id,
                number: row.number.clone(),
                kind: row.voucher_type,
                cancelled: row.is_cancelled(),
                reason: row.cancel_reason_text().to_string(),
            })
        });

        match chosen {
            None => {
                ui.label(lang.t(Key::MsgNoVoucherSelected));
            }
            Some(chosen) if chosen.cancelled => {
                ui.colored_label(
                    egui::Color32::from_rgb(176, 42, 24),
                    format!(
                        "{} {}: {}",
                        lang.t(Key::BadgeCancelled),
                        chosen.number,
                        chosen.reason
                    ),
                );
            }
            Some(chosen) => {
                let mut clicked = false;
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{} {}",
                        chosen.number,
                        lang.t(Key::FieldCancelReason)
                    ));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.reason)
                            .hint_text(lang.t(Key::HintCancelReason))
                            .desired_width(280.0),
                    );
                    if ui.button(lang.t(Key::ActionCancelVoucher)).clicked() {
                        clicked = true;
                    }
                    // Only the four kinds with a paper offer one: a payment voucher has no
                    // bill, and the engine would refuse it by name.
                    if has_paper(chosen.kind)
                        && ui.button(lang.t(Key::ActionPrintSelected)).clicked()
                    {
                        self.print_bill(conn, company, chosen.id, lang);
                    }
                    if has_paper(chosen.kind)
                        && ui.button(lang.t(Key::ActionPrintThermal)).clicked()
                    {
                        self.print_thermal(conn, company, chosen.id, lang);
                    }
                    if has_paper(chosen.kind) && ui.button(lang.t(Key::ActionSaveText)).clicked() {
                        self.save_text(conn, company, chosen.id, lang);
                    }
                });
                if clicked {
                    // Voiding a voucher that is already in the books takes something away, so
                    // it is the owner's to do: the engine's rule, asked here and not re-decided.
                    if role.may(Need::Cancel) {
                        cancelled_one = self.cancel(conn, chosen.id, &chosen.number, lang);
                    } else {
                        self.outcome = Some(lang.t(Key::MsgNotAllowed).to_string());
                    }
                }
            }
        }

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
        cancelled_one
    }

    /// Write the bill and hand it to the shop's browser.
    ///
    /// Nothing is drawn here: the paper is the point. The status line says where the file
    /// went, or repeats the engine's reason for refusing one -- a cancelled voucher, or a
    /// payment voucher, which has no bill to print.
    fn print_bill(&mut self, conn: &Connection, company: &Company, id: i64, lang: Lang) {
        let Some(bill) = self.bill_of(conn, company, id, lang) else {
            return;
        };
        match print::write_bill(&bill, &print::labels(lang)) {
            Ok(path) => {
                let mut line = format!("{} {}", lang.t(Key::MsgBillWritten), path.display());
                if let Err(error) = print::open_in_browser(&path) {
                    // The file is written either way: the shopkeeper can still open it.
                    line.push_str(&format!(" -- {error}"));
                }
                self.outcome = Some(line);
            }
            Err(error) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::MsgBillRefused), error));
            }
        }
    }

    /// The bill for a voucher, or the engine's reason for refusing one.
    fn bill_of(
        &mut self,
        conn: &Connection,
        company: &Company,
        id: i64,
        lang: Lang,
    ) -> Option<Bill> {
        match Bill::build(conn, company, id) {
            Ok(bill) => Some(bill),
            Err(error) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::MsgBillRefused), error));
                None
            }
        }
    }

    /// Write the 58 mm sheet and hand it to the browser, the same way the A4 sheet goes.
    fn print_thermal(&mut self, conn: &Connection, company: &Company, id: i64, lang: Lang) {
        let Some(bill) = self.bill_of(conn, company, id, lang) else {
            return;
        };
        match print::write_thermal(&bill, &print::labels(lang)) {
            Ok(path) => {
                let mut line = format!("{} {}", lang.t(Key::MsgThermalWritten), path.display());
                if let Err(error) = print::open_in_browser(&path) {
                    line.push_str(&format!(" -- {error}"));
                }
                self.outcome = Some(line);
            }
            Err(error) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::MsgBillRefused), error));
            }
        }
    }

    /// Write the plain-text copy. It is not opened: the file is for a printer, not a person.
    fn save_text(&mut self, conn: &Connection, company: &Company, id: i64, lang: Lang) {
        let Some(bill) = self.bill_of(conn, company, id, lang) else {
            return;
        };
        match print::write_text(&bill, &print::labels(lang)) {
            Ok(path) => {
                self.outcome = Some(format!(
                    "{} {}",
                    lang.t(Key::MsgTextWritten),
                    path.display()
                ));
            }
            Err(error) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::MsgBillRefused), error));
            }
        }
    }

    /// Void the voucher. The reason is required by the engine, so a blank box comes back
    /// as the engine's own words instead of a silent no-op.
    fn cancel(&mut self, conn: &Connection, id: i64, number: &str, lang: Lang) -> bool {
        match voucher::cancel(conn, id, &self.reason) {
            Ok(()) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::MsgCancelled), number));
                self.reason.clear();
                self.dirty = true;
                true
            }
            Err(error) => {
                self.outcome = Some(error.to_string());
                false
            }
        }
    }

    /// One query for the whole list, with the same filters the engine applies to reports.
    fn reload(&mut self, conn: &Connection, company: &Company) {
        let from = optional(&self.from);
        let to = optional(&self.to);
        let filter = VoucherFilter {
            kind: self.kind,
            date_from: from.as_deref(),
            date_to: to.as_deref(),
            limit: Some(PAGE),
            include_cancelled: self.include_cancelled,
        };
        match voucher::summaries(conn, company.id, &filter) {
            Ok(rows) => self.rows = rows,
            Err(error) => {
                self.rows.clear();
                self.outcome = Some(error.to_string());
            }
        }
        self.loaded_for = Some(company.id);
        self.dirty = false;
    }
}

impl Default for Vouchers {
    fn default() -> Self {
        Self::new()
    }
}

/// The four voucher kinds that have a bill. The other four money vouchers have none, and the
/// three documents have their own paper (`docs/order-scope.md`) rather than a GST bill.
fn has_paper(kind: VoucherType) -> bool {
    matches!(
        kind,
        VoucherType::Sale
            | VoucherType::Purchase
            | VoucherType::CreditNote
            | VoucherType::DebitNote
    )
}

/// The type column, in the same words as the entry tabs.
pub(crate) fn type_label(kind: VoucherType, lang: Lang) -> &'static str {
    match kind {
        VoucherType::Sale => lang.t(Key::NavSale),
        VoucherType::Purchase => lang.t(Key::NavPurchase),
        VoucherType::Receipt => lang.t(Key::NavReceipt),
        VoucherType::Payment => lang.t(Key::NavPayment),
        VoucherType::Contra => lang.t(Key::NavContra),
        VoucherType::Journal => lang.t(Key::NavJournal),
        VoucherType::CreditNote => lang.t(Key::NavCreditNote),
        VoucherType::DebitNote => lang.t(Key::NavDebitNote),
        VoucherType::PurchaseOrder => lang.t(Key::NavPurchaseOrder),
        VoucherType::SalesOrder => lang.t(Key::NavSalesOrder),
        VoucherType::DeliveryChallan => lang.t(Key::NavDeliveryChallan),
    }
}

/// A narration trimmed to fit the column, so one long note cannot push the amounts off
/// the screen.
/// A row matches when the text appears in its number, its narration or its type name.
/// An empty needle matches everything, which is the normal state of the box.
fn matches_search(row: &VoucherSummary, needle: &str, lang: Lang) -> bool {
    if needle.is_empty() {
        return true;
    }
    row.number.to_lowercase().contains(needle)
        || row.narration.to_lowercase().contains(needle)
        || type_label(row.voucher_type, lang)
            .to_lowercase()
            .contains(needle)
}

fn short(text: &str) -> String {
    let max = 42;
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(max).collect();
    clipped.push_str("...");
    clipped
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
