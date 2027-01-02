//! Report export: CSV for spreadsheets, JSON for other tools.
//!
//! Nothing here touches the disk — the caller decides where the bytes go, so the
//! engine stays UI-free and free of filesystem surprises.
//!
//! Amounts are the one place the two formats deliberately differ:
//!
//! * **CSV** writes plain decimal rupees (`1234.56`): no digit grouping, no currency
//!   symbol, so a spreadsheet reads a number instead of text.
//! * **JSON** keeps the exact integer paise the engine works in, with no rounding
//!   step in between.

use crate::billwise::{self, BillWise, Both};
use crate::error::{BookselfError, Result};
use crate::gst_recon::{self, GstReconciliation, ReconRow};
use crate::interest::{self, Interest};
use crate::items;
use crate::models::{Company, LedgerBalance, Side, Voucher, VoucherType};
use crate::money;
use crate::reports::{
    self, side_label, ActualVsBilled, BalanceSheet, CashFlow, FundsFlow, GstSummary, ItemLedger,
    ItemProfitability, LedgerStatement, MovementAnalysis, PeriodColumns, PeriodRow, ProfitAndLoss,
    Ratios, StockAgeing, StockJournalRegister, StockSummary, TrialBalance,
};
use rusqlite::Connection;
use serde::Serialize;

/// Windows editors and Excel expect CRLF; LibreOffice and every other CSV reader
/// accept it too.
const EOL: &str = "\r\n";

/// A finished report, ready to be exported.
#[derive(Debug, Clone)]
pub enum Report {
    TrialBalance(TrialBalance),
    DayBook(Vec<Voucher>),
    LedgerStatement(LedgerStatement),
    ProfitAndLoss(ProfitAndLoss),
    /// The profit and loss with a column per month: the same statement at a
    /// narrower width, so months can be read against each other.
    ProfitAndLossByPeriod(PeriodColumns),
    BalanceSheet(BalanceSheet),
    GstSummary(GstSummary),
    /// One month's inward supplies, portal against books: matched, apart, or
    /// seen from one side only.
    GstReconciliation(GstReconciliation),
    Ratios(Ratios),
    CashFlow(CashFlow),
    FundsFlow(FundsFlow),
    StockSummary(StockSummary),
    ItemLedger(ItemLedger),
    Outstanding(crate::reports::Outstanding),
    /// One of the eight registers: the same shape for all of them, named by the kind it holds.
    Register(crate::reports::Register),
    /// The shop, counted: masters, vouchers by kind, and the days they landed on.
    Statistics(crate::reports::Statistics),
    /// One group's vouchers: a register asked of a branch of the chart instead of a kind.
    GroupVouchers(crate::reports::GroupVouchers),
    /// Bill-wise outstanding: every open bill on both sides, with its due date. The one
    /// report a shop reads with a telephone in its hand.
    BillWise(Both),
    /// A register read party by party (m115): one row per party, the bills and the money.
    PartyRegister(crate::reports::PartyRegister),
    /// Interest on what is overdue (m129): simple interest from each bill's due date, both
    /// sides of the book on one page.
    Interest(Interest),
    /// How long the goods on the shelf have been sitting there (m130): first in, first out,
    /// banded by age, quantity in each band and the shelf's own value on the row.
    StockAgeing(StockAgeing),
    /// What moved between two days (m130): opening, in, out and closing, per item, with the
    /// share of what was on the shelf that actually left the door.
    MovementAnalysis(MovementAnalysis),
    /// What each item earned (m131): the price it sold at against the cost it left the shelf
    /// at, with the margin and a count of what went out below cost.
    ItemProfitability(ItemProfitability),
    /// What left the shop on a challan against what was billed (m131): the difference, and
    /// how much of it still has no bill against it.
    ActualVsBilled(ActualVsBilled),
    /// The stock journal register: every journal line by line -- the goods in, the goods
    /// out, and what they were worth moving. No money total: a stock journal posts none.
    StockJournalRegister(StockJournalRegister),
}

impl Report {
    /// Stable identifier, used in the JSON envelope and for file names
    /// (`trial_balance-2026-12-26.csv`).
    pub fn kind(&self) -> &'static str {
        match self {
            Self::TrialBalance(_) => "trial_balance",
            Self::DayBook(_) => "day_book",
            Self::LedgerStatement(_) => "ledger_statement",
            Self::ProfitAndLoss(_) => "profit_and_loss",
            Self::ProfitAndLossByPeriod(_) => "profit_and_loss_by_period",
            Self::BalanceSheet(_) => "balance_sheet",
            Self::GstSummary(_) => "gst_summary",
            Self::GstReconciliation(_) => "gst_reconciliation",
            Self::Ratios(_) => "ratios",
            Self::CashFlow(_) => "cash_flow",
            Self::FundsFlow(_) => "funds_flow",
            Self::StockSummary(_) => "stock_summary",
            Self::ItemLedger(_) => "item_ledger",
            Self::Outstanding(_) => "outstanding",
            Self::Register(register) => register.name(),
            Self::Statistics(_) => "statistics",
            Self::GroupVouchers(report) => report.name(),
            Self::BillWise(_) => "bill_wise",
            Self::PartyRegister(register) => register.name(),
            Self::Interest(_) => "interest",
            Self::StockAgeing(_) => "stock_ageing",
            Self::MovementAnalysis(_) => "movement_analysis",
            Self::ItemProfitability(_) => "item_profitability",
            Self::ActualVsBilled(_) => "actual_vs_billed",
            Self::StockJournalRegister(register) => register.name(),
        }
    }

    /// Tabular CSV: one header row, then one row per line of the report.
    pub fn to_csv(&self) -> String {
        match self {
            Self::TrialBalance(tb) => trial_balance_csv(tb),
            Self::DayBook(vouchers) => day_book_csv(vouchers),
            Self::LedgerStatement(statement) => ledger_statement_csv(statement),
            Self::ProfitAndLoss(pnl) => profit_and_loss_csv(pnl),
            Self::ProfitAndLossByPeriod(report) => profit_and_loss_by_period_csv(report),
            Self::BalanceSheet(sheet) => balance_sheet_csv(sheet),
            Self::GstSummary(gst) => gst_summary_csv(gst),
            Self::GstReconciliation(report) => gst_reconciliation_csv(report),
            Self::Ratios(ratios) => ratios_csv(ratios),
            Self::CashFlow(flow) => cash_flow_csv(flow),
            Self::FundsFlow(flow) => funds_flow_csv(flow),
            Self::StockSummary(summary) => stock_summary_csv(summary),
            Self::ItemLedger(ledger) => item_ledger_csv(ledger),
            Self::Outstanding(outstanding) => outstanding_csv(outstanding),
            Self::Register(register) => register_csv(register),
            Self::Statistics(statistics) => statistics_csv(statistics),
            Self::GroupVouchers(report) => group_vouchers_csv(report),
            Self::BillWise(both) => billwise_both_csv(both),
            Self::PartyRegister(register) => party_register_csv(register),
            Self::Interest(report) => interest_csv(report),
            Self::StockAgeing(report) => stock_ageing_csv(report),
            Self::MovementAnalysis(report) => movement_analysis_csv(report),
            Self::ItemProfitability(report) => item_profitability_csv(report),
            Self::ActualVsBilled(report) => actual_vs_billed_csv(report),
            Self::StockJournalRegister(report) => stock_journal_register_csv(report),
        }
    }

    /// A file name that says what it is: `trial_balance-2026-12-26.csv`.
    pub fn file_name(&self, date: &str, extension: &str) -> String {
        format!("{}-{}.{}", self.kind(), date.trim(), extension)
    }

    /// `{"kind": "...", "data": {...}}`, pretty-printed, amounts as integer paise.
    pub fn to_json(&self) -> Result<String> {
        let data = match self {
            Self::TrialBalance(tb) => serde_json::to_value(tb),
            Self::DayBook(vouchers) => serde_json::to_value(vouchers),
            Self::LedgerStatement(statement) => serde_json::to_value(statement),
            Self::ProfitAndLoss(pnl) => serde_json::to_value(pnl),
            Self::ProfitAndLossByPeriod(report) => serde_json::to_value(report),
            Self::BalanceSheet(sheet) => serde_json::to_value(sheet),
            Self::GstSummary(gst) => serde_json::to_value(gst),
            Self::GstReconciliation(report) => serde_json::to_value(report),
            Self::Ratios(ratios) => serde_json::to_value(ratios),
            Self::CashFlow(flow) => serde_json::to_value(flow),
            Self::FundsFlow(flow) => serde_json::to_value(flow),
            Self::StockSummary(summary) => serde_json::to_value(summary),
            Self::ItemLedger(ledger) => serde_json::to_value(ledger),
            Self::Outstanding(outstanding) => serde_json::to_value(outstanding),
            Self::Register(register) => serde_json::to_value(register),
            Self::Statistics(statistics) => serde_json::to_value(statistics),
            Self::GroupVouchers(report) => serde_json::to_value(report),
            Self::BillWise(both) => serde_json::to_value(both),
            Self::PartyRegister(register) => serde_json::to_value(register),
            Self::Interest(report) => serde_json::to_value(report),
            Self::StockAgeing(report) => serde_json::to_value(report),
            Self::MovementAnalysis(report) => serde_json::to_value(report),
            Self::ItemProfitability(report) => serde_json::to_value(report),
            Self::ActualVsBilled(report) => serde_json::to_value(report),
            Self::StockJournalRegister(report) => serde_json::to_value(report),
        }
        .map_err(json_error)?;
        envelope_json(self.kind(), data)
    }
}

/// `{"kind": "...", "data": ...}`, pretty-printed. One shape for every export, so a tool
/// that reads one report reads them all.
fn envelope_json(kind: &str, data: serde_json::Value) -> Result<String> {
    serde_json::to_string_pretty(&Envelope { kind, data }).map_err(json_error)
}

fn json_error(error: serde_json::Error) -> BookselfError {
    BookselfError::json(error.to_string())
}

/// The JSON shape every export shares: a stable `kind` plus the report itself.
#[derive(Serialize)]
struct Envelope<'a> {
    kind: &'a str,
    data: serde_json::Value,
}

// ---------------------------------------------------------------------------
// CSV building blocks
// ---------------------------------------------------------------------------

/// One CSV record. Fields are quoted only when they have to be, the way RFC 4180
/// expects, so most rows stay readable in a text editor.
fn row(cells: &[&str]) -> String {
    let mut line = cells
        .iter()
        .map(|cell| escape(cell))
        .collect::<Vec<_>>()
        .join(",");
    line.push_str(EOL);
    line
}

fn escape(field: &str) -> String {
    let needs_quotes = field.contains([',', '"', '\n', '\r']);
    if needs_quotes {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// `Section,Ledger,Group,Amount` rows for a list of balances, using whichever
/// movement makes the figure read the way the report presents it.
fn section_rows(label: &str, rows: &[LedgerBalance], credit_side: bool) -> String {
    let mut out = String::new();
    for balance in rows {
        let amount = if credit_side {
            balance.credit_movement()
        } else {
            balance.debit_movement()
        };
        out.push_str(&row(&[
            label,
            &balance.name,
            &balance.group_name,
            &money::format_plain(amount),
        ]));
    }
    out
}

// ---------------------------------------------------------------------------
// one builder per report
// ---------------------------------------------------------------------------

fn trial_balance_csv(tb: &TrialBalance) -> String {
    let mut out = row(&["Ledger", "Group", "Nature", "Debit", "Credit"]);
    for balance in &tb.rows {
        out.push_str(&row(&[
            &balance.name,
            &balance.group_name,
            &balance.nature,
            &money::format_plain(balance.debit_balance()),
            &money::format_plain(balance.credit_balance()),
        ]));
    }
    out.push_str(&row(&[
        "Total",
        "",
        "",
        &money::format_plain(tb.total_debit),
        &money::format_plain(tb.total_credit),
    ]));
    out
}

/// One row per entry line, not per voucher: that is what makes a day book sortable
/// and pivotable in a spreadsheet.
fn day_book_csv(vouchers: &[Voucher]) -> String {
    let mut out = row(&[
        "Date",
        "Voucher",
        "Type",
        "Ledger",
        "Debit",
        "Credit",
        "Narration",
        "Currency",
    ]);
    for voucher in vouchers {
        // A bill written in another currency says so in its own column, once per line: the
        // figures beside it are rupees either way (docs/forex-scope.md, F2).
        let currency = crate::fx::stamp(voucher.currency.as_deref(), voucher.fx_rate_micro)
            .unwrap_or_default();
        for entry in &voucher.entries {
            let (debit, credit) = match entry.side {
                Side::Debit => (money::format_plain(entry.amount), String::new()),
                Side::Credit => (String::new(), money::format_plain(entry.amount)),
            };
            out.push_str(&row(&[
                &voucher.date,
                &voucher.number,
                voucher.voucher_type.as_str(),
                &entry.ledger_name,
                &debit,
                &credit,
                &voucher.narration,
                &currency,
            ]));
        }
    }
    out
}

fn ledger_statement_csv(statement: &LedgerStatement) -> String {
    let mut out = row(&[
        "Date",
        "Voucher",
        "Particulars",
        "Debit",
        "Credit",
        "Balance",
        "Currency",
    ]);
    out.push_str(&row(&[
        "",
        "",
        "Opening balance",
        "",
        "",
        &money::format_plain(statement.opening),
        "",
    ]));
    for line in &statement.rows {
        // The same column the day book carries, filled the same way: a voucher written in
        // another currency says so once, and the figures beside it are rupees
        // (docs/forex-scope.md, F2).
        out.push_str(&row(&[
            &line.date,
            &line.number,
            &line.particulars,
            &money::format_plain(line.debit),
            &money::format_plain(line.credit),
            &money::format_plain(line.running),
            &line.currency,
        ]));
    }
    out.push_str(&row(&[
        "",
        "",
        "Closing balance",
        "",
        "",
        &money::format_plain(statement.closing),
        "",
    ]));
    out
}

/// One row per party per side, then the column totals: the same shape the screen shows,
/// because a spreadsheet is where a shop chases what is overdue.
fn outstanding_csv(outstanding: &crate::reports::Outstanding) -> String {
    let mut out = row(&[
        "Type", "Party", "Total", "0-30", "31-60", "61-90", "91-180", "180+",
    ]);
    out.push_str(&row(&["As on", &outstanding.as_on, "", "", "", "", "", ""]));
    for (side, ageing) in [
        ("Receivable", &outstanding.receivable),
        ("Payable", &outstanding.payable),
    ] {
        for line in &ageing.rows {
            let mut cells = vec![
                side.to_string(),
                line.party.clone(),
                money::format_plain(line.total),
            ];
            for value in &line.buckets {
                cells.push(money::format_plain(*value));
            }
            let borrowed: Vec<&str> = cells.iter().map(String::as_str).collect();
            out.push_str(&row(&borrowed));
        }
        let mut cells = vec![
            side.to_string(),
            "Total".to_string(),
            money::format_plain(ageing.total),
        ];
        for value in &ageing.totals {
            cells.push(money::format_plain(*value));
        }
        let borrowed: Vec<&str> = cells.iter().map(String::as_str).collect();
        out.push_str(&row(&borrowed));
    }
    out
}

fn profit_and_loss_csv(pnl: &ProfitAndLoss) -> String {
    let mut out = row(&["Section", "Ledger", "Group", "Amount"]);
    out.push_str(&section_rows("Income", &pnl.income, true));
    out.push_str(&row(&[
        "Total income",
        "",
        "",
        &money::format_plain(pnl.total_income),
    ]));
    out.push_str(&section_rows("Expense", &pnl.expense, false));
    out.push_str(&row(&[
        "Total expense",
        "",
        "",
        &money::format_plain(pnl.total_expense),
    ]));
    let label = if pnl.is_profit() {
        "Net profit"
    } else {
        "Net loss"
    };
    out.push_str(&row(&[label, "", "", &money::format_plain(pnl.profit())]));
    out
}

fn period_section_rows(out: &mut String, rows: &[PeriodRow]) {
    for period_row in rows {
        let mut cells: Vec<String> = vec![period_row.name.clone(), period_row.group_name.clone()];
        cells.extend(
            period_row
                .amounts
                .iter()
                .map(|amount| money::format_plain(*amount)),
        );
        cells.push(money::format_plain(period_row.total));
        let refs: Vec<&str> = cells.iter().map(String::as_str).collect();
        out.push_str(&row(&refs));
    }
}

fn period_total_cells(label: &str, amounts: &[i64], total: i64) -> String {
    let mut cells: Vec<String> = vec![label.to_string(), String::new()];
    cells.extend(amounts.iter().map(|amount| money::format_plain(*amount)));
    cells.push(money::format_plain(total));
    let refs: Vec<&str> = cells.iter().map(String::as_str).collect();
    row(&refs)
}

fn profit_and_loss_by_period_csv(report: &PeriodColumns) -> String {
    let mut header = vec!["Ledger".to_string(), "Group".to_string()];
    header.extend(report.periods.iter().map(|span| span.label.clone()));
    header.push("Total".to_string());
    let header_refs: Vec<&str> = header.iter().map(String::as_str).collect();
    let mut out = row(&header_refs);
    period_section_rows(&mut out, &report.income);
    out.push_str(&period_total_cells(
        "Total income",
        &report.total_income,
        report.grand_income,
    ));
    period_section_rows(&mut out, &report.expense);
    out.push_str(&period_total_cells(
        "Total expense",
        &report.total_expense,
        report.grand_expense,
    ));
    let label = if report.is_profit() {
        "Net profit"
    } else {
        "Net loss"
    };
    let per_period: Vec<i64> = (0..report.periods.len())
        .map(|index| report.period_profit(index))
        .collect();
    out.push_str(&period_total_cells(label, &per_period, report.profit()));
    out
}

fn balance_sheet_csv(sheet: &BalanceSheet) -> String {
    let mut out = row(&["Section", "Ledger", "Group", "Amount"]);
    for balance in &sheet.assets {
        out.push_str(&row(&[
            "Asset",
            &balance.name,
            &balance.group_name,
            &money::format_plain(balance.net()),
        ]));
    }
    out.push_str(&row(&[
        "Total assets",
        "",
        "",
        &money::format_plain(sheet.total_assets),
    ]));
    for balance in &sheet.liabilities {
        out.push_str(&row(&[
            "Liability",
            &balance.name,
            &balance.group_name,
            &money::format_plain(-balance.net()),
        ]));
    }
    out.push_str(&row(&[
        "Total liabilities",
        "",
        "",
        &money::format_plain(sheet.total_liabilities),
    ]));
    out.push_str(&row(&[
        "Profit for the period",
        "",
        "",
        &money::format_plain(sheet.profit),
    ]));
    out
}

fn gst_summary_csv(gst: &GstSummary) -> String {
    let mut out = row(&["Section", "Ledger", "Group", "Amount"]);
    for balance in &gst.output {
        out.push_str(&row(&[
            "Output",
            &balance.name,
            &balance.group_name,
            &money::format_plain(-balance.net()),
        ]));
    }
    out.push_str(&row(&[
        "Total output",
        "",
        "",
        &money::format_plain(gst.total_output),
    ]));
    for balance in &gst.input {
        out.push_str(&row(&[
            "Input",
            &balance.name,
            &balance.group_name,
            &money::format_plain(balance.net()),
        ]));
    }
    out.push_str(&row(&[
        "Total input",
        "",
        "",
        &money::format_plain(gst.total_input),
    ]));
    let label = if gst.net_payable() >= 0 {
        "Net payable"
    } else {
        "Credit carried forward"
    };
    out.push_str(&row(&[
        label,
        "",
        "",
        &money::format_plain(gst.net_payable().abs()),
    ]));
    out
}

fn recon_line(cells: &[String]) -> String {
    let refs: Vec<&str> = cells.iter().map(String::as_str).collect();
    row(&refs)
}

fn recon_row_cells(row: &ReconRow) -> Vec<String> {
    vec![
        row.status.name().to_string(),
        row.gstin.clone().unwrap_or_default(),
        row.supplier.clone(),
        row.portal_invoice.clone().unwrap_or_default(),
        row.date.clone(),
        row.books_voucher.clone().unwrap_or_default(),
        money::format_plain(row.portal_taxable),
        money::format_plain(row.books_taxable),
        money::format_plain(row.diff_taxable()),
        money::format_plain(row.portal_cgst),
        money::format_plain(row.portal_sgst),
        money::format_plain(row.portal_igst),
        money::format_plain(row.books_cgst),
        money::format_plain(row.books_sgst),
        money::format_plain(row.books_igst),
        money::format_plain(row.diff_tax()),
    ]
}

fn gst_reconciliation_csv(report: &GstReconciliation) -> String {
    let header: Vec<String> = [
        "Status",
        "Supplier GSTIN",
        "Supplier",
        "Portal invoice",
        "Date",
        "Books voucher",
        "Portal taxable",
        "Books taxable",
        "Difference taxable",
        "Portal CGST",
        "Portal SGST",
        "Portal IGST",
        "Books CGST",
        "Books SGST",
        "Books IGST",
        "Difference tax",
    ]
    .iter()
    .map(|heading| heading.to_string())
    .collect();
    let mut out = recon_line(&header);
    for row in &report.rows {
        out.push_str(&recon_line(&recon_row_cells(row)));
    }
    for (label, amount) in [
        ("Portal tax (all of it)", report.summary.portal_tax),
        ("Books tax claimed", report.summary.books_tax),
        ("Tax in books, not in portal", report.summary.at_risk_tax),
    ] {
        let mut cells: Vec<String> = vec![String::new(); header.len()];
        cells[0] = label.to_string();
        cells[header.len() - 1] = money::format_plain(amount);
        out.push_str(&recon_line(&cells));
    }
    out
}

/// Ratios as a small table: the ratio, its number, its unit and the two figures it came
/// from. A ratio that could not be computed is an empty value, not a zero.
fn ratios_csv(ratios: &Ratios) -> String {
    let mut out = String::new();
    out.push_str(&row(&[
        "Ratio",
        "Value",
        "Unit",
        "Numerator",
        "Denominator",
    ]));
    for item in &ratios.items {
        let unit = match item.unit {
            reports::RatioUnit::Percent => "%",
            reports::RatioUnit::Times => "x",
            reports::RatioUnit::Days => "days",
        };
        out.push_str(&row(&[
            item.key.label(),
            &decimal(item),
            unit,
            &money::format_plain(item.numerator.abs()),
            &money::format_plain(item.denominator.abs()),
        ]));
    }
    out
}

/// A ratio's number as a spreadsheet reads it: `60.00` for a percentage, `2.03` for a
/// multiple, a plain `431` for a count of days, and an empty cell when it could not be
/// computed.
fn decimal(item: &reports::RatioItem) -> String {
    match (item.unit, item.value) {
        (_, None) => String::new(),
        (reports::RatioUnit::Days, Some(days)) => days.to_string(),
        (_, Some(value)) => money::format_plain(value),
    }
}

/// Cash flow as a statement: the opening balance, one line per ledger inside each of
/// the three sections with that section's total, then the net change and the closing
/// balance. A reader can add the column up by hand and land on the closing figure.
fn cash_flow_csv(flow: &CashFlow) -> String {
    let mut out = String::new();
    out.push_str(&row(&["Section", "Particulars", "Group", "Amount"]));
    out.push_str(&row(&[
        "Opening",
        "Cash and bank at the start",
        "",
        &money::format_plain(flow.opening),
    ]));
    for section in &flow.sections {
        for item in &section.items {
            out.push_str(&row(&[
                section.class.label(),
                &item.ledger,
                &item.group,
                &money::format_plain(item.amount),
            ]));
        }
        out.push_str(&row(&[
            section.class.label(),
            "Total",
            "",
            &money::format_plain(section.total),
        ]));
    }
    out.push_str(&row(&[
        "Net change",
        "Money in less money out",
        "",
        &money::format_plain(flow.net_change),
    ]));
    out.push_str(&row(&[
        "Closing",
        "Cash and bank at the end",
        "",
        &money::format_plain(flow.closing),
    ]));
    out
}

/// Funds flow as a statement: where working capital started, what brought funds in,
/// what took them out, and where it ended. Sources and applications are separate blocks
/// with their own totals, so the reader adds two columns rather than juggling signs.
fn funds_flow_csv(flow: &FundsFlow) -> String {
    let mut out = String::new();
    out.push_str(&row(&["Side", "Particulars", "Group", "Amount"]));
    out.push_str(&row(&[
        "Opening",
        "Working capital at the start",
        "",
        &money::format_plain(flow.opening_working_capital),
    ]));
    out.push_str(&row(&[
        "Source",
        "Profit for the period",
        "",
        &money::format_plain(flow.profit),
    ]));
    for item in &flow.sources {
        out.push_str(&row(&[
            "Source",
            &item.ledger,
            &item.group,
            &money::format_plain(item.amount),
        ]));
    }
    out.push_str(&row(&[
        "Source",
        "Total sources",
        "",
        &money::format_plain(flow.total_sources),
    ]));
    for item in &flow.applications {
        out.push_str(&row(&[
            "Application",
            &item.ledger,
            &item.group,
            &money::format_plain(item.amount),
        ]));
    }
    out.push_str(&row(&[
        "Application",
        "Total applications",
        "",
        &money::format_plain(flow.total_applications),
    ]));
    out.push_str(&row(&[
        "Net change",
        "Sources less applications",
        "",
        &money::format_plain(flow.net_change),
    ]));
    out.push_str(&row(&[
        "Closing",
        "Working capital at the end",
        "",
        &money::format_plain(flow.closing_working_capital),
    ]));
    out
}

/// One register as CSV: a header, then a line per voucher, then the total.
///
/// The cancelled rows are here, marked, and they are not in the total -- the same rule the
/// screen reads out.
fn register_csv(register: &crate::reports::Register) -> String {
    let mut out = row(&[
        "Date",
        "Voucher",
        "Particulars",
        "Narration",
        "Amount",
        "Status",
    ]);
    for line in &register.rows {
        let amount = money::format_plain(line.amount);
        out.push_str(&row(&[
            &line.date,
            &line.number,
            &line.particulars,
            &line.narration,
            &amount,
            if line.cancelled { "cancelled" } else { "live" },
        ]));
    }
    // The foot: the same figure the screen shows, and how many lines made it.
    let total = money::format_plain(register.total);
    let counted = format!("{} live of {}", register.live(), register.count());
    out.push_str(&row(&["Total", "", &counted, "", &total, ""]));
    out
}

/// The party-wise register as a file: one row per party, then the total and what was left off.
fn party_register_csv(register: &crate::reports::PartyRegister) -> String {
    let mut out = row(&["Party", "Bills", "Cancelled", "Amount"]);
    for line in &register.rows {
        let amount = money::format_plain(line.amount);
        out.push_str(&row(&[
            &line.party,
            &line.vouchers.to_string(),
            &line.cancelled.to_string(),
            &amount,
        ]));
    }
    let total = money::format_plain(register.total);
    out.push_str(&row(&["Total", &register.count().to_string(), "", &total]));
    if register.unattributed > 0 {
        out.push_str(&row(&[
            "No party on the bill",
            &register.unattributed.to_string(),
            "",
            "",
        ]));
    }
    out
}

/// One group's vouchers as CSV: the register's six columns, with a foot that says what the
/// total is made of and a row that names the branch it was read off -- a file that travels
/// without its screen still has to say which group it is about.
fn group_vouchers_csv(report: &crate::reports::GroupVouchers) -> String {
    let mut out = row(&[
        "Date",
        "Voucher",
        "Particulars",
        "Narration",
        "Amount",
        "Status",
    ]);
    for line in &report.rows {
        let amount = money::format_plain(line.amount);
        out.push_str(&row(&[
            &line.date,
            &line.number,
            &line.particulars,
            &line.narration,
            &amount,
            if line.cancelled { "cancelled" } else { "live" },
        ]));
    }
    let total = money::format_plain(report.total);
    let counted = format!("{} live of {}", report.live(), report.count());
    let branch = format!(
        "{} ({} ledgers under {} groups)",
        report.group, report.ledgers, report.groups
    );
    out.push_str(&row(&["Total", "", &counted, "", &total, ""]));
    out.push_str(&row(&["Group", "", &branch, "", "", ""]));
    out
}

/// The shop counted, as CSV: what the masters are, what the vouchers did, and the days
/// underneath -- one line per measure, so a spreadsheet can read any single figure without
/// knowing the shape of the screen.
///
/// A cancelled voucher is counted once, in the `Cancelled` column, and out of the rupees --
/// the same rule the register reads out loud.
fn statistics_csv(statistics: &crate::reports::Statistics) -> String {
    let mut out = row(&["Section", "Name", "On", "Live", "Cancelled", "Amount"]);
    // The masters are not dated and hold no rupees: they are counted for the shop, not the month.
    let masters = [
        ("Ledgers", statistics.ledgers),
        ("Groups", statistics.groups),
        ("Items", statistics.items),
        ("Retired items", statistics.retired_items),
    ];
    for (name, count) in masters {
        out.push_str(&row(&["Masters", name, "", &count.to_string(), "", ""]));
    }
    for tally in &statistics.kinds {
        let amount = money::format_plain(tally.amount);
        out.push_str(&row(&[
            "Vouchers",
            tally.kind.as_str(),
            "",
            &tally.live.to_string(),
            &tally.cancelled.to_string(),
            &amount,
        ]));
    }
    let live = statistics.live.to_string();
    let cancelled = statistics.cancelled.to_string();
    let entries = statistics.entries.to_string();
    let days = statistics.days_worked.to_string();
    out.push_str(&row(&["Totals", "Live", "", &live, "", ""]));
    out.push_str(&row(&["Totals", "Cancelled", "", &cancelled, "", ""]));
    out.push_str(&row(&["Totals", "Ledger lines", "", &entries, "", ""]));
    out.push_str(&row(&["Totals", "Days worked", "", &days, "", ""]));
    let (busiest_on, busiest_count, busiest_amount) = match &statistics.busiest {
        Some(day) => (
            day.date.as_str(),
            day.vouchers.to_string(),
            money::format_plain(day.amount),
        ),
        None => ("", String::new(), String::new()),
    };
    out.push_str(&row(&[
        "Totals",
        "Busiest day",
        busiest_on,
        &busiest_count,
        "",
        &busiest_amount,
    ]));
    out.push_str(&row(&[
        "Totals",
        "First day",
        statistics.first_day.as_deref().unwrap_or(""),
        "",
        "",
        "",
    ]));
    out.push_str(&row(&[
        "Totals",
        "Last day",
        statistics.last_day.as_deref().unwrap_or(""),
        "",
        "",
        "",
    ]));
    out
}

/// A ledger balance as `(Dr|Cr, amount)`, for callers that want the same convention
/// the on-screen reports use.
pub fn net_side(balance: &LedgerBalance) -> (&'static str, i64) {
    side_label(balance.net())
}

// ---------------------------------------------------------------------------
// one request, one report: the seam every caller shares
// ---------------------------------------------------------------------------

/// The reports a user can ask for by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    TrialBalance,
    DayBook,
    LedgerStatement,
    ProfitAndLoss,
    /// The profit and loss with a column per month, over the stretch asked for.
    ProfitAndLossByPeriod,
    BalanceSheet,
    GstSummary,
    /// GSTR-2B reconciliation: one portal file against the month's purchases.
    GstReconciliation,
    Ratios,
    CashFlow,
    FundsFlow,
    StockSummary,
    ItemLedger,
    Outstanding,
    // The eight registers (m77): one kind of voucher, one list, one total.
    RegisterSale,
    RegisterPurchase,
    RegisterPayment,
    RegisterReceipt,
    RegisterContra,
    RegisterJournal,
    RegisterCreditNote,
    RegisterDebitNote,
    /// The shop, counted (m78): masters, vouchers by kind, and the days underneath.
    Statistics,
    /// One group's vouchers (m80): a register asked of a branch of the chart.
    GroupVouchers,
    /// Bill-wise outstanding (m112): which bills, due when, how late -- both sides.
    BillWise,
    /// The sale register read party by party (m115): who bought, how many bills, how much.
    RegisterSaleByParty,
    /// The purchase register read party by party (m115): who sold to us, and for how much.
    RegisterPurchaseByParty,
    /// Interest on what is overdue (m129): simple interest from each bill's due date, both
    /// sides of the book on one sheet.
    Interest,
    /// Stock ageing (m130): the shelf taken out first in, first out, and what is left banded
    /// by how long it has been there.
    StockAgeing,
    /// Movement analysis (m130): opening, in, out, closing per item, and how much of what
    /// the shop had actually moved.
    MovementAnalysis,
    /// Item profitability (m131): what each item sold for, what it cost, and the margin.
    ItemProfitability,
    /// Actual vs billed (m131): goods out on a challan against the bills written for them.
    ActualVsBilled,
    /// The stock journal register: goods in and out, line by line. It is not one of the
    /// eight money registers -- a journal has no legs to total -- so `register()` stays
    /// `None` for it and it has a report shape of its own.
    RegisterStockJournal,
}

impl ReportKind {
    /// Every kind, in the order a month-end reads them.
    pub const ALL: [ReportKind; 33] = [
        ReportKind::TrialBalance,
        ReportKind::DayBook,
        ReportKind::LedgerStatement,
        ReportKind::ProfitAndLoss,
        ReportKind::ProfitAndLossByPeriod,
        ReportKind::BalanceSheet,
        ReportKind::GstSummary,
        ReportKind::GstReconciliation,
        ReportKind::Ratios,
        ReportKind::CashFlow,
        ReportKind::FundsFlow,
        ReportKind::StockSummary,
        ReportKind::ItemLedger,
        ReportKind::Outstanding,
        ReportKind::Statistics,
        ReportKind::RegisterSale,
        ReportKind::RegisterPurchase,
        ReportKind::RegisterPayment,
        ReportKind::RegisterReceipt,
        ReportKind::RegisterContra,
        ReportKind::RegisterJournal,
        ReportKind::RegisterCreditNote,
        ReportKind::RegisterDebitNote,
        ReportKind::GroupVouchers,
        ReportKind::BillWise,
        ReportKind::RegisterSaleByParty,
        ReportKind::RegisterPurchaseByParty,
        ReportKind::Interest,
        ReportKind::StockAgeing,
        ReportKind::MovementAnalysis,
        ReportKind::ItemProfitability,
        ReportKind::ActualVsBilled,
        ReportKind::RegisterStockJournal,
    ];

    /// The eight registers, on their own: what a register screen or a menu wants.
    pub const REGISTERS: [ReportKind; 8] = [
        ReportKind::RegisterSale,
        ReportKind::RegisterPurchase,
        ReportKind::RegisterPayment,
        ReportKind::RegisterReceipt,
        ReportKind::RegisterContra,
        ReportKind::RegisterJournal,
        ReportKind::RegisterCreditNote,
        ReportKind::RegisterDebitNote,
    ];

    /// The kind of voucher this report is a register of, or `None` when it is not a register.
    pub fn register(self) -> Option<VoucherType> {
        match self {
            Self::RegisterSale => Some(VoucherType::Sale),
            Self::RegisterPurchase => Some(VoucherType::Purchase),
            Self::RegisterPayment => Some(VoucherType::Payment),
            Self::RegisterReceipt => Some(VoucherType::Receipt),
            Self::RegisterContra => Some(VoucherType::Contra),
            Self::RegisterJournal => Some(VoucherType::Journal),
            Self::RegisterCreditNote => Some(VoucherType::CreditNote),
            Self::RegisterDebitNote => Some(VoucherType::DebitNote),
            _ => None,
        }
    }

    /// Stable identifier: the same string [`Report::kind`] produces, and the same one
    /// the i18n table labels.
    pub fn name(self) -> &'static str {
        match self {
            Self::TrialBalance => "trial_balance",
            Self::DayBook => "day_book",
            Self::LedgerStatement => "ledger_statement",
            Self::ProfitAndLoss => "profit_and_loss",
            Self::ProfitAndLossByPeriod => "profit_and_loss_by_period",
            Self::BalanceSheet => "balance_sheet",
            Self::GstSummary => "gst_summary",
            Self::GstReconciliation => "gst_reconciliation",
            Self::Ratios => "ratios",
            Self::CashFlow => "cash_flow",
            Self::FundsFlow => "funds_flow",
            Self::StockSummary => "stock_summary",
            Self::ItemLedger => "item_ledger",
            Self::Outstanding => "outstanding",
            Self::RegisterSale => "sale_register",
            Self::RegisterPurchase => "purchase_register",
            Self::RegisterPayment => "payment_register",
            Self::RegisterReceipt => "receipt_register",
            Self::RegisterContra => "contra_register",
            Self::RegisterJournal => "journal_register",
            Self::RegisterCreditNote => "credit_note_register",
            Self::RegisterDebitNote => "debit_note_register",
            Self::Statistics => "statistics",
            // The name lives once, in the engine, so the picker, the heading and the file name
            // cannot drift apart.
            Self::GroupVouchers => reports::GROUP_VOUCHERS_NAME,
            Self::BillWise => "bill_wise",
            Self::RegisterSaleByParty => reports::party_register_name(VoucherType::Sale),
            Self::RegisterPurchaseByParty => reports::party_register_name(VoucherType::Purchase),
            Self::Interest => "interest",
            Self::StockAgeing => "stock_ageing",
            Self::MovementAnalysis => "movement_analysis",
            Self::ItemProfitability => "item_profitability",
            Self::ActualVsBilled => "actual_vs_billed",
            Self::RegisterStockJournal => reports::register_name(VoucherType::StockJournal),
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let wanted = value.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|kind| kind.name() == wanted)
    }
}

impl Default for ReportKind {
    fn default() -> Self {
        Self::TrialBalance
    }
}

/// What to build: which report, over which dates, for which ledger.
///
/// The dates keep the engine's habit of treating a blank string as "not given", so a
/// screen can pass its text boxes through untouched.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReportRequest<'a> {
    pub kind: ReportKind,
    pub date_from: Option<&'a str>,
    pub date_to: Option<&'a str>,
    /// Only the ledger statement uses this.
    pub ledger: Option<&'a str>,
    /// Only the item ledger uses this.
    pub item: Option<&'a str>,
    /// Only group vouchers uses this: the group whose branch is read.
    pub group: Option<&'a str>,
    /// Only GST reconciliation uses this: the portal file's own JSON text.
    pub portal_json: Option<&'a str>,
}

/// Build the report a caller asked for.
///
/// Every screen and every export goes through here, so the window, the terminal and the
/// CSV cannot disagree about which date lands on which side of a report.
pub fn build(conn: &Connection, company: &Company, request: &ReportRequest<'_>) -> Result<Report> {
    match request.kind {
        ReportKind::TrialBalance => Ok(Report::TrialBalance(reports::trial_balance(
            conn,
            company.id,
            request.date_to,
        )?)),
        // The day book is a single day in the engine; "from" is that day.
        ReportKind::DayBook => Ok(Report::DayBook(reports::day_book(
            conn,
            company.id,
            request.date_from,
        )?)),
        ReportKind::LedgerStatement => {
            let ledger = request
                .ledger
                .map(str::trim)
                .filter(|name| !name.is_empty());
            let Some(ledger) = ledger else {
                return Err(BookselfError::validation(
                    "pick a ledger first — the ledger statement is about one account",
                ));
            };
            Ok(Report::LedgerStatement(reports::ledger_statement(
                conn,
                company.id,
                ledger,
                request.date_from,
                request.date_to,
            )?))
        }
        ReportKind::ProfitAndLoss => Ok(Report::ProfitAndLoss(reports::profit_and_loss(
            conn,
            company,
            request.date_from,
            request.date_to,
        )?)),
        ReportKind::ProfitAndLossByPeriod => Ok(Report::ProfitAndLossByPeriod(
            reports::period_columns(conn, company, request.date_from, request.date_to)?,
        )),
        ReportKind::BalanceSheet => Ok(Report::BalanceSheet(reports::balance_sheet(
            conn,
            company,
            request.date_to,
        )?)),
        ReportKind::GstSummary => Ok(Report::GstSummary(reports::gst_summary(
            conn,
            company,
            request.date_from,
            request.date_to,
        )?)),
        ReportKind::GstReconciliation => {
            let portal_json = match request.portal_json {
                Some(text) if !text.trim().is_empty() => text,
                _ => {
                    return Err(BookselfError::validation(
                        "load the portal's GSTR-2B file first — reconciliation reads the file, not the portal",
                    ));
                }
            };
            Ok(Report::GstReconciliation(gst_recon::reconcile(
                conn,
                company,
                portal_json,
            )?))
        }
        ReportKind::Ratios => Ok(Report::Ratios(reports::ratios(
            conn,
            company,
            request.date_from,
            request.date_to,
        )?)),
        ReportKind::CashFlow => Ok(Report::CashFlow(reports::cash_flow(
            conn,
            company,
            request.date_from,
            request.date_to,
        )?)),
        ReportKind::FundsFlow => Ok(Report::FundsFlow(reports::funds_flow(
            conn,
            company,
            request.date_from,
            request.date_to,
        )?)),
        // The summary is a report about the books, so it shows every item, retired or
        // not: hiding one would hide the stock that is still sitting on the shelf.
        ReportKind::StockSummary => Ok(Report::StockSummary(reports::stock_summary(
            conn, company.id, false,
        )?)),
        ReportKind::Outstanding => Ok(Report::Outstanding(reports::outstanding(
            conn,
            company,
            request.date_to,
        )?)),
        ReportKind::ItemLedger => {
            let item = request.item.map(str::trim).filter(|name| !name.is_empty());
            let Some(item) = item else {
                return Err(BookselfError::validation(
                    "pick an item first — the item ledger is about one item",
                ));
            };
            Ok(Report::ItemLedger(reports::item_ledger(
                conn,
                company.id,
                item,
                request.date_from,
                request.date_to,
            )?))
        }
        ReportKind::Statistics => Ok(Report::Statistics(reports::statistics(
            conn,
            company.id,
            request.date_from,
            request.date_to,
        )?)),
        ReportKind::GroupVouchers => {
            let group = request.group.map(str::trim).filter(|name| !name.is_empty());
            let Some(group) = group else {
                return Err(BookselfError::validation(
                    "pick a group first — group vouchers is about one group",
                ));
            };
            Ok(Report::GroupVouchers(reports::group_vouchers(
                conn,
                company.id,
                group,
                request.date_from,
                request.date_to,
            )?))
        }
        ReportKind::BillWise => Ok(Report::BillWise(billwise::both(
            conn,
            company,
            request.date_to,
        )?)),
        // The same report read party by party, for the two kinds a shop keeps a party on.
        ReportKind::RegisterSaleByParty => Ok(Report::PartyRegister(reports::party_register(
            conn,
            company.id,
            VoucherType::Sale,
            request.date_from,
            request.date_to,
        )?)),
        ReportKind::RegisterPurchaseByParty => Ok(Report::PartyRegister(reports::party_register(
            conn,
            company.id,
            VoucherType::Purchase,
            request.date_from,
            request.date_to,
        )?)),
        // Interest on what is overdue: bill-wise's own walk, read with a rate and a count of
        // days on it (m129).
        ReportKind::Interest => Ok(Report::Interest(interest::both(
            conn,
            company,
            request.date_to,
        )?)),
        // Stock ageing is asked of a day, like every other ageing sheet.
        ReportKind::StockAgeing => Ok(Report::StockAgeing(reports::stock_ageing(
            conn,
            company,
            request.date_to,
        )?)),
        ReportKind::MovementAnalysis => Ok(Report::MovementAnalysis(reports::movement_analysis(
            conn,
            company.id,
            request.date_from,
            request.date_to,
        )?)),
        ReportKind::ItemProfitability => Ok(Report::ItemProfitability(
            reports::item_profitability(conn, company.id, request.date_from, request.date_to)?,
        )),
        ReportKind::ActualVsBilled => Ok(Report::ActualVsBilled(reports::actual_vs_billed(
            conn,
            company.id,
            request.date_from,
            request.date_to,
        )?)),
        // The stock journal's own register: its lines, not a money register's legs.
        ReportKind::RegisterStockJournal => Ok(Report::StockJournalRegister(
            reports::stock_journal_register(conn, company.id, request.date_from, request.date_to)?,
        )),
        // The eight registers are one report with eight names, so they are one arm here: ask
        // the kind which voucher it holds instead of writing eight arms that differ in a word.
        // Every kind that is not a register is named above, which is why this is the last arm.
        report_kind => {
            let Some(kind) = report_kind.register() else {
                return Err(BookselfError::validation(format!(
                    "{} has no report of its own",
                    report_kind.name()
                )));
            };
            Ok(Report::Register(reports::register(
                conn,
                company.id,
                kind,
                request.date_from,
                request.date_to,
            )?))
        }
    }
}

// ---------------------------------------------------------------------------
// the stock reports
// ---------------------------------------------------------------------------
//
// These two are reports with a CSV and a JSON shape of their own; they join `ReportKind`
// (and so the report picker) when the Stock screen lands. They follow the same rule as
// every other export: CSV writes plain decimal rupees a spreadsheet can add up, JSON keeps
// the engine's integer paise.

/// One row per item: what came in, what went out, what is left, and what it is worth.
pub fn stock_summary_csv(summary: &StockSummary) -> String {
    let mut out = row(&[
        "Item", "Unit", "HSN", "GST %", "Opening", "In", "Out", "Closing", "Reorder", "Rate",
        "Value",
    ]);
    for line in &summary.rows {
        out.push_str(&row(&[
            &line.item,
            &line.unit,
            line.hsn.as_deref().unwrap_or(""),
            &money::rate_text(line.gst_rate_bp),
            &items::quantity_text(line.opening_qty),
            &items::quantity_text(line.in_qty),
            &items::quantity_text(line.out_qty),
            &items::quantity_text(line.closing_qty),
            &items::quantity_text(line.reorder_qty),
            &money::format_plain(line.average_rate),
            &money::format_plain(line.value),
        ]));
    }
    out.push_str(&row(&[
        "Total",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        &money::format_plain(summary.total_value),
    ]));
    out
}

/// The stock summary with the engine's integer paise kept intact.
pub fn stock_summary_json(summary: &StockSummary) -> Result<String> {
    envelope_json(
        "stock_summary",
        serde_json::to_value(summary).map_err(json_error)?,
    )
}

/// The item ledger, with an opening line and a closing line around the moves.
pub fn item_ledger_csv(ledger: &ItemLedger) -> String {
    let mut out = row(&[
        "Date",
        "Voucher",
        "Type",
        "Narration",
        "Quantity",
        "Rate",
        "Amount",
        "Balance quantity",
        "Balance value",
    ]);
    out.push_str(&row(&[
        "",
        "",
        "",
        "Opening",
        "",
        "",
        "",
        &items::quantity_text(ledger.opening_qty),
        &money::format_plain(ledger.opening_value),
    ]));
    for movement in &ledger.rows {
        out.push_str(&row(&[
            &movement.date,
            &movement.number,
            &movement.voucher_type,
            &movement.narration,
            &items::quantity_text(movement.quantity),
            &money::format_plain(movement.rate),
            &money::format_plain(movement.amount),
            &items::quantity_text(movement.balance_qty),
            &money::format_plain(movement.balance_value),
        ]));
    }
    out.push_str(&row(&[
        "",
        "",
        "",
        "Closing",
        "",
        "",
        "",
        &items::quantity_text(ledger.closing_qty),
        &money::format_plain(ledger.closing_value),
    ]));
    out
}

/// The item ledger as JSON, paise and all.
pub fn item_ledger_json(ledger: &ItemLedger) -> Result<String> {
    envelope_json(
        "item_ledger",
        serde_json::to_value(ledger).map_err(json_error)?,
    )
}

/// Stock ageing: one row per item, the quantity in each age band, how old the oldest goods
/// on the row are, and what the item is worth.
///
/// The bands are quantities and the money is per item, because the books value the shelf at
/// one moving average: a value in every band would be a second valuation rule printed beside
/// the first.
pub fn stock_ageing_csv(report: &StockAgeing) -> String {
    let mut header = vec![
        "Item".to_string(),
        "Unit".to_string(),
        "Qty".to_string(),
        "Value".to_string(),
        "Oldest days".to_string(),
    ];
    header.extend(report.buckets.iter().cloned());
    let header: Vec<&str> = header.iter().map(String::as_str).collect();
    let mut out = row(&header);

    for line in &report.rows {
        let mut cells = vec![
            line.item.clone(),
            line.unit.clone(),
            items::quantity_text(line.qty),
            money::format_plain(line.value),
            line.oldest_days.to_string(),
        ];
        cells.extend(line.buckets.iter().map(|qty| items::quantity_text(*qty)));
        let cells: Vec<&str> = cells.iter().map(String::as_str).collect();
        out.push_str(&row(&cells));
    }

    let mut cells = vec![
        "Total".to_string(),
        String::new(),
        items::quantity_text(report.total_qty),
        money::format_plain(report.total_value),
        String::new(),
    ];
    cells.extend(report.totals.iter().map(|qty| items::quantity_text(*qty)));
    let cells: Vec<&str> = cells.iter().map(String::as_str).collect();
    out.push_str(&row(&cells));
    out
}

/// Stock ageing as JSON: the same bands, with the engine's integer paise kept.
pub fn stock_ageing_json(report: &StockAgeing) -> Result<String> {
    envelope_json(
        "stock_ageing",
        serde_json::to_value(report).map_err(json_error)?,
    )
}

/// Movement analysis: what the shop started with, what came in, what went out, what that
/// left, and the share of the shelf that actually moved.
pub fn movement_analysis_csv(report: &MovementAnalysis) -> String {
    let mut out = row(&[
        "Item",
        "Unit",
        "Opening qty",
        "Opening value",
        "In qty",
        "In value",
        "Out qty",
        "Out value",
        "Closing qty",
        "Closing value",
        "Moved %",
    ]);
    for line in &report.rows {
        out.push_str(&row(&[
            &line.item,
            &line.unit,
            &items::quantity_text(line.opening_qty),
            &money::format_plain(line.opening_value),
            &items::quantity_text(line.in_qty),
            &money::format_plain(line.in_value),
            &items::quantity_text(line.out_qty),
            &money::format_plain(line.out_value),
            &items::quantity_text(line.closing_qty),
            &money::format_plain(line.closing_value),
            &money::rate_text(line.moved_bp),
        ]));
    }
    out.push_str(&row(&[
        "Total",
        "",
        "",
        &money::format_plain(report.total_opening_value),
        "",
        &money::format_plain(report.total_in_value),
        "",
        &money::format_plain(report.total_out_value),
        "",
        &money::format_plain(report.total_closing_value),
        "",
    ]));
    out
}

/// Movement analysis as JSON, paise and all.
pub fn movement_analysis_json(report: &MovementAnalysis) -> Result<String> {
    envelope_json(
        "movement_analysis",
        serde_json::to_value(report).map_err(json_error)?,
    )
}

/// Item profitability: what each item was billed at, what it cost, and the margin -- the
/// figure and the share of the price it is.
pub fn item_profitability_csv(report: &ItemProfitability) -> String {
    let mut out = row(&[
        "Item",
        "Unit",
        "Qty",
        "Sale value",
        "Cost",
        "Margin",
        "Margin %",
    ]);
    for line in &report.rows {
        out.push_str(&row(&[
            &line.item,
            &line.unit,
            &items::quantity_text(line.qty),
            &money::format_plain(line.sale_value),
            &money::format_plain(line.cost_value),
            &money::format_plain(line.margin),
            &money::rate_text(line.margin_bp),
        ]));
    }
    out.push_str(&row(&[
        "Total",
        "",
        "",
        &money::format_plain(report.total_sale_value),
        &money::format_plain(report.total_cost_value),
        &money::format_plain(report.total_margin),
        &money::rate_text(report.total_margin_bp),
    ]));
    out
}

/// Item profitability as JSON, paise and all.
pub fn item_profitability_json(report: &ItemProfitability) -> Result<String> {
    envelope_json(
        "item_profitability",
        serde_json::to_value(report).map_err(json_error)?,
    )
}

/// Actual vs billed: what went out on a challan, what was billed, the difference, and how
/// much of it is still waiting for a bill.
pub fn actual_vs_billed_csv(report: &ActualVsBilled) -> String {
    let mut out = row(&["Item", "Unit", "Sent", "Billed", "Difference", "Waiting"]);
    for line in &report.rows {
        out.push_str(&row(&[
            &line.item,
            &line.unit,
            &items::quantity_text(line.sent_qty),
            &items::quantity_text(line.billed_qty),
            &items::quantity_text(line.difference),
            &items::quantity_text(line.waiting_qty),
        ]));
    }
    out.push_str(&row(&[
        "Total",
        "",
        &items::quantity_text(report.total_sent_qty),
        &items::quantity_text(report.total_billed_qty),
        &items::quantity_text(report.total_difference),
        &items::quantity_text(report.total_waiting_qty),
    ]));
    out
}

/// Actual vs billed as JSON, quantities and all.
pub fn actual_vs_billed_json(report: &ActualVsBilled) -> Result<String> {
    envelope_json(
        "actual_vs_billed",
        serde_json::to_value(report).map_err(json_error)?,
    )
}

/// The stock journal register as a file: one row per journal line, then what came in,
/// what went out, and the difference -- the three figures the screen's foot shows.
///
/// Quantities are plain decimals with their sign, amounts plain rupees, and a cancelled
/// journal's lines are here, marked, and out of all three foot figures.
pub fn stock_journal_register_csv(report: &StockJournalRegister) -> String {
    let mut out = row(&[
        "Date",
        "Voucher",
        "Item",
        "Unit",
        "Quantity",
        "Rate",
        "Value",
        "Narration",
        "Status",
    ]);
    for line in &report.rows {
        out.push_str(&row(&[
            &line.date,
            &line.number,
            &line.item,
            &line.unit,
            &items::quantity_text(line.quantity),
            &money::format_plain(line.rate),
            &money::format_plain(line.amount),
            &line.narration,
            if line.cancelled { "cancelled" } else { "live" },
        ]));
    }
    let counted = format!(
        "{} journal(s), {} cancelled",
        report.journals, report.cancelled_count
    );
    out.push_str(&row(&[
        "Total in",
        "",
        "",
        "",
        "",
        "",
        &money::format_plain(report.total_in_value),
        "",
        "",
    ]));
    out.push_str(&row(&[
        "Total out",
        "",
        "",
        "",
        "",
        "",
        &money::format_plain(report.total_out_value),
        "",
        "",
    ]));
    out.push_str(&row(&[
        "Net",
        "",
        &counted,
        "",
        "",
        "",
        &money::format_plain(report.net_value()),
        "",
        "",
    ]));
    out
}

/// The stock journal register as JSON, paise and signed quantities and all.
pub fn stock_journal_register_json(report: &StockJournalRegister) -> Result<String> {
    envelope_json(
        "stock_journal_register",
        serde_json::to_value(report).map_err(json_error)?,
    )
}

/// Bill-wise outstanding: the columns a shop works down when it chases money -- the bill,
/// the day it was made, the day it was due, how late it is, what is left, and the day the
/// last rupee landed against it. Both formats read this one list, so the screen and the file
/// cannot disagree about a column.
const BILLWISE_COLUMNS: [&str; 11] = [
    "Party",
    "Bill",
    "Date",
    "Due date",
    "Days",
    "Overdue",
    "Amount",
    "Settled",
    "Balance",
    "Settled on",
    "Kind",
];

/// The line over a side's rows: as at when, and which side it is.
fn billwise_head(as_on: &str, side: &str) -> String {
    row(&["As on", as_on, "", "", "", "", "", "", "", "", side])
}

/// One bill of one party: the bill itself, its two dates, and what is left on it.
fn billwise_bill_row(party: &str, bill: &crate::billwise::Bill) -> String {
    let kind = if bill.on_account {
        "on account"
    } else {
        "bill"
    };
    row(&[
        party,
        &bill.number,
        &bill.date,
        &bill.due_date,
        &bill.days.to_string(),
        &bill.overdue.to_string(),
        &money::format_plain(bill.amount),
        &money::format_plain(bill.settled),
        &money::format_plain(bill.balance),
        bill.settled_on.as_deref().unwrap_or(""),
        kind,
    ])
}

/// A party's advance: money that arrived before any bill, and outlasted the last one.
/// Never a bill, and never counted as one.
fn billwise_advance_row(party: &str, as_on: &str, advance: i64) -> String {
    row(&[
        party,
        "(advance)",
        as_on,
        "",
        "",
        "",
        "",
        "",
        &money::format_plain(-advance),
        "",
        "advance",
    ])
}

/// What the side comes to, under its rows.
fn billwise_total_row(book: &BillWise) -> String {
    row(&[
        "Total",
        "",
        "",
        "",
        "",
        &money::format_plain(book.overdue),
        "",
        "",
        &money::format_plain(book.total),
        "",
        "",
    ])
}

/// Every party's bills and its advance, then the total: the body one side writes.
fn billwise_body(book: &BillWise) -> String {
    let mut out = String::new();
    for party in &book.parties {
        for bill in &party.bills {
            out.push_str(&billwise_bill_row(&party.party, bill));
        }
        if party.advance > 0 {
            out.push_str(&billwise_advance_row(
                &party.party,
                &book.as_on,
                party.advance,
            ));
        }
    }
    out.push_str(&billwise_total_row(book));
    out
}

/// One side of the sheet: a row per open bill, a row for a party's advance, then the
/// total. CSV writes plain decimal rupees a spreadsheet can add up.
pub fn billwise_csv(book: &BillWise) -> String {
    let mut out = row(&BILLWISE_COLUMNS);
    out.push_str(&billwise_head(&book.as_on, book.side.label()));
    out.push_str(&billwise_body(book));
    out
}

/// The bill-wise sheet as JSON, paise and all, for a tool that wants the bills rather than
/// the shape of the page.
pub fn billwise_json(book: &BillWise) -> Result<String> {
    envelope_json("billwise", serde_json::to_value(book).map_err(json_error)?)
}

/// What an interest row is, in the order the columns come.
const INTEREST_COLUMNS: [&str; 7] = [
    "Party",
    "Rate %",
    "Late bills",
    "Oldest overdue",
    "Principal",
    "Interest",
    "Side",
];

/// One party's interest, with the side it is on so one file can hold both.
fn interest_row(line: &crate::interest::Line, side: &str) -> String {
    // Basis points are hundredths of a percent, so the money formatter already prints 1800 as
    // the 18.00 a shopkeeper says.
    row(&[
        &line.party,
        &money::format_plain(line.rate_bp),
        &line.bills.to_string(),
        &line.oldest_overdue.to_string(),
        &money::format_plain(line.principal),
        &money::format_plain(line.interest),
        side,
    ])
}

/// The line over one side's rows, and the one under them.
fn interest_head(as_on: &str, side: &str) -> String {
    row(&["As on", as_on, "", "", "", "", side])
}

fn interest_total(book: &crate::interest::Side) -> String {
    row(&[
        "Total",
        "",
        "",
        "",
        &money::format_plain(book.principal),
        &money::format_plain(book.interest),
        book.side.label(),
    ])
}

/// Both sides of the interest sheet: a row per party, then the total, once for each side.
pub fn interest_csv(report: &Interest) -> String {
    let mut out = row(&INTEREST_COLUMNS);
    for book in [&report.receivable, &report.payable] {
        out.push_str(&interest_head(&report.as_on, book.side.label()));
        for line in &book.lines {
            out.push_str(&interest_row(line, book.side.label()));
        }
        out.push_str(&interest_total(book));
    }
    out
}

/// Both sides in one file, which is what the `bill_wise` report exports.
///
/// The side is named on the line over its rows, in the same `Kind` column the single-side
/// sheet uses -- so a reader who has read one of these files has read them both.
pub fn billwise_both_csv(both: &Both) -> String {
    let mut out = row(&BILLWISE_COLUMNS);
    for book in [&both.receivable, &both.payable] {
        out.push_str(&billwise_head(&both.as_on, book.side.label()));
        out.push_str(&billwise_body(book));
    }
    out
}
