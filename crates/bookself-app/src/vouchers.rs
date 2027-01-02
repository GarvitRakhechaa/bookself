//! The voucher list: what is in the books, and the cancel box that voids a wrong one.
//!
//! Rows come from `voucher::summaries` — one query, no entry lines — and cancelling goes
//! through `voucher::cancel`, so the audit trail keeps a reason the engine validated.
//! The screen never edits a voucher and never deletes one: a wrong entry is voided, and
//! the reports stop counting it.

use crate::calendar;
use crate::i18n::{Key, Lang};
use crate::print;
use bookself_core::bill::Bill;
use bookself_core::bill_details::{self, BillDetails};
use bookself_core::bill_html::{Copy, Sheet};
use bookself_core::db;
use bookself_core::models::{Company, Side, VoucherSummary, VoucherType};
use bookself_core::users::{Need, Role};
use bookself_core::voucher::{self, VoucherFilter};
use bookself_core::{appdirs, chart, einvoice, ledger, money, stock};
use eframe::egui;
use rusqlite::Connection;

/// The `app_meta` key that remembers the paper the shop prints its bills on (m109).
///
/// A setting, not a voucher field: a shop buys one box of paper at a time, and every bill of
/// the day goes on the same sheet. Stored like the theme and the language, so it survives a
/// restart and belongs to the books folder rather than to the machine.
const PAPER_KEY: &str = "paper";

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

    // ---- the block across the top of the paper ----
    /// The voucher whose block is in the boxes below. `None` until one is picked, and different
    /// from `selected` only for the frame in which a new row was clicked.
    details_for: Option<i64>,
    po_no: String,
    po_date: String,
    challan_no: String,
    challan_date: String,
    transport: String,
    lr_no: String,
    lr_date: String,
    vehicle: String,
    eway: String,
    credit_days: String,
    /// The day written on the cheque leaf, when the shop dates one ahead of its voucher.
    cheque_date: String,
    /// Which of the three copies the next print is.
    copy: Copy,
    /// A4 or A5: the paper this shop prints its bills on.
    paper: Sheet,
    /// Read once from `app_meta`: until it is, `paper` is the default and not the shop's.
    paper_loaded: bool,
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
            details_for: None,
            po_no: String::new(),
            po_date: String::new(),
            challan_no: String::new(),
            challan_date: String::new(),
            transport: String::new(),
            lr_no: String::new(),
            lr_date: String::new(),
            vehicle: String::new(),
            eway: String::new(),
            credit_days: String::new(),
            cheque_date: String::new(),
            copy: Copy::Original,
            paper: Sheet::default(),
            paper_loaded: false,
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
        if !self.paper_loaded {
            // An absent or unreadable setting is A4, the paper bills were always written on.
            self.paper = db::meta_get(conn, PAPER_KEY)
                .ok()
                .flatten()
                .as_deref()
                .and_then(Sheet::from_code)
                .unwrap_or_default();
            self.paper_loaded = true;
        }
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
            if calendar::date_field(
                ui,
                "vouchers-from",
                lang,
                &mut self.from,
                "2026-04-01",
                100.0,
            )
            .changed()
            {
                self.dirty = true;
            }
            ui.label(lang.t(Key::FieldDateTo));
            if calendar::date_field(ui, "vouchers-to", lang, &mut self.to, "2027-03-31", 100.0)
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
            ui.separator();
            // The paper sits beside the list, not in Settings: the shopkeeper decides it with
            // the bills in front of them, and the next print uses it.
            ui.label(lang.t(Key::FieldPaper));
            let mut paper = self.paper;
            egui::ComboBox::from_id_salt("bill-paper")
                .selected_text(paper_label(paper, lang))
                .show_ui(ui, |ui| {
                    for sheet in Sheet::ALL {
                        ui.selectable_value(&mut paper, sheet, paper_label(sheet, lang));
                    }
                });
            if paper != self.paper {
                self.paper = paper;
                let _ = db::meta_set(conn, PAPER_KEY, paper.code());
            }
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
        // What a stack would print: the rows on screen, minus the cancelled ones and the money
        // vouchers, which have no bill. Same filter, same search, same page as the list -- a
        // shopkeeper who narrowed the list expects the paper to match what they see.
        let stack = paper_rows(&shown);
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
                                    let dark = ui.visuals().dark_mode;
                                    ui.colored_label(
                                        crate::gui::bad_colour(dark),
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

        if !stack.is_empty() {
            ui.horizontal(|ui| {
                let button = format!("{} ({})", lang.t(Key::ActionPrintAllBills), stack.len());
                if ui.button(button).clicked() {
                    self.print_stack(conn, company, &stack, lang);
                }
                ui.label(lang.t(Key::MsgPrintAllNote));
            });
        }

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
                let dark = ui.visuals().dark_mode;
                ui.colored_label(
                    crate::gui::bad_colour(dark),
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
                    if matches!(chosen.kind, VoucherType::Sale | VoucherType::CreditNote)
                        && ui.button(lang.t(Key::ActionExportEinvoice)).clicked()
                    {
                        self.export_einvoice(conn, company, chosen.id, lang);
                    }
                    if chosen.kind == VoucherType::StockJournal
                        && ui.button(lang.t(Key::ActionPrintStockJournal)).clicked()
                    {
                        self.print_stock_journal(conn, company, chosen.id, lang);
                    }
                    if matches!(chosen.kind, VoucherType::Payment | VoucherType::Receipt) {
                        ui.label(lang.t(Key::FieldChequeDate));
                        calendar::date_field(
                            ui,
                            "cheque-date",
                            lang,
                            &mut self.cheque_date,
                            "",
                            110.0,
                        );
                    }
                    if chosen.kind == VoucherType::Payment
                        && ui.button(lang.t(Key::ActionPrintCheque)).clicked()
                    {
                        self.print_cheque(conn, company, chosen.id, lang, false);
                    }
                    if chosen.kind == VoucherType::Receipt
                        && ui.button(lang.t(Key::ActionPrintDepositSlip)).clicked()
                    {
                        self.print_cheque(conn, company, chosen.id, lang, true);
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
                if has_paper(chosen.kind) {
                    self.details_ui(ui, conn, chosen.id, lang);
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
        match print::write_bill_copy_on(&bill, &print::labels(lang), self.copy, self.paper) {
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

    /// Write a stock journal's sheet and hand it to the shop's browser.
    ///
    /// The journal moves goods and no money, so its paper is the goods list alone: what
    /// came in, what went out, at the shelf's rates. A cancelled journal is refused by
    /// the engine's own words before any file is written.
    fn print_stock_journal(&mut self, conn: &Connection, company: &Company, id: i64, lang: Lang) {
        let paper = match stock::journal_paper(conn, company, id) {
            Ok(paper) => paper,
            Err(error) => {
                self.outcome = Some(format!("{} {error}", lang.t(Key::MsgBillRefused)));
                return;
            }
        };
        match print::write_stock_journal(&paper, lang) {
            Ok(path) => {
                let mut line = format!("{} {}", lang.t(Key::MsgPaperWritten), path.display());
                if let Err(error) = print::open_in_browser(&path) {
                    line.push_str(&format!(" -- {error}"));
                }
                self.outcome = Some(line);
            }
            Err(error) => {
                self.outcome = Some(format!("{} {error}", lang.t(Key::MsgBillRefused)));
            }
        }
    }

    /// Write the cheque leaf or the deposit slip for a money voucher, and hand it to the
    /// shop's browser.
    ///
    /// A payment prints its cheque, a receipt its deposit slip: the paper is built from
    /// the voucher itself, so the amount and the party cannot disagree with the books. The
    /// bank leg is found by the ledger's own `is_bank` mark (or the Bank Accounts group),
    /// and a voucher that moved no bank money -- a cash payment -- is refused in plain
    /// words rather than printed with a guessed account.
    fn print_cheque(
        &mut self,
        conn: &Connection,
        company: &Company,
        id: i64,
        lang: Lang,
        deposit: bool,
    ) {
        let voucher = match voucher::get(conn, id) {
            Ok(voucher) => voucher,
            Err(error) => {
                self.outcome = Some(format!("{} {error}", lang.t(Key::MsgBillRefused)));
                return;
            }
        };
        if voucher.is_cancelled() {
            self.outcome = Some(format!(
                "{} {}: {}",
                lang.t(Key::MsgBillRefused),
                voucher.number,
                lang.t(Key::BadgeCancelled)
            ));
            return;
        }
        let bank_side = if deposit { Side::Debit } else { Side::Credit };
        let mut account_name: Option<String> = None;
        for entry in voucher.entries.iter().filter(|e| e.side == bank_side) {
            if let Ok(found) = ledger::get_by_id(conn, entry.ledger_id) {
                if found.is_bank || found.group_name == chart::GROUP_BANK {
                    account_name = Some(found.name);
                    break;
                }
            }
        }
        let Some(account_name) = account_name else {
            self.outcome = Some(format!(
                "{} this voucher moved no bank money",
                lang.t(Key::MsgBillRefused)
            ));
            return;
        };
        let paper =
            print::cheque_paper(&voucher, company, &account_name, deposit, &self.cheque_date);
        match print::write_cheque(&paper, lang) {
            Ok(path) => {
                let mut line = format!("{} {}", lang.t(Key::MsgPaperWritten), path.display());
                if let Err(error) = print::open_in_browser(&path) {
                    line.push_str(&format!(" -- {error}"));
                }
                self.outcome = Some(line);
            }
            Err(error) => {
                self.outcome = Some(format!("{} {error}", lang.t(Key::MsgBillRefused)));
            }
        }
    }

    /// Write every bill on screen as one file and hand it to the browser (m109).
    ///
    /// One file, one bill to a page. A shop that closed the day with eight bills presses one
    /// button instead of eight, and the name of the file says which days are inside it, so the
    /// stack can be found again tomorrow. The engine still builds each bill on its own: a
    /// cancelled voucher or a money voucher cannot slip into a stack that the single print
    /// would have refused.
    fn print_stack(
        &mut self,
        conn: &Connection,
        company: &Company,
        stack: &[(i64, VoucherType)],
        lang: Lang,
    ) {
        let mut bills = Vec::with_capacity(stack.len());
        for (id, _) in stack {
            match self.bill_of(conn, company, *id, lang) {
                Some(bill) => bills.push(bill),
                // `bill_of` has already said why in the status line.
                None => return,
            }
        }
        // The range the file is named after is the range of bills inside it, not the range in
        // the date boxes: a whole-year list that holds one day's bills is one day's paper.
        let from = bills
            .iter()
            .map(|bill| bill.date.as_str())
            .min()
            .unwrap_or("");
        let to = bills
            .iter()
            .map(|bill| bill.date.as_str())
            .max()
            .unwrap_or("");
        match print::write_stack(&bills, &print::labels(lang), self.paper, from, to) {
            Ok(path) => {
                let mut line = format!(
                    "{} {} ({})",
                    lang.t(Key::MsgPrintAllWritten),
                    path.display(),
                    bills.len()
                );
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

    /// The block a tax invoice carries, and which copy to print.
    ///
    /// None of it moves a rupee, so it is written by its own door (`bill_details::save`) and
    /// not by the voucher: the reports never see it, the paper always does. It sits folded
    /// away under the print buttons, because a shop that does not bill a company should never
    /// have to look at it.
    fn details_ui(&mut self, ui: &mut egui::Ui, conn: &Connection, id: i64, lang: Lang) {
        if self.details_for != Some(id) {
            self.load_details(conn, id);
        }
        let mut save = false;
        ui.collapsing(lang.t(Key::HeadingBillDetails), |ui| {
            ui.label(lang.t(Key::MsgBillDetailsNote));
            ui.add_space(4.0);
            egui::Grid::new("voucher-bill-details")
                .num_columns(4)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    ui.label(lang.t(Key::BillPoNo));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.po_no)
                            .hint_text(lang.t(Key::BillPoNo))
                            .desired_width(150.0),
                    );
                    ui.label(lang.t(Key::BillPoDate));
                    // Every typed date in this window has the grid beside it.
                    calendar::date_field(ui, "bill-po-date", lang, &mut self.po_date, "", 110.0);
                    ui.end_row();

                    ui.label(lang.t(Key::BillChallanNo));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.challan_no)
                            .hint_text(lang.t(Key::BillChallanNo))
                            .desired_width(150.0),
                    );
                    ui.label(lang.t(Key::BillChallanDate));
                    calendar::date_field(
                        ui,
                        "bill-challan-date",
                        lang,
                        &mut self.challan_date,
                        "",
                        110.0,
                    );
                    ui.end_row();

                    ui.label(lang.t(Key::BillTransport));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.transport)
                            .hint_text(lang.t(Key::BillTransport))
                            .desired_width(150.0),
                    );
                    ui.label(lang.t(Key::BillVehicle));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.vehicle)
                            .hint_text(lang.t(Key::BillVehicle))
                            .desired_width(110.0),
                    );
                    ui.end_row();

                    ui.label(lang.t(Key::BillLrNo));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.lr_no)
                            .hint_text(lang.t(Key::BillLrNo))
                            .desired_width(150.0),
                    );
                    ui.label(lang.t(Key::BillLrDate));
                    calendar::date_field(ui, "bill-lr-date", lang, &mut self.lr_date, "", 110.0);
                    ui.end_row();

                    ui.label(lang.t(Key::BillEway));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.eway)
                            .hint_text(lang.t(Key::BillEway))
                            .desired_width(150.0),
                    );
                    ui.label(lang.t(Key::FieldCreditDays));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.credit_days)
                            .hint_text(lang.t(Key::HintCreditDays))
                            .desired_width(110.0),
                    );
                    ui.end_row();
                });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(lang.t(Key::ActionSaveBillDetails)).clicked() {
                    save = true;
                }
                ui.separator();
                ui.label(lang.t(Key::FieldCopy));
                egui::ComboBox::from_id_salt("bill-copy")
                    .selected_text(self.copy.label(&print::labels(lang)))
                    .show_ui(ui, |ui| {
                        for one in Copy::ALL {
                            ui.selectable_value(
                                &mut self.copy,
                                one,
                                one.label(&print::labels(lang)),
                            );
                        }
                    });
            });
        });
        if save {
            self.save_details(conn, id, lang);
        }
    }

    /// Fill the boxes from what the books hold for this voucher.
    fn load_details(&mut self, conn: &Connection, id: i64) {
        self.details_for = Some(id);
        let details = bill_details::get(conn, id)
            .ok()
            .flatten()
            .unwrap_or_default();
        self.po_no = details.po_no.unwrap_or_default();
        self.po_date = details.po_date.unwrap_or_default();
        self.challan_no = details.challan_no.unwrap_or_default();
        self.challan_date = details.challan_date.unwrap_or_default();
        self.transport = details.transport.unwrap_or_default();
        self.lr_no = details.lr_no.unwrap_or_default();
        self.lr_date = details.lr_date.unwrap_or_default();
        self.vehicle = details.vehicle.unwrap_or_default();
        self.eway = details.eway_bill.unwrap_or_default();
        self.credit_days = match details.payment_days {
            Some(days) => days.to_string(),
            None => String::new(),
        };
    }

    /// Write the block for the voucher in the boxes.
    ///
    /// A credit-days box with a word in it is refused here, in the window's own words, because
    /// the engine would only be able to say "invalid digit found in string" -- and a date that
    /// is not a date is refused by the engine, which is where a challan date is checked.
    fn save_details(&mut self, conn: &Connection, id: i64, lang: Lang) {
        let credit_days = match self.credit_days.trim() {
            "" => None,
            text => match text.parse::<i64>() {
                Ok(days) => Some(days),
                Err(_) => {
                    self.outcome = Some(format!(
                        "{}: {}",
                        lang.t(Key::FieldCreditDays),
                        lang.t(Key::HintCreditDays)
                    ));
                    return;
                }
            },
        };
        let details = BillDetails {
            po_no: given(&self.po_no),
            po_date: given(&self.po_date),
            challan_no: given(&self.challan_no),
            challan_date: given(&self.challan_date),
            transport: given(&self.transport),
            lr_no: given(&self.lr_no),
            lr_date: given(&self.lr_date),
            vehicle: given(&self.vehicle),
            eway_bill: given(&self.eway),
            payment_days: credit_days,
        };
        match bill_details::save(conn, id, &details) {
            Ok(()) => {
                self.outcome = Some(lang.t(Key::MsgBillDetailsSaved).to_string());
                self.load_details(conn, id);
            }
            Err(error) => self.outcome = Some(error.to_string()),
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

    /// Write the selected outward bill as NIC e-invoice JSON. This is an offline file
    /// export, not a portal login: the engine refuses B2C and incomplete bills here,
    /// before anything is written.
    fn export_einvoice(&mut self, conn: &Connection, company: &Company, id: i64, lang: Lang) {
        let Some(bill) = self.bill_of(conn, company, id, lang) else {
            return;
        };
        let folder = appdirs::exports_dir().join("einvoices");
        match einvoice::write_json(&folder, &bill) {
            Ok(path) => {
                self.outcome = Some(format!(
                    "{} {}",
                    lang.t(Key::MsgEinvoiceWritten),
                    path.display()
                ));
            }
            Err(error) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::MsgEinvoiceRefused), error));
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

/// Box text as the block wants it: the words, or nothing when the box is empty.
///
/// An empty box is not an empty string on the paper -- it is a dash, which is what the engine
/// stores (`bill_details::save` trims, and a blank becomes no row at all).
fn given(text: &str) -> Option<String> {
    let clean = text.trim();
    if clean.is_empty() {
        None
    } else {
        Some(clean.to_string())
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

/// Which of the rows on screen a stack would print, in the order the list shows them.
///
/// A cancelled voucher is out of the books and a money voucher never had a bill, so neither can
/// reach the paper: the stack is the single print, repeated, and the single print refuses both.
fn paper_rows(rows: &[&VoucherSummary]) -> Vec<(i64, VoucherType)> {
    rows.iter()
        .filter(|row| !row.is_cancelled() && has_paper(row.voucher_type))
        .map(|row| (row.id, row.voucher_type))
        .collect()
}

/// What a paper is called in the picker: "A4", "A5".
fn paper_label(sheet: Sheet, lang: Lang) -> &'static str {
    match sheet {
        Sheet::A4 => lang.t(Key::PaperA4),
        Sheet::A5 => lang.t(Key::PaperA5),
    }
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
        VoucherType::StockJournal => lang.t(Key::NavStockJournal),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_paper_picker_speaks_both_languages() {
        for lang in Lang::ALL {
            let a4 = paper_label(Sheet::A4, *lang);
            let a5 = paper_label(Sheet::A5, *lang);
            assert!(!a4.trim().is_empty(), "A4 has no name in {lang:?}");
            assert!(!a5.trim().is_empty(), "A5 has no name in {lang:?}");
            assert_ne!(a4, a5, "two papers must not read the same in {lang:?}");
        }
        // The code the books keep is the one `Sheet::from_code` reads back.
        assert_eq!(Sheet::from_code(Sheet::A5.code()), Some(Sheet::A5));
        assert_eq!(PAPER_KEY, "paper", "the key other books already hold");
    }

    fn summary(kind: VoucherType, cancelled: bool) -> VoucherSummary {
        VoucherSummary {
            id: 1,
            voucher_type: kind,
            number: "SAL-0001".to_string(),
            date: "2026-04-01".to_string(),
            narration: String::new(),
            total: 10_000,
            cancelled_at: if cancelled {
                Some("2026-04-02T10:00:00".to_string())
            } else {
                None
            },
            cancel_reason: if cancelled {
                Some("wrong rate".to_string())
            } else {
                None
            },
        }
    }

    #[test]
    fn the_paper_never_carries_a_cancelled_bill_or_a_money_voucher() {
        let sale = summary(VoucherType::Sale, false);
        let cancelled = summary(VoucherType::Sale, true);
        let receipt = summary(VoucherType::Receipt, false);
        let purchase = summary(VoucherType::Purchase, false);
        let rows = vec![&sale, &cancelled, &receipt, &purchase];

        let stack = paper_rows(&rows);
        assert_eq!(
            stack.len(),
            2,
            "one sale and one purchase print; the cancelled sale and the receipt do not"
        );
        assert_eq!(stack[0].1, VoucherType::Sale);
        assert_eq!(stack[1].1, VoucherType::Purchase);
        assert!(paper_rows(&[]).is_empty(), "an empty list prints nothing");
    }
}
