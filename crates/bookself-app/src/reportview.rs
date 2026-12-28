//! The reports screen: pick a report, read it, write it to a file.
//!
//! Every figure comes from `export::build` — the same call the terminal preview and the
//! CSV use — and each section shows its amount the way the CSV writes it, so a number
//! read on screen and the same number in the file cannot disagree. Exporting writes the
//! bytes `Report::to_csv` / `Report::to_json` produced: the engine owns the format, the
//! window only owns the folder.

use crate::i18n::{Key, Lang};
use crate::vouchers::type_label;
use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::models::{Company, LedgerBalance};
use bookself_core::reports::{
    BalanceSheet, CashFlow, FundsFlow, GstSummary, ItemLedger, LedgerStatement, ProfitAndLoss,
    RatioUnit, Ratios, StockSummary, TrialBalance,
};
use bookself_core::{appdirs, dates, items, ledger, money};
use eframe::egui;
use rusqlite::Connection;

pub struct ReportView {
    kind: ReportKind,
    from: String,
    to: String,
    ledger: String,
    /// Only the item ledger uses this.
    item: String,
    /// Only offer cash and bank ledgers: that is the Cash / Bank Book.
    cash_only: bool,
    report: Option<Report>,
    /// The last thing that happened: a written file, or the engine's complaint.
    outcome: Option<String>,
    loaded_for: Option<i64>,
    dirty: bool,
}

impl ReportView {
    pub fn new() -> Self {
        Self {
            kind: ReportKind::TrialBalance,
            from: String::new(),
            to: String::new(),
            ledger: String::new(),
            item: String::new(),
            cash_only: false,
            report: None,
            outcome: None,
            loaded_for: None,
            dirty: true,
        }
    }

    /// Draw the screen. Reports only read, so there is nothing for the caller to reload.
    pub fn ui(&mut self, ui: &mut egui::Ui, conn: &Connection, company: &Company, lang: Lang) {
        if self.loaded_for != Some(company.id) {
            self.loaded_for = Some(company.id);
            self.ledger.clear();
            self.item.clear();
            self.report = None;
            self.outcome = None;
            self.dirty = true;
        }
        // A blank range means "the year so far", which is what someone opening the
        // reports tab almost always wants: the financial year start to today.
        if self.from.trim().is_empty() {
            self.from = company.fiscal_year_start.clone();
        }
        if self.to.trim().is_empty() {
            self.to = dates::today();
        }

        let mut run = false;
        let mut export_csv = false;
        let mut export_json = false;

        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::NavReports));
            ui.separator();
            let mut chosen = self.kind;
            egui::ComboBox::from_id_salt("report-picker")
                .selected_text(lang.report(self.kind.name()))
                .show_ui(ui, |ui| {
                    for kind in ReportKind::ALL {
                        ui.selectable_value(&mut chosen, kind, lang.report(kind.name()));
                    }
                });
            if chosen != self.kind {
                self.kind = chosen;
                self.dirty = true;
            }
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
            if ui.button(lang.t(Key::ActionRun)).clicked() {
                run = true;
            }
        });

        if self.kind == ReportKind::LedgerStatement {
            let choices = self.ledger_choices(conn, company);
            ui.horizontal(|ui| {
                ui.label(lang.t(Key::FieldLedger));
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.ledger)
                            .hint_text(lang.t(Key::HintLedgerName))
                            .desired_width(240.0),
                    )
                    .changed()
                {
                    self.dirty = true;
                }
                egui::ComboBox::from_id_salt("report-ledger")
                    .selected_text(lang.t(Key::ActionChoose))
                    .show_ui(ui, |ui| {
                        for name in &choices {
                            if ui
                                .selectable_value(&mut self.ledger, name.clone(), name.as_str())
                                .clicked()
                            {
                                self.dirty = true;
                            }
                        }
                    });
                if ui
                    .checkbox(&mut self.cash_only, lang.t(Key::FieldCashBank))
                    .changed()
                {
                    self.dirty = true;
                }
            });
        }

        if self.kind == ReportKind::ItemLedger {
            let choices = self.item_choices(conn, company);
            ui.horizontal(|ui| {
                ui.label(lang.t(Key::FieldItem));
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.item)
                            .hint_text(lang.t(Key::HintItemName))
                            .desired_width(240.0),
                    )
                    .changed()
                {
                    self.dirty = true;
                }
                egui::ComboBox::from_id_salt("report-item")
                    .selected_text(lang.t(Key::ActionChoose))
                    .show_ui(ui, |ui| {
                        for name in &choices {
                            if ui
                                .selectable_value(&mut self.item, name.clone(), name.as_str())
                                .clicked()
                            {
                                self.dirty = true;
                            }
                        }
                    });
            });
        }

        if self.dirty || run {
            self.rebuild(conn, company);
        }

        ui.horizontal(|ui| {
            if ui.button(lang.t(Key::ActionExportCsv)).clicked() {
                export_csv = true;
            }
            if ui.button(lang.t(Key::ActionExportJson)).clicked() {
                export_json = true;
            }
        });
        if export_csv {
            self.save("csv", lang);
        }
        if export_json {
            self.save("json", lang);
        }

        ui.separator();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.report.as_ref() {
                Some(report) => body(ui, report, lang),
                None => {
                    ui.label(lang.t(Key::MsgNoRows));
                }
            });

        // At the foot, where a printed statement says it: every figure on every report is
        // in rupees, and a voucher written in another currency says so in its own column,
        // beside the rupees it became (docs/forex-scope.md, F2).
        ui.add_space(2.0);
        ui.weak(lang.t(Key::MsgAllAmountsInr));

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
    }

    /// Ask the engine for the report the picker names.
    fn rebuild(&mut self, conn: &Connection, company: &Company) {
        let from = optional(&self.from);
        let to = optional(&self.to);
        let ledger = optional(&self.ledger);
        let item = optional(&self.item);
        let request = ReportRequest {
            kind: self.kind,
            date_from: from.as_deref(),
            date_to: to.as_deref(),
            ledger: ledger.as_deref(),
            item: item.as_deref(),
        };
        match export::build(conn, company, &request) {
            Ok(report) => self.report = Some(report),
            Err(error) => {
                self.report = None;
                self.outcome = Some(error.to_string());
            }
        }
        self.dirty = false;
    }

    /// Write the report as `csv` or `json` into the exports folder beside the books.
    fn save(&mut self, extension: &str, lang: Lang) {
        let Some(report) = self.report.as_ref() else {
            self.outcome = Some(lang.t(Key::MsgRunFirst).to_string());
            return;
        };
        let body = if extension == "csv" {
            report.to_csv()
        } else {
            match report.to_json() {
                Ok(text) => text,
                Err(error) => {
                    self.outcome = Some(error.to_string());
                    return;
                }
            }
        };
        let folder = appdirs::exports_dir();
        if let Err(error) = std::fs::create_dir_all(&folder) {
            self.outcome = Some(error.to_string());
            return;
        }
        let path = folder.join(report.file_name(&dates::today(), extension));
        match std::fs::write(&path, body) {
            Ok(()) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::MsgExported), path.display()))
            }
            Err(error) => self.outcome = Some(error.to_string()),
        }
    }

    /// Every item still on the picker, for the item ledger's choose button.
    fn item_choices(&self, conn: &Connection, company: &Company) -> Vec<String> {
        items::list(conn, company.id, true)
            .map(|list| list.into_iter().map(|item| item.name).collect())
            .unwrap_or_default()
    }

    /// Every ledger, or only the cash and bank ones when the box is ticked. This picker
    /// is Tally's "Cash / Bank Book": choose the account, read its statement.
    fn ledger_choices(&self, conn: &Connection, company: &Company) -> Vec<String> {
        let cash_only = self.cash_only;
        ledger::list(conn, company.id, None)
            .map(|list| {
                list.into_iter()
                    .filter(|ledger| !cash_only || crate::books::is_cash_or_bank(ledger))
                    .map(|ledger| ledger.name)
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Default for ReportView {
    fn default() -> Self {
        Self::new()
    }
}

fn body(ui: &mut egui::Ui, report: &Report, lang: Lang) {
    match report {
        Report::TrialBalance(trial_balance) => trial_balance_table(ui, trial_balance, lang),
        Report::DayBook(vouchers) => day_book_table(ui, vouchers, lang),
        Report::LedgerStatement(statement) => statement_table(ui, statement, lang),
        Report::ProfitAndLoss(pnl) => pnl_table(ui, pnl, lang),
        Report::BalanceSheet(sheet) => balance_sheet_table(ui, sheet, lang),
        Report::GstSummary(gst) => gst_table(ui, gst, lang),
        Report::Ratios(ratios) => ratios_table(ui, ratios, lang),
        Report::CashFlow(flow) => cash_flow_table(ui, flow, lang),
        Report::FundsFlow(flow) => funds_flow_table(ui, flow, lang),
        Report::StockSummary(summary) => stock_summary_table(ui, summary, lang),
        Report::ItemLedger(ledger) => item_ledger_table(ui, ledger, lang),
    }
}

/// The shelf in one page: what each item's closing quantity is, at what rate, worth how
/// much -- and the same total the CSV writes.
fn stock_summary_table(ui: &mut egui::Ui, summary: &StockSummary, lang: Lang) {
    if summary.is_empty() {
        ui.label(lang.t(Key::NoItemYet));
        return;
    }
    egui::Grid::new("report-stock")
        .num_columns(6)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnItem));
            ui.strong(lang.t(Key::ColumnUnit));
            ui.strong(lang.t(Key::ColumnHsn));
            ui.strong(lang.t(Key::ColumnClosing));
            ui.strong(lang.t(Key::ColumnRate));
            ui.strong(lang.t(Key::ColumnValue));
            ui.end_row();

            for row in &summary.rows {
                ui.label(row.item.as_str());
                ui.label(row.unit.as_str());
                ui.label(row.hsn.as_deref().unwrap_or("-"));
                ui.monospace(items::quantity_text(row.closing_qty));
                ui.monospace(money::format_amount(row.average_rate));
                ui.monospace(money::format_amount(row.value));
                ui.end_row();
            }
        });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.strong(lang.t(Key::RowTotalValue));
        ui.monospace(money::format_amount(summary.total_value));
        if summary.short_items > 0 {
            ui.label(lang.short_items(summary.short_items));
        }
    });
}

/// One item's statement: the opening line, every move with the balance beside it, and the
/// closing line -- the same sheet the CSV writes.
fn item_ledger_table(ui: &mut egui::Ui, ledger: &ItemLedger, lang: Lang) {
    let period = format!(
        "{}  ..  {}",
        ledger.period_start.as_deref().unwrap_or("-"),
        ledger.period_end.as_deref().unwrap_or("-")
    );
    ui.label(period);
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label(lang.t(Key::ColumnItem));
        ui.strong(ledger.item.as_str());
        ui.monospace(format!(
            "{} {}",
            lang.t(Key::ColumnOpening),
            items::quantity_text(ledger.opening_qty)
        ));
        ui.monospace(money::format_amount(ledger.opening_value));
    });

    egui::Grid::new("report-item-ledger")
        .num_columns(8)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnDate));
            ui.strong(lang.t(Key::ColumnVoucher));
            ui.strong(lang.t(Key::ColumnType));
            ui.strong(lang.t(Key::ColumnQty));
            ui.strong(lang.t(Key::ColumnRate));
            ui.strong(lang.t(Key::ColumnAmount));
            ui.strong(lang.t(Key::ColumnBalance));
            ui.strong(lang.t(Key::ColumnValue));
            ui.end_row();

            for movement in &ledger.rows {
                ui.label(movement.date.as_str());
                ui.label(movement.number.as_str());
                let kind = bookself_core::models::VoucherType::parse(&movement.voucher_type)
                    .unwrap_or(bookself_core::models::VoucherType::Journal);
                ui.label(type_label(kind, lang));
                ui.monospace(items::quantity_text(movement.quantity));
                ui.monospace(money::format_amount(movement.rate));
                ui.monospace(money::format_amount(movement.amount));
                ui.monospace(items::quantity_text(movement.balance_qty));
                ui.monospace(money::format_amount(movement.balance_value));
                ui.end_row();
            }
        });

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.strong(lang.t(Key::ColumnClosing));
        ui.monospace(items::quantity_text(ledger.closing_qty));
        ui.monospace(money::format_amount(ledger.closing_value));
    });
}

/// The six ratios, each with the two figures behind it so nobody has to trust a
/// percentage they cannot check. A ratio with no divisor shows a dash, not a zero.
/// The statement as an accountant reads it: two columns, one for what brought funds in
/// and one for what took them out, around the working capital they explain.
fn funds_flow_table(ui: &mut egui::Ui, flow: &FundsFlow, lang: Lang) {
    ui.label(format!("{}  ..  {}", flow.period_start, flow.period_end));
    ui.add_space(4.0);
    total(ui, lang.t(Key::FundsOpening), flow.opening_working_capital);

    ui.strong(lang.t(Key::FundsSources));
    egui::Grid::new("report-funds-sources")
        .num_columns(3)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.label(lang.t(Key::FundsProfit));
            ui.label("");
            ui.monospace(money::format_amount(flow.profit));
            ui.end_row();
            for item in &flow.sources {
                ui.label(item.ledger.as_str());
                ui.label(item.group.as_str());
                ui.monospace(money::format_amount(item.amount));
                ui.end_row();
            }
        });
    total(ui, lang.t(Key::FundsTotalSources), flow.total_sources);
    ui.add_space(4.0);

    ui.strong(lang.t(Key::FundsApplications));
    if flow.applications.is_empty() {
        ui.label(lang.t(Key::MsgNoRows));
    } else {
        egui::Grid::new("report-funds-applications")
            .num_columns(3)
            .striped(true)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for item in &flow.applications {
                    ui.label(item.ledger.as_str());
                    ui.label(item.group.as_str());
                    ui.monospace(money::format_amount(item.amount));
                    ui.end_row();
                }
            });
    }
    total(
        ui,
        lang.t(Key::FundsTotalApplications),
        flow.total_applications,
    );
    ui.add_space(4.0);

    total(ui, lang.t(Key::FundsNetChange), flow.net_change);
    ui.strong(format!(
        "{}  {}",
        lang.t(Key::FundsClosing),
        money::format_amount(flow.closing_working_capital)
    ));
}

/// The statement as an accountant reads it: where the cash started, what each section
/// moved, and where it ended. The lines inside a section are the vouchers' other sides,
/// so every rupee on screen can be traced back to a voucher.
fn cash_flow_table(ui: &mut egui::Ui, flow: &CashFlow, lang: Lang) {
    ui.label(format!("{}  ..  {}", flow.period_start, flow.period_end));
    ui.add_space(4.0);
    total(ui, lang.t(Key::CashOpening), flow.opening);
    for section in &flow.sections {
        ui.strong(lang.cash_class(section.class.name()));
        if section.items.is_empty() {
            ui.label(lang.t(Key::MsgNoRows));
        } else {
            egui::Grid::new(format!("report-cash-{}", section.class.name()))
                .num_columns(3)
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for item in &section.items {
                        ui.label(item.ledger.as_str());
                        ui.label(item.group.as_str());
                        ui.monospace(money::format_amount(item.amount));
                        ui.end_row();
                    }
                });
        }
        total(ui, lang.t(Key::CashTotal), section.total);
        ui.add_space(4.0);
    }
    total(ui, lang.t(Key::CashNetChange), flow.net_change);
    ui.strong(format!(
        "{}  {}",
        lang.t(Key::CashClosing),
        money::format_amount(flow.closing)
    ));
}

fn ratios_table(ui: &mut egui::Ui, ratios: &Ratios, lang: Lang) {
    if ratios.items.is_empty() {
        empty(ui, lang);
        return;
    }
    egui::Grid::new("report-ratios")
        .num_columns(3)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnRatio));
            ui.strong(lang.t(Key::ColumnValue));
            ui.strong(lang.t(Key::ColumnFigures));
            ui.end_row();

            for item in &ratios.items {
                ui.label(lang.ratio(item.key.name()));
                ui.monospace(match (item.unit, item.value) {
                    (_, None) => "-".to_string(),
                    (RatioUnit::Days, Some(days)) => format!("{days}"),
                    (RatioUnit::Percent, Some(bp)) => format!("{}%", money::format_plain(bp)),
                    (RatioUnit::Times, Some(hundredths)) => {
                        format!("{}x", money::format_plain(hundredths))
                    }
                });
                ui.label(format!(
                    "{} / {}",
                    money::format_amount(item.numerator.abs()),
                    money::format_amount(item.denominator.abs())
                ));
                ui.end_row();
            }
        });
}

fn trial_balance_table(ui: &mut egui::Ui, trial_balance: &TrialBalance, lang: Lang) {
    if trial_balance.rows.is_empty() {
        empty(ui, lang);
        return;
    }
    egui::Grid::new("report-trial-balance")
        .num_columns(5)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnLedger));
            ui.strong(lang.t(Key::ColumnGroup));
            ui.strong(lang.t(Key::ColumnNature));
            ui.strong(lang.t(Key::ColumnDebit));
            ui.strong(lang.t(Key::ColumnCredit));
            ui.end_row();

            for row in &trial_balance.rows {
                ui.label(row.name.as_str());
                ui.label(row.group_name.as_str());
                ui.label(row.nature.as_str());
                ui.monospace(money::format_amount(row.debit_balance()));
                ui.monospace(money::format_amount(row.credit_balance()));
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowTotal));
            ui.label("");
            ui.label("");
            ui.monospace(money::format_amount(trial_balance.total_debit));
            ui.monospace(money::format_amount(trial_balance.total_credit));
            ui.end_row();
        });

    if !trial_balance.balanced() {
        verdict(ui, false, lang.t(Key::MsgOutOfBalance).to_string());
    }
}

fn day_book_table(ui: &mut egui::Ui, vouchers: &[bookself_core::Voucher], lang: Lang) {
    if vouchers.is_empty() {
        empty(ui, lang);
        return;
    }
    egui::Grid::new("report-day-book")
        .num_columns(6)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnDate));
            ui.strong(lang.t(Key::ColumnVoucher));
            ui.strong(lang.t(Key::ColumnType));
            ui.strong(lang.t(Key::ColumnNarration));
            ui.strong(lang.t(Key::ColumnAmount));
            ui.strong(lang.t(Key::ColumnCurrency));
            ui.end_row();

            for voucher in vouchers {
                ui.label(voucher.date.as_str());
                ui.label(voucher.number.as_str());
                ui.label(type_label(voucher.voucher_type, lang));
                ui.label(voucher.narration.as_str());
                ui.monospace(money::format_amount(voucher.total()));
                // A bill written in another currency says which and at what rate; the amount
                // beside it is the rupees it posted. A rupee voucher leaves the cell empty.
                ui.label(
                    bookself_core::fx::stamp(voucher.currency.as_deref(), voucher.fx_rate_micro)
                        .unwrap_or_default(),
                );
                ui.end_row();
            }
        });
}

fn statement_table(ui: &mut egui::Ui, statement: &LedgerStatement, lang: Lang) {
    ui.strong(statement.ledger_name.as_str());
    ui.horizontal(|ui| {
        if let Some(start) = statement.period_start.as_deref() {
            ui.label(start);
            ui.label("..");
        }
        if let Some(end) = statement.period_end.as_deref() {
            ui.label(end);
        }
    });
    ui.add_space(4.0);

    egui::Grid::new("report-statement")
        .num_columns(7)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::RowOpening));
            ui.label("");
            ui.label("");
            ui.label("");
            ui.label("");
            ui.label("");
            ui.monospace(money::format_amount(statement.opening));
            ui.end_row();

            for row in &statement.rows {
                ui.label(row.date.as_str());
                ui.label(row.number.as_str());
                ui.label(row.particulars.as_str());
                // Which currency the voucher was written in, beside the rupees it became.
                ui.label(row.currency.as_str());
                ui.monospace(money::format_amount(row.debit));
                ui.monospace(money::format_amount(row.credit));
                ui.monospace(money::format_amount(row.running));
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowClosing));
            ui.label("");
            ui.label("");
            ui.label("");
            ui.label("");
            ui.label("");
            ui.strong(money::format_amount(statement.closing));
            ui.end_row();
        });
}

fn pnl_table(ui: &mut egui::Ui, pnl: &ProfitAndLoss, lang: Lang) {
    ui.label(format!("{}  ..  {}", pnl.period_start, pnl.period_end));
    ui.add_space(4.0);
    section(
        ui,
        "report-pnl-income",
        lang.t(Key::SectionIncome),
        &pnl.income,
        Amount::CreditMovement,
        lang,
    );
    total(ui, lang.t(Key::RowTotalIncome), pnl.total_income);
    section(
        ui,
        "report-pnl-expense",
        lang.t(Key::SectionExpense),
        &pnl.expense,
        Amount::DebitMovement,
        lang,
    );
    total(ui, lang.t(Key::RowTotalExpense), pnl.total_expense);
    ui.add_space(4.0);
    if pnl.profit() >= 0 {
        ui.strong(format!(
            "{} {}",
            lang.t(Key::RowNetProfit),
            money::format_amount(pnl.profit())
        ));
    } else {
        ui.strong(format!(
            "{} {}",
            lang.t(Key::RowNetLoss),
            money::format_amount(-pnl.profit())
        ));
    }
}

fn balance_sheet_table(ui: &mut egui::Ui, sheet: &BalanceSheet, lang: Lang) {
    ui.label(format!("{} {}", lang.t(Key::ColumnDate), sheet.as_of));
    ui.add_space(4.0);
    section(
        ui,
        "report-bs-assets",
        lang.t(Key::SectionAssets),
        &sheet.assets,
        Amount::Net,
        lang,
    );
    total(ui, lang.t(Key::RowTotalAssets), sheet.total_assets);
    section(
        ui,
        "report-bs-liabilities",
        lang.t(Key::SectionLiabilities),
        &sheet.liabilities,
        Amount::CreditNet,
        lang,
    );
    total(
        ui,
        lang.t(Key::RowTotalLiabilities),
        sheet.total_liabilities_with_profit(),
    );
    ui.add_space(4.0);
    if sheet.balanced() {
        verdict(ui, true, lang.t(Key::MsgInBalance).to_string());
    } else {
        verdict(ui, false, lang.t(Key::MsgOutOfBalance).to_string());
    }
}

fn gst_table(ui: &mut egui::Ui, gst: &GstSummary, lang: Lang) {
    ui.label(format!("{}  ..  {}", gst.period_start, gst.period_end));
    ui.add_space(4.0);
    section(
        ui,
        "report-gst-output",
        lang.t(Key::SectionOutput),
        &gst.output,
        Amount::CreditNet,
        lang,
    );
    total(ui, lang.t(Key::RowTotalOutput), gst.total_output);
    section(
        ui,
        "report-gst-input",
        lang.t(Key::SectionInput),
        &gst.input,
        Amount::Net,
        lang,
    );
    total(ui, lang.t(Key::RowTotalInput), gst.total_input);
    ui.add_space(4.0);
    if gst.net_payable() >= 0 {
        ui.strong(format!(
            "{} {}",
            lang.t(Key::RowNetPayable),
            money::format_amount(gst.net_payable())
        ));
    } else {
        ui.strong(format!(
            "{} {}",
            lang.t(Key::RowCreditCarriedForward),
            money::format_amount(-gst.net_payable())
        ));
    }
}

/// Which figure a section presents, matching what the CSV writes for the same row.
#[derive(Clone, Copy)]
enum Amount {
    /// Income: credits minus debits.
    CreditMovement,
    /// Expense: debits minus credits.
    DebitMovement,
    /// Assets and input tax: the closing balance as it stands.
    Net,
    /// Liabilities and output tax: the balance read the other way round.
    CreditNet,
}

impl Amount {
    fn of(self, row: &LedgerBalance) -> i64 {
        match self {
            Self::CreditMovement => row.credit_movement(),
            Self::DebitMovement => row.debit_movement(),
            Self::Net => row.net(),
            Self::CreditNet => -row.net(),
        }
    }
}

/// A titled list of ledger balances.
fn section(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    rows: &[LedgerBalance],
    amount: Amount,
    lang: Lang,
) {
    ui.strong(title);
    if rows.is_empty() {
        ui.label(lang.t(Key::MsgNoRows));
        return;
    }
    egui::Grid::new(id)
        .num_columns(3)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for row in rows {
                ui.label(row.name.as_str());
                ui.label(row.group_name.as_str());
                ui.monospace(money::format_amount(amount.of(row)));
                ui.end_row();
            }
        });
    ui.add_space(4.0);
}

fn total(ui: &mut egui::Ui, label: &str, amount: i64) {
    ui.horizontal(|ui| {
        ui.strong(label);
        ui.monospace(money::format_amount(amount));
    });
}

fn verdict(ui: &mut egui::Ui, fine: bool, text: String) {
    let colour = if fine {
        egui::Color32::from_rgb(24, 116, 60)
    } else {
        egui::Color32::from_rgb(176, 42, 24)
    };
    ui.colored_label(colour, text);
}

fn empty(ui: &mut egui::Ui, lang: Lang) {
    ui.label(lang.t(Key::MsgNoRows));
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
