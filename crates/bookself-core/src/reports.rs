//! Reports: trial balance, day book, ledger statement, P&L, balance sheet, GST.
//!
//! All amounts are paise. Balance convention: `net()` is signed, positive = debit.
//! A ledger's *nature* (see `chart.rs`) decides how a report reads that number, so
//! reports never guess which side a ledger "belongs" on.
//!
//! **Cancelled vouchers are out of the books.** Every query here filters
//! `v.cancelled_at IS NULL`, so voiding a wrong entry restores the figures the books
//! showed before it was posted. The voucher row itself is kept for the audit trail
//! (see `voucher::cancel`).

use crate::coa::{self, GroupRow};
use crate::company::fiscal_year_range;
use crate::dates;
use crate::error::{BookselfError, Result};
use crate::items;
use crate::ledger;
use crate::models::{Company, Item, LedgerBalance, Side, Voucher, VoucherType};
use crate::stock::{self, Stepper};
use crate::voucher::{self, VoucherFilter};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// A ledger with its opening balance and movement for a period.
pub fn ledger_balances(
    conn: &Connection,
    company_id: i64,
    date_from: Option<&str>,
    date_to: Option<&str>,
    include_opening: bool,
) -> Result<Vec<LedgerBalance>> {
    let from = date_from.map(dates::validate).transpose()?;
    let to = date_to.map(dates::validate).transpose()?;

    // The movement comes from the running balances, not from the legs (schema v18): `post` and
    // `cancel_at` already did this addition, once per voucher, and a report that repeats it is
    // paying for the book again every time it is opened. A trial balance was fourteen seconds on
    // a lakh vouchers because of that repetition; it is now a scan of the ledgers.
    let movements = movements(conn, company_id, from.as_deref(), to.as_deref())?;

    let mut stmt = conn.prepare(
        "SELECT l.id, l.name, g.name AS group_name, g.nature, l.opening_balance
         FROM ledger l JOIN account_group g ON g.id = l.group_id
         WHERE l.company_id = ?1
         ORDER BY g.id, l.name",
    )?;
    let rows = stmt.query_map([company_id], |row| {
        let ledger_id: i64 = row.get(0)?;
        let opening_balance: i64 = row.get(4)?;
        Ok(LedgerBalance {
            ledger_id,
            name: row.get(1)?,
            group_name: row.get(2)?,
            nature: row.get(3)?,
            opening: if include_opening { opening_balance } else { 0 },
            debits: 0,
            credits: 0,
        })
    })?;

    let mut balances = Vec::new();
    for row in rows {
        let mut balance = row?;
        if let Some((debits, credits)) = movements.get(&balance.ledger_id) {
            balance.debits = *debits;
            balance.credits = *credits;
        }
        balances.push(balance);
    }
    Ok(balances)
}

/// One company's movement per ledger, read off the running balances (schema v18).
///
/// Three shapes, because a balance as of a day is not a window over the same table:
///
/// * no window -- the lifetime figure, one row per ledger;
/// * a window -- `ledger_day` inside it;
/// * an as-of date and no start -- the lifetime figure minus the days *after* the date, which is
///   a handful of rows on a book that has been running for years, and never a walk of the book.
fn movements(
    conn: &Connection,
    company_id: i64,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<std::collections::HashMap<i64, (i64, i64)>> {
    match (from, to) {
        (None, None) => read_movements(
            conn,
            "SELECT ledger_id, debit_paise, credit_paise
               FROM ledger_balance WHERE company_id = ?1",
            &[&company_id],
        ),
        (Some(start), end) => read_movements(
            conn,
            "SELECT ledger_id, SUM(debit_paise), SUM(credit_paise)
               FROM ledger_day
              WHERE company_id = ?1 AND date >= ?2 AND (?3 IS NULL OR date <= ?3)
              GROUP BY ledger_id",
            &[&company_id, &start, &end],
        ),
        (None, Some(end)) => read_movements(
            conn,
            "SELECT b.ledger_id,
                    b.debit_paise  - COALESCE(a.debits, 0),
                    b.credit_paise - COALESCE(a.credits, 0)
               FROM ledger_balance b
               LEFT JOIN (SELECT ledger_id,
                                 SUM(debit_paise)  AS debits,
                                 SUM(credit_paise) AS credits
                            FROM ledger_day
                           WHERE company_id = ?1 AND date > ?2
                           GROUP BY ledger_id) a ON a.ledger_id = b.ledger_id
              WHERE b.company_id = ?1",
            &[&company_id, &end],
        ),
    }
}

/// The `GROUP BY ledger_id` behind [`movements`]: `(debits, credits)` per ledger.
fn read_movements(
    conn: &Connection,
    sql: &str,
    args: &[&dyn rusqlite::ToSql],
) -> Result<std::collections::HashMap<i64, (i64, i64)>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(args, |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    let mut movements: std::collections::HashMap<i64, (i64, i64)> =
        std::collections::HashMap::new();
    for row in rows {
        let (ledger_id, debits, credits) = row?;
        movements.insert(ledger_id, (debits, credits));
    }
    Ok(movements)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrialBalance {
    pub rows: Vec<LedgerBalance>,
    pub total_debit: i64,
    pub total_credit: i64,
}

impl TrialBalance {
    pub fn balanced(&self) -> bool {
        self.total_debit == self.total_credit
    }
}

pub fn trial_balance(
    conn: &Connection,
    company_id: i64,
    as_of: Option<&str>,
) -> Result<TrialBalance> {
    let rows: Vec<LedgerBalance> = ledger_balances(conn, company_id, None, as_of, true)?
        .into_iter()
        .filter(|b| b.net() != 0)
        .collect();
    Ok(TrialBalance {
        total_debit: rows.iter().map(|b| b.debit_balance()).sum(),
        total_credit: rows.iter().map(|b| b.credit_balance()).sum(),
        rows,
    })
}

/// Vouchers for a single date (defaults to today). Cancelled vouchers are left out
/// through [`voucher::list`]; pass a [`VoucherFilter`] with `include_cancelled` when
/// the UI wants the full history of a day.
pub fn day_book(conn: &Connection, company_id: i64, date: Option<&str>) -> Result<Vec<Voucher>> {
    let date = match date {
        Some(value) if !value.trim().is_empty() => dates::validate(value)?,
        _ => dates::today(),
    };
    voucher::list(
        conn,
        company_id,
        &VoucherFilter {
            date_from: Some(&date),
            date_to: Some(&date),
            ..Default::default()
        },
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatementRow {
    pub date: String,
    pub number: String,
    pub particulars: String,
    /// The currency the voucher was written in, as a stamp: `USD @ 83.25`. Empty when it was
    /// written in rupees, which is most of them -- and the figures beside it are rupees
    /// either way (docs/forex-scope.md, F2). The day book says it the same way.
    pub currency: String,
    pub debit: i64,
    pub credit: i64,
    pub running: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerStatement {
    pub ledger_name: String,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    pub opening: i64,
    pub rows: Vec<StatementRow>,
    pub closing: i64,
}

pub fn ledger_statement(
    conn: &Connection,
    company_id: i64,
    ledger_name: &str,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<LedgerStatement> {
    let ledger = ledger::get(conn, company_id, ledger_name)?;

    let opening = match date_from {
        Some(start) if !start.trim().is_empty() => {
            let start = dates::validate(start)?;
            let day_before = dates::previous_day(&start)?;
            let balances = ledger_balances(conn, company_id, None, Some(&day_before), true)?;
            balances
                .into_iter()
                .find(|b| b.ledger_id == ledger.id)
                .map(|b| b.net())
                .unwrap_or(ledger.opening_balance)
        }
        _ => ledger.opening_balance,
    };

    let from = date_from.map(dates::validate).transpose()?;
    let to = date_to.map(dates::validate).transpose()?;

    let mut stmt = conn.prepare(
        "SELECT v.date, v.number, v.id, e.side, e.amount,
                v.currency, COALESCE(v.fx_rate_micro, 0)
         FROM voucher_entry e JOIN voucher v ON v.id = e.voucher_id
         WHERE v.company_id = ?1 AND e.ledger_id = ?2
           AND v.cancelled_at IS NULL
           AND (?3 IS NULL OR v.date >= ?3)
           AND (?4 IS NULL OR v.date <= ?4)
         ORDER BY v.date, v.id, e.id",
    )?;
    let raw = stmt.query_map(params![company_id, ledger.id, from, to], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, Option<String>>(5)?,
            row.get::<_, i64>(6)?,
        ))
    })?;

    let mut running = opening;
    let mut out = Vec::new();
    for row in raw {
        let (date, number, voucher_id, side, amount, currency, rate_micro) = row?;
        let debit = if side == "debit" { amount } else { 0 };
        let credit = if side == "credit" { amount } else { 0 };
        running += debit - credit;
        out.push(StatementRow {
            date,
            number,
            particulars: contra_particulars(conn, voucher_id, ledger.id)?,
            currency: crate::fx::stamp(currency.as_deref(), rate_micro).unwrap_or_default(),
            debit,
            credit,
            running,
        });
    }

    Ok(LedgerStatement {
        ledger_name: ledger.name,
        period_start: from,
        period_end: to,
        opening,
        rows: out,
        closing: running,
    })
}

fn contra_particulars(conn: &Connection, voucher_id: i64, ledger_id: i64) -> Result<String> {
    let mut stmt = conn.prepare(
        "SELECT l.name FROM voucher_entry e JOIN ledger l ON l.id = e.ledger_id
         WHERE e.voucher_id = ?1 AND e.ledger_id != ?2 ORDER BY e.position",
    )?;
    let names = stmt.query_map(params![voucher_id, ledger_id], |row| {
        row.get::<_, String>(0)
    })?;
    Ok(names.collect::<rusqlite::Result<Vec<_>>>()?.join(", "))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfitAndLoss {
    pub period_start: String,
    pub period_end: String,
    pub income: Vec<LedgerBalance>,
    pub expense: Vec<LedgerBalance>,
    pub total_income: i64,
    pub total_expense: i64,
}

impl ProfitAndLoss {
    /// Positive = profit, negative = loss.
    pub fn profit(&self) -> i64 {
        self.total_income - self.total_expense
    }

    pub fn is_profit(&self) -> bool {
        self.profit() >= 0
    }
}

fn fiscal_period(company: &Company) -> Result<(String, String)> {
    fiscal_year_range(company)
}

pub fn profit_and_loss(
    conn: &Connection,
    company: &Company,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<ProfitAndLoss> {
    let (fy_start, fy_end) = fiscal_period(company)?;
    let start = date_from
        .filter(|s| !s.trim().is_empty())
        .map(dates::validate)
        .transpose()?
        .unwrap_or(fy_start);
    let end = date_to
        .filter(|s| !s.trim().is_empty())
        .map(dates::validate)
        .transpose()?
        .unwrap_or(fy_end);

    let balances = ledger_balances(conn, company.id, Some(&start), Some(&end), false)?;
    let income: Vec<LedgerBalance> = balances
        .iter()
        .filter(|b| b.nature == "income" && b.credit_movement() != 0)
        .cloned()
        .collect();
    let expense: Vec<LedgerBalance> = balances
        .iter()
        .filter(|b| b.nature == "expense" && b.debit_movement() != 0)
        .cloned()
        .collect();

    Ok(ProfitAndLoss {
        total_income: income.iter().map(|b| b.credit_movement()).sum(),
        total_expense: expense.iter().map(|b| b.debit_movement()).sum(),
        period_start: start,
        period_end: end,
        income,
        expense,
    })
}

/// One month of a columnar statement (the ends clipped to the stretch itself).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeriodSpan {
    /// `2026-04`: the month the column is about.
    pub label: String,
    pub from: String,
    pub to: String,
}

/// One ledger across the periods: an amount per column, and the whole stretch's total.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeriodRow {
    pub ledger_id: i64,
    pub name: String,
    pub group_name: String,
    /// Paise per period, aligned with [`PeriodColumns::periods`]. Income rows carry
    /// credits, expense rows debits -- the same reading the one-period statement gives,
    /// per column.
    pub amounts: Vec<i64>,
    pub total: i64,
}

/// The profit and loss month by month: the same statement, with a column per month.
///
/// A shop that wants to know whether March was better than April should not have to run
/// the statement twelve times and compare twelve screens. Each column is the ordinary
/// [`profit_and_loss`] over that month, so the columns and the whole-period statement
/// cannot disagree: they are the same arithmetic at different widths.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeriodColumns {
    pub period_start: String,
    pub period_end: String,
    pub periods: Vec<PeriodSpan>,
    pub income: Vec<PeriodRow>,
    pub expense: Vec<PeriodRow>,
    /// Income per period, aligned with `periods`.
    pub total_income: Vec<i64>,
    /// Expense per period, aligned with `periods`.
    pub total_expense: Vec<i64>,
    pub grand_income: i64,
    pub grand_expense: i64,
}

impl PeriodColumns {
    /// Positive = profit over the whole stretch.
    pub fn profit(&self) -> i64 {
        self.grand_income - self.grand_expense
    }

    pub fn is_profit(&self) -> bool {
        self.profit() >= 0
    }

    /// One column's profit: its income less its expense. `0` outside the stretch.
    pub fn period_profit(&self, index: usize) -> i64 {
        let income = self.total_income.get(index).copied().unwrap_or(0);
        let expense = self.total_expense.get(index).copied().unwrap_or(0);
        income - expense
    }
}

/// How many month-columns one stretch may hold at most. Beyond two years the columns
/// stop reading as comparisons and start reading as wallpaper: ask for a shorter
/// stretch, or run the whole-period statement.
const MAX_PERIOD_COLUMNS: i64 = 24;

pub fn period_columns(
    conn: &Connection,
    company: &Company,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<PeriodColumns> {
    let (fy_start, fy_end) = fiscal_period(company)?;
    let start = date_from
        .filter(|s| !s.trim().is_empty())
        .map(dates::validate)
        .transpose()?
        .unwrap_or(fy_start);
    let end = date_to
        .filter(|s| !s.trim().is_empty())
        .map(dates::validate)
        .transpose()?
        .unwrap_or(fy_end);
    if start > end {
        return Err(BookselfError::validation(
            "the period ends before it begins — pick the stretch the other way round",
        ));
    }

    let periods = period_spans(&start, &end)?;
    let count = periods.len();
    let mut income: Vec<PeriodRow> = Vec::new();
    let mut expense: Vec<PeriodRow> = Vec::new();
    let mut income_at: HashMap<i64, usize> = HashMap::new();
    let mut expense_at: HashMap<i64, usize> = HashMap::new();
    let mut total_income = vec![0; count];
    let mut total_expense = vec![0; count];
    for (index, span) in periods.iter().enumerate() {
        let pnl = profit_and_loss(conn, company, Some(&span.from), Some(&span.to))?;
        total_income[index] = pnl.total_income;
        total_expense[index] = pnl.total_expense;
        for balance in &pnl.income {
            let row = period_row_at(&mut income, &mut income_at, balance, count);
            row.amounts[index] = balance.credit_movement();
        }
        for balance in &pnl.expense {
            let row = period_row_at(&mut expense, &mut expense_at, balance, count);
            row.amounts[index] = balance.debit_movement();
        }
    }
    for row in income.iter_mut().chain(expense.iter_mut()) {
        row.total = row.amounts.iter().sum();
    }

    Ok(PeriodColumns {
        grand_income: total_income.iter().sum(),
        grand_expense: total_expense.iter().sum(),
        period_start: start,
        period_end: end,
        periods,
        income,
        expense,
        total_income,
        total_expense,
    })
}

/// The row for a ledger, made on first sight: the statement reads in the order the
/// months first touched each account, which is also the order the whole-period
/// statement meets them in.
fn period_row_at<'a>(
    rows: &'a mut Vec<PeriodRow>,
    at: &mut HashMap<i64, usize>,
    balance: &LedgerBalance,
    count: usize,
) -> &'a mut PeriodRow {
    if let Some(&index) = at.get(&balance.ledger_id) {
        return &mut rows[index];
    }
    at.insert(balance.ledger_id, rows.len());
    rows.push(PeriodRow {
        ledger_id: balance.ledger_id,
        name: balance.name.clone(),
        group_name: balance.group_name.clone(),
        amounts: vec![0; count],
        total: 0,
    });
    rows.last_mut().expect("just pushed")
}

/// Split a stretch into its months, clipping the first and last to the stretch itself:
/// a period that opens mid-April has an April column beginning on the opening day,
/// not on the first.
fn period_spans(start: &str, end: &str) -> Result<Vec<PeriodSpan>> {
    let (start_year, start_month) = year_month(start);
    let (end_year, end_month) = year_month(end);
    let months = (end_year - start_year) * 12 + i64::from(end_month) - i64::from(start_month) + 1;
    if months > MAX_PERIOD_COLUMNS {
        return Err(BookselfError::validation(format!(
            "that stretch is {months} months wide — columnar reads two years at a time; pick a shorter stretch"
        )));
    }
    let mut spans = Vec::new();
    let (mut year, mut month) = (start_year, start_month);
    while (year, month) <= (end_year, end_month) {
        let first = format!("{year:04}-{month:02}-01");
        let last = format!(
            "{year:04}-{month:02}-{:02}",
            dates::days_in_month(year, month)
        );
        spans.push(PeriodSpan {
            label: format!("{year:04}-{month:02}"),
            from: if first.as_str() > start {
                first
            } else {
                start.to_string()
            },
            to: if last.as_str() < end {
                last
            } else {
                end.to_string()
            },
        });
        month += 1;
        if month > 12 {
            month = 1;
            year += 1;
        }
    }
    Ok(spans)
}

/// The year and month of a validated date (`2026-04-01` -> `(2026, 4)`). The caller has
/// already run the date past [`dates::validate`], so the slices cannot miss.
fn year_month(date: &str) -> (i64, u32) {
    let year = date[..4].parse::<i64>().unwrap_or(0);
    let month = date[5..7].parse::<u32>().unwrap_or(0);
    (year, month)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceSheet {
    pub as_of: String,
    pub assets: Vec<LedgerBalance>,
    pub liabilities: Vec<LedgerBalance>,
    pub total_assets: i64,
    pub total_liabilities: i64,
    pub profit: i64,
}

impl BalanceSheet {
    pub fn total_liabilities_with_profit(&self) -> i64 {
        self.total_liabilities + self.profit
    }

    pub fn balanced(&self) -> bool {
        self.total_assets == self.total_liabilities_with_profit()
    }
}

pub fn balance_sheet(
    conn: &Connection,
    company: &Company,
    as_of: Option<&str>,
) -> Result<BalanceSheet> {
    let (fy_start, _) = fiscal_period(company)?;
    let as_of = match as_of {
        Some(value) if !value.trim().is_empty() => dates::validate(value)?,
        _ => dates::today(),
    };

    let balances = ledger_balances(conn, company.id, None, Some(&as_of), true)?;
    let mut assets = Vec::new();
    let mut liabilities = Vec::new();
    for balance in balances {
        if balance.net() == 0 {
            continue;
        }
        match balance.nature.as_str() {
            "asset" => assets.push(balance),
            "liability" | "equity" => liabilities.push(balance),
            _ => {}
        }
    }

    let pnl = profit_and_loss(conn, company, Some(&fy_start), Some(&as_of))?;
    Ok(BalanceSheet {
        total_assets: assets.iter().map(|b| b.net()).sum(),
        total_liabilities: liabilities.iter().map(|b| -b.net()).sum(),
        profit: pnl.profit(),
        as_of,
        assets,
        liabilities,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GstSummary {
    pub period_start: String,
    pub period_end: String,
    pub output: Vec<LedgerBalance>,
    pub input: Vec<LedgerBalance>,
    pub total_output: i64,
    pub total_input: i64,
}

impl GstSummary {
    /// Positive = pay to the government, negative = credit carried forward.
    pub fn net_payable(&self) -> i64 {
        self.total_output - self.total_input
    }
}

pub fn gst_summary(
    conn: &Connection,
    company: &Company,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<GstSummary> {
    let (fy_start, fy_end) = fiscal_period(company)?;
    let start = date_from
        .filter(|s| !s.trim().is_empty())
        .map(dates::validate)
        .transpose()?
        .unwrap_or(fy_start);
    let end = date_to
        .filter(|s| !s.trim().is_empty())
        .map(dates::validate)
        .transpose()?
        .unwrap_or(fy_end);

    let balances = ledger_balances(conn, company.id, Some(&start), Some(&end), false)?;
    let duty: Vec<LedgerBalance> = balances
        .into_iter()
        .filter(|b| b.group_name == crate::chart::GROUP_DUTIES && b.net() != 0)
        .collect();

    let output: Vec<LedgerBalance> = duty
        .iter()
        .filter(|b| b.name.to_ascii_lowercase().contains("output"))
        .cloned()
        .collect();
    let input: Vec<LedgerBalance> = duty
        .iter()
        .filter(|b| b.name.to_ascii_lowercase().contains("input"))
        .cloned()
        .collect();

    if output.is_empty() && input.is_empty() {
        return Err(BookselfError::validation(format!(
            "no GST entries found between {start} and {end}. \
             Post a sale or purchase with a GST rate above zero."
        )));
    }

    Ok(GstSummary {
        total_output: output.iter().map(|b| -b.net()).sum(),
        total_input: input.iter().map(|b| b.net()).sum(),
        period_start: start,
        period_end: end,
        output,
        input,
    })
}

/// Dashboard figures for the desktop home screen.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub vouchers: i64,
    pub ledgers: i64,
    pub trial_balance_ok: bool,
    pub total_debit: i64,
    pub total_credit: i64,
    pub cash_and_bank: i64,
    pub receivables: i64,
    pub payables: i64,
    /// What settling bills at other rates has left on the Exchange Difference ledger: the
    /// gain when it is a credit balance (positive), the loss when it is a debit one
    /// (negative). `None` means the shop has never settled a bill written in another
    /// currency -- a zero card on every new shop would only raise a question it cannot
    /// answer (docs/forex-scope.md, F4).
    pub exchange_difference: Option<i64>,
}

pub fn snapshot(conn: &Connection, company: &Company) -> Result<Snapshot> {
    // One pass, not two. The trial balance is these same balances with the empty rows dropped,
    // and its two totals are simply what the rows add up to -- so reading the whole book a
    // second time to learn them made the dashboard cost twice what it needs to. A row that nets
    // to zero adds nothing to either total, which is why leaving those rows in changes no figure.
    let balances = ledger_balances(conn, company.id, None, None, true)?;
    let mut total_debit = 0;
    let mut total_credit = 0;
    for balance in &balances {
        total_debit += balance.debit_balance();
        total_credit += balance.credit_balance();
    }

    let sum_for = |group: &str| -> i64 {
        balances
            .iter()
            .filter(|b| b.group_name == group)
            .map(|b| b.net())
            .sum()
    };

    Ok(Snapshot {
        vouchers: voucher::count(conn, company.id)?,
        ledgers: ledger::list(conn, company.id, None)?.len() as i64,
        trial_balance_ok: total_debit == total_credit,
        total_debit,
        total_credit,
        cash_and_bank: sum_for("Cash-in-Hand") + sum_for("Bank Accounts"),
        receivables: sum_for("Sundry Debtors"),
        payables: -sum_for("Sundry Creditors"),
        // A gain is income -- a credit balance, which `net` reports as negative -- so the
        // sign is flipped once, here, and the screen never has to know that.
        exchange_difference: balances
            .iter()
            .find(|b| b.name == crate::fx::EXCHANGE_DIFFERENCE)
            .map(|b| -b.net()),
    })
}

// ---------------------------------------------------------------------------
// outstanding: what is still owed, and how long it has been owed
// ---------------------------------------------------------------------------

/// The buckets an outstanding rupee falls into, by how long it has been outstanding.
///
/// Five, because that is what a shop chases by: a month, two, a quarter, half a year, and
/// anything older than that is a conversation. The labels are numbers, so they read the same
/// in every language.
pub const AGEING_BUCKETS: [(&str, i64, i64); 5] = [
    ("0-30", 0, 30),
    ("31-60", 31, 60),
    ("61-90", 61, 90),
    ("91-180", 91, 180),
    ("180+", 181, i64::MAX),
];

/// Which side of the books is being aged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgeingSide {
    /// What customers still owe the shop.
    Receivable,
    /// What the shop still owes its suppliers.
    Payable,
}

impl AgeingSide {
    /// The group of ledgers this side ages.
    pub fn group(self) -> &'static str {
        match self {
            Self::Receivable => crate::chart::GROUP_DEBTORS,
            Self::Payable => crate::chart::GROUP_CREDITORS,
        }
    }

    /// The side that increases the balance: a customer's invoice is a debit, a supplier's bill
    /// is a credit.
    pub fn charge(self) -> Side {
        match self {
            Self::Receivable => Side::Debit,
            Self::Payable => Side::Credit,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Receivable => "receivable",
            Self::Payable => "payable",
        }
    }
}

/// One party's outstanding, split by how old each open rupee is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgeingRow {
    pub party: String,
    /// The party's outstanding on this side: the sum of the buckets. A negative figure is
    /// money the party has paid in advance -- it is owed back, and it sits in the first
    /// bucket because it is not old, it is simply not ours.
    pub total: i64,
    /// One figure per [`AGEING_BUCKETS`] entry, in the same order.
    pub buckets: Vec<i64>,
}

impl AgeingRow {
    /// The bucket a figure belongs in, by the age in days.
    fn bucket_for(days: i64) -> usize {
        bucket_for_age(days)
    }
}

/// The band an age in days falls in, as an index into [`AGEING_BUCKETS`].
///
/// The party ageing and the stock ageing ask the same question of the same bands, so the
/// answer is worked out once: an old rupee and an old sack are both "180+" days old.
fn bucket_for_age(days: i64) -> usize {
    AGEING_BUCKETS
        .iter()
        .position(|(_, from, to)| days >= *from && days <= *to)
        .unwrap_or(AGEING_BUCKETS.len() - 1)
}

/// The band names, in the order every ageing sheet reads them.
fn ageing_bucket_names() -> Vec<String> {
    AGEING_BUCKETS
        .iter()
        .map(|(label, _, _)| (*label).to_string())
        .collect()
}

/// `part` of `whole`, in basis points, rounded half-up and keeping the sign.
///
/// A margin can be below zero and has to say so, so the rounding has to work on both sides
/// of it; a share of nothing is zero rather than an error.
/// `part` of `whole` of a value, rounded half-up: what a share of a shelf is worth.
///
/// A return comes back at the average the goods were carrying when they went out, and that
/// average is the shelf's value over its quantity -- this is that division, for money.
fn share_of(value: i64, part: i64, whole: i64) -> i64 {
    if part <= 0 || whole <= 0 {
        return 0;
    }
    let numerator = i128::from(value) * i128::from(part);
    let denominator = i128::from(whole);
    let rounded = if numerator >= 0 {
        (numerator + denominator / 2) / denominator
    } else {
        (numerator - denominator / 2) / denominator
    };
    rounded as i64
}

fn share_bp(part: i64, whole: i64) -> i64 {
    if whole <= 0 {
        return 0;
    }
    let numerator = i128::from(part) * 10_000;
    let denominator = i128::from(whole);
    let rounded = if numerator >= 0 {
        (numerator + denominator / 2) / denominator
    } else {
        (numerator - denominator / 2) / denominator
    };
    rounded as i64
}

/// What one side of the books owes or is owed, aged as at a date.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ageing {
    /// The day the ages are counted from. A bill after this day is not outstanding yet.
    pub as_on: String,
    pub side: AgeingSide,
    pub buckets: Vec<String>,
    /// One row per party with something outstanding, biggest first.
    pub rows: Vec<AgeingRow>,
    /// The column totals, in the same order as [`Ageing::buckets`].
    pub totals: Vec<i64>,
    /// The sum of the rows, which is the sum of the totals.
    pub total: i64,
}

impl Ageing {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// What is outstanding on one side of the books, aged by FIFO from the oldest open item.
///
/// The books hold no bill-wise reference for a party -- a receipt is a credit to the ledger,
/// not to an invoice -- so the oldest bill is settled first, which is what a shopkeeper means
/// by "which of his bills is still open" and what every ageing report in the world does. A
/// party in advance shows a negative figure in the first bucket: nothing is outstanding, and
/// the money is owed back to them.
pub fn ageing(
    conn: &Connection,
    company: &Company,
    side: AgeingSide,
    as_on: Option<&str>,
) -> Result<Ageing> {
    let as_on = match as_on {
        Some(value) if !value.trim().is_empty() => dates::validate(value)?,
        _ => dates::today(),
    };

    // The opening balance is dated the day the books open: it is as old as the books.
    let (opened, _) = fiscal_year_range(company)?;

    let mut parties = conn.prepare(
        "SELECT l.id, l.name, l.opening_balance
         FROM ledger l JOIN account_group g ON g.id = l.group_id
         WHERE l.company_id = ?1 AND g.name = ?2
         ORDER BY l.name",
    )?;
    let rows = parties.query_map(params![company.id, side.group()], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (ledger_id, party, opening) = row?;
        let mut open: Vec<(String, i64)> = Vec::new();
        // A positive opening balance is a debit, so on the payable side it is money already
        // paid in advance -- it opens below the zero line, exactly like an advance does.
        let opened_amount = if side == AgeingSide::Receivable {
            opening
        } else {
            -opening
        };
        if opened_amount != 0 {
            open.push((opened.clone(), opened_amount));
        }

        // `CROSS JOIN` is not decoration: it pins the order the two tables are read in, and the
        // order SQLite picks on its own here is the wrong one. This query runs once per party, so
        // asked the other way round it walks the company's whole book for every party -- the
        // report then costs the square of the shop. At fifty thousand vouchers that was two
        // hundred and forty seconds; ten times the book would have been over an hour. Reading the
        // party's own entries first is a handful of rows per party, the same answer in the same
        // order, and the sort is over those rows and not over the book.
        let mut stmt = conn.prepare(
            "SELECT v.date, e.side, e.amount
             FROM voucher_entry e CROSS JOIN voucher v ON v.id = e.voucher_id
             WHERE e.ledger_id = ?2 AND v.company_id = ?1
               AND v.cancelled_at IS NULL AND v.date <= ?3
             ORDER BY v.date, v.id, e.id",
        )?;
        let entries = stmt.query_map(params![company.id, ledger_id, as_on], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;

        for entry in entries {
            let (date, entry_side, amount) = entry?;
            let charging = if entry_side == side.charge().as_str() {
                amount
            } else {
                -amount
            };
            if charging >= 0 {
                if charging > 0 {
                    open.push((date, charging));
                }
                continue;
            }
            // A payment: it settles the oldest open item first, and the rest of it carries on
            // to the next one -- which is what "oldest bill first" means when a party pays a
            // round figure against three bills.
            let mut left = -charging;
            while left > 0 && !open.is_empty() {
                let (_, oldest) = &mut open[0];
                if *oldest > left {
                    *oldest -= left;
                    left = 0;
                } else {
                    left -= *oldest;
                    open.remove(0);
                }
            }
            // Money still left over is an advance, and it is not old: it sits in the first
            // bucket, below the zero line.
            if left > 0 {
                open.push((as_on.clone(), -left));
            }
        }

        let mut buckets = vec![0i64; AGEING_BUCKETS.len()];
        for (date, amount) in &open {
            let days = dates::days_between(date, &as_on)?;
            let index = if *amount < 0 {
                0
            } else {
                AgeingRow::bucket_for(days.max(0))
            };
            buckets[index] += amount;
        }
        let total: i64 = buckets.iter().sum();
        if buckets.iter().any(|value| *value != 0) {
            out.push(AgeingRow {
                party,
                total,
                buckets,
            });
        }
    }

    // Biggest first: the party a shop should ring first is at the top of the list.
    out.sort_by(|left, right| {
        right
            .total
            .cmp(&left.total)
            .then_with(|| left.party.cmp(&right.party))
    });

    let mut totals = vec![0i64; AGEING_BUCKETS.len()];
    for row in &out {
        for (index, value) in row.buckets.iter().enumerate() {
            totals[index] += value;
        }
    }
    let total = totals.iter().sum();

    Ok(Ageing {
        as_on,
        side,
        buckets: AGEING_BUCKETS
            .iter()
            .map(|(label, _, _)| (*label).to_string())
            .collect(),
        rows: out,
        totals,
        total,
    })
}

/// What is outstanding on both sides of the books, aged as at one day.
///
/// One screen and one file, because the question a shopkeeper asks is one question: who owes
/// me, and whom do I owe, and how long has each been sitting there.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outstanding {
    pub as_on: String,
    pub receivable: Ageing,
    pub payable: Ageing,
}

impl Outstanding {
    pub fn is_empty(&self) -> bool {
        self.receivable.is_empty() && self.payable.is_empty()
    }
}

/// Both sides at once -- [`ageing`], run twice.
pub fn outstanding(
    conn: &Connection,
    company: &Company,
    as_on: Option<&str>,
) -> Result<Outstanding> {
    let receivable = ageing(conn, company, AgeingSide::Receivable, as_on)?;
    let as_on = receivable.as_on.clone();
    let payable = ageing(conn, company, AgeingSide::Payable, Some(as_on.as_str()))?;
    Ok(Outstanding {
        as_on,
        receivable,
        payable,
    })
}

/// Convenience: which side a ledger balance sits on for display ("Dr"/"Cr").
pub fn side_label(net: i64) -> (&'static str, i64) {
    if net >= 0 {
        ("Dr", net)
    } else {
        ("Cr", -net)
    }
}

/// Whether an entry's side is debit — small helper kept for symmetry in the UI layer.
pub fn is_debit(side: Side) -> bool {
    side == Side::Debit
}

// ---------------------------------------------------------------------------
// Ratios: what the trial balance means, in six numbers
// ---------------------------------------------------------------------------

/// Which ratio a row is. The engine names it; the window words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RatioKey {
    GrossMargin,
    NetMargin,
    CurrentRatio,
    QuickRatio,
    DebtorDays,
    CreditorDays,
}

impl RatioKey {
    /// Every ratio, in the order the screen reads them.
    pub const ALL: [RatioKey; 6] = [
        RatioKey::GrossMargin,
        RatioKey::NetMargin,
        RatioKey::CurrentRatio,
        RatioKey::QuickRatio,
        RatioKey::DebtorDays,
        RatioKey::CreditorDays,
    ];

    /// Stable identifier: what the JSON carries and the i18n table labels.
    pub fn name(self) -> &'static str {
        match self {
            Self::GrossMargin => "gross_margin",
            Self::NetMargin => "net_margin",
            Self::CurrentRatio => "current_ratio",
            Self::QuickRatio => "quick_ratio",
            Self::DebtorDays => "debtor_days",
            Self::CreditorDays => "creditor_days",
        }
    }

    /// The words a CSV gets. The window uses [`RatioKey::name`] and its own table.
    pub fn label(self) -> &'static str {
        match self {
            Self::GrossMargin => "Gross margin",
            Self::NetMargin => "Net margin",
            Self::CurrentRatio => "Current ratio",
            Self::QuickRatio => "Quick ratio",
            Self::DebtorDays => "Debtor days",
            Self::CreditorDays => "Creditor days",
        }
    }

    /// How the number is read.
    pub fn unit(self) -> RatioUnit {
        match self {
            Self::GrossMargin | Self::NetMargin => RatioUnit::Percent,
            Self::CurrentRatio | Self::QuickRatio => RatioUnit::Times,
            Self::DebtorDays | Self::CreditorDays => RatioUnit::Days,
        }
    }
}

/// How a ratio's number is read: a percentage in basis points (1,800 = 18.00%), a
/// multiple in hundredths (203 = 2.03), or a count of days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RatioUnit {
    Percent,
    Times,
    Days,
}

/// One ratio, with the two figures it came from so a shopkeeper can check it by hand.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RatioItem {
    pub key: RatioKey,
    pub unit: RatioUnit,
    /// The number, already rounded. `None` when the divisor was zero: "not computable"
    /// is honest, a fake zero is not.
    pub value: Option<i64>,
    pub numerator: i64,
    pub denominator: i64,
}

/// Six ratios over a period.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ratios {
    pub period_start: String,
    pub period_end: String,
    pub items: Vec<RatioItem>,
}

/// Round `num * scale / den` to the nearest whole number, or `None` when `den` is zero.
fn scaled(num: i64, den: i64, scale: i64) -> Option<i64> {
    if den == 0 {
        return None;
    }
    let num = i128::from(num) * i128::from(scale);
    let den = i128::from(den);
    let negative = (num < 0) != (den < 0);
    let magnitude = (num.abs() + den.abs() / 2) / den.abs();
    let magnitude = i64::try_from(magnitude).unwrap_or(i64::MAX);
    Some(if negative { -magnitude } else { magnitude })
}

/// The groups that make up working capital. The chart is flat, so the roll-up is a list
/// of names rather than a walk up a tree.
const CURRENT_ASSET_GROUPS: [&str; 5] = [
    "Cash-in-Hand",
    "Bank Accounts",
    "Sundry Debtors",
    "Stock-in-Hand",
    "Loans & Advances (Asset)",
];
const CURRENT_LIABILITY_GROUPS: [&str; 4] = [
    "Sundry Creditors",
    "Duties & Taxes",
    "Provisions",
    "Bank OD A/c",
];

/// Six ratios, read off the profit and loss account and the balance sheet.
///
/// Nothing here is a new source of truth: sales and purchases are the period's movement
/// on the sales and purchase groups, working capital is the closing balance of the groups
/// above, and the profit is [`profit_and_loss`]'s own. A divisor of zero gives `None`,
/// which the screen prints as a dash instead of inventing a number.
pub fn ratios(
    conn: &Connection,
    company: &Company,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<Ratios> {
    let pnl = profit_and_loss(conn, company, date_from, date_to)?;
    let start = pnl.period_start.clone();
    let end = pnl.period_end.clone();
    let balances = ledger_balances(conn, company.id, Some(&start), Some(&end), false)?;
    let sheet = balance_sheet(conn, company, Some(&end))?;

    let movement = |group: &str| -> i64 {
        balances
            .iter()
            .filter(|balance| balance.group_name == group)
            .map(|balance| match balance.nature.as_str() {
                "income" => balance.credit_movement(),
                _ => balance.debit_movement(),
            })
            .sum()
    };
    let sales = movement("Sales Accounts");
    let purchases = movement("Purchase Accounts");

    let closing = |group: &str| -> i64 {
        sheet
            .assets
            .iter()
            .chain(sheet.liabilities.iter())
            .filter(|balance| balance.group_name == group)
            .map(|balance| balance.net())
            .sum()
    };
    let current_assets: i64 = CURRENT_ASSET_GROUPS
        .iter()
        .map(|group| closing(group))
        .sum();
    let current_liabilities: i64 = -CURRENT_LIABILITY_GROUPS
        .iter()
        .map(|group| closing(group))
        .sum::<i64>();
    let stock = closing("Stock-in-Hand");
    let receivables = closing(crate::chart::GROUP_DEBTORS);
    let payables = -closing(crate::chart::GROUP_CREDITORS);
    let profit = pnl.profit();

    let item = |key: RatioKey, numerator: i64, denominator: i64| -> RatioItem {
        let (scale, unit) = match key.unit() {
            RatioUnit::Percent => (10_000, RatioUnit::Percent),
            RatioUnit::Times => (100, RatioUnit::Times),
            RatioUnit::Days => (365, RatioUnit::Days),
        };
        RatioItem {
            key,
            unit,
            value: scaled(numerator, denominator, scale),
            numerator,
            denominator,
        }
    };

    Ok(Ratios {
        period_start: start,
        period_end: end,
        items: vec![
            item(RatioKey::GrossMargin, sales - purchases, sales),
            item(RatioKey::NetMargin, profit, sales),
            item(RatioKey::CurrentRatio, current_assets, current_liabilities),
            item(
                RatioKey::QuickRatio,
                current_assets - stock,
                current_liabilities,
            ),
            item(RatioKey::DebtorDays, receivables, sales),
            item(RatioKey::CreditorDays, payables, purchases),
        ],
    })
}

// ---------------------------------------------------------------------------
// Cash flow: where the money came from and where it went
// ---------------------------------------------------------------------------

/// The three sections a cash flow statement is read in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CashClass {
    Operating,
    Investing,
    Financing,
}

impl CashClass {
    /// Every section, in the order the statement reads them.
    pub const ALL: [CashClass; 3] = [
        CashClass::Operating,
        CashClass::Investing,
        CashClass::Financing,
    ];

    /// Stable identifier: what the JSON carries and the i18n table labels.
    pub fn name(self) -> &'static str {
        match self {
            Self::Operating => "operating",
            Self::Investing => "investing",
            Self::Financing => "financing",
        }
    }

    /// The words the statement heads a section with.
    pub fn label(self) -> &'static str {
        match self {
            Self::Operating => "Operating activities",
            Self::Investing => "Investing activities",
            Self::Financing => "Financing activities",
        }
    }
}

/// Which section a group's money belongs in.
///
/// Three groups move money without trading: fixed assets and investments are
/// investing, capital and borrowings are financing. Everything else -- debtors,
/// creditors, stock, duties, income and expense -- is the trading cycle, so it is
/// operating. One function decides this, so the screen, the CSV and the JSON cannot
/// disagree about where a line went.
pub fn cash_class_for_group(group: &str) -> CashClass {
    match group {
        "Fixed Assets" | "Investments" => CashClass::Investing,
        "Capital Account" | "Loans (Liability)" => CashClass::Financing,
        _ => CashClass::Operating,
    }
}

/// One line of the statement: a ledger, its group, and what it did to the cash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashFlowItem {
    pub ledger: String,
    pub group: String,
    /// Signed paise; positive means money came in.
    pub amount: i64,
}

/// One section of the statement, with the total of its own lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashFlowSection {
    pub class: CashClass,
    pub items: Vec<CashFlowItem>,
    pub total: i64,
}

/// Cash and bank over a period: what it was, what moved it, what it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashFlow {
    pub period_start: String,
    pub period_end: String,
    /// Cash and bank the day before the period opened, in paise.
    pub opening: i64,
    /// Always three, in reading order, even when a section is empty.
    pub sections: Vec<CashFlowSection>,
    /// The three section totals added up: what the cash and bank ledgers did.
    pub net_change: i64,
    pub closing: i64,
}

impl CashFlow {
    /// The total of one section; zero when the section has nothing in it.
    pub fn total_for(&self, class: CashClass) -> i64 {
        self.sections
            .iter()
            .find(|section| section.class == class)
            .map(|section| section.total)
            .unwrap_or(0)
    }

    /// Opening plus the three sections is the closing balance, and the sections add up
    /// to the net change. Both hold by construction, which is the point: a statement
    /// that does not reconcile is a statement nobody should send anywhere.
    pub fn reconciles(&self) -> bool {
        let sections: i64 = self.sections.iter().map(|section| section.total).sum();
        self.opening + self.net_change == self.closing && sections == self.net_change
    }
}

/// Money that moved, keyed by (section, ledger): the group the ledger sits in and what
/// it did to the cash. A named type so the shape is readable and clippy stays quiet.
type Moved = std::collections::HashMap<(CashClass, String), (String, i64)>;

/// Is this group's money already cash? Cash and bank are where the statement *arrives*,
/// not where it starts, so their own lines are not a cash flow.
fn is_cash_or_bank(group: &str) -> bool {
    group == crate::chart::GROUP_CASH || group == crate::chart::GROUP_BANK
}

/// Cash and bank over a period, read off the vouchers that moved them.
///
/// The method is the one an accountant uses with a bank statement in hand: take every
/// voucher that touched cash or bank, and look at the *other* side of it. That other
/// line says why the money moved, and its group says which section it belongs in. A
/// voucher whose both sides are cash or bank (a contra) moved money between two pockets
/// of the same pocket, so it is left out -- correctly, and without a special case: it
/// has no outside line to read.
///
/// Every voucher in the window is loaded with its lines, which is milliseconds for the
/// books this beta is built for and is a month-end read rather than a per-keystroke one.
/// If a shop's year ever grows past a few thousand vouchers, the same classification
/// belongs in one aggregate SQL pass; the shape above is what that pass has to produce.
pub fn cash_flow(
    conn: &Connection,
    company: &Company,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<CashFlow> {
    let (fy_start, fy_end) = fiscal_period(company)?;
    let start = date_from
        .filter(|s| !s.trim().is_empty())
        .map(dates::validate)
        .transpose()?
        .unwrap_or(fy_start);
    let end = date_to
        .filter(|s| !s.trim().is_empty())
        .map(dates::validate)
        .transpose()?
        .unwrap_or(fy_end);

    // Where the cash stood the day before the period opened.
    let day_before = dates::previous_day(&start)?;
    let opening: i64 = ledger_balances(conn, company.id, None, Some(&day_before), true)?
        .iter()
        .filter(|balance| is_cash_or_bank(&balance.group_name))
        .map(|balance| balance.net())
        .sum();

    // Where every ledger sits, so a line can be read by its group.
    let ledgers = ledger_balances(conn, company.id, None, None, false)?;
    let mut group_of: std::collections::HashMap<i64, (String, String)> =
        std::collections::HashMap::new();
    for balance in &ledgers {
        group_of.insert(
            balance.ledger_id,
            (balance.name.clone(), balance.group_name.clone()),
        );
    }

    let vouchers = voucher::list(
        conn,
        company.id,
        &VoucherFilter {
            kind: None,
            date_from: Some(&start),
            date_to: Some(&end),
            limit: None,
            include_cancelled: false,
        },
    )?;

    // Money that moved, keyed by (section, ledger), carrying the group for the screen.
    let mut moved: Moved = std::collections::HashMap::new();
    for posted in &vouchers {
        let touches_cash = posted.entries.iter().any(|entry| {
            group_of
                .get(&entry.ledger_id)
                .map(|(_, group)| is_cash_or_bank(group))
                .unwrap_or(false)
        });
        if !touches_cash {
            continue;
        }
        for entry in &posted.entries {
            let Some((name, group)) = group_of.get(&entry.ledger_id) else {
                continue;
            };
            if is_cash_or_bank(group) {
                continue;
            }
            let signed = match entry.side {
                Side::Debit => entry.amount,
                Side::Credit => -entry.amount,
            };
            // A voucher balances, so the cash side is the mirror image of this line.
            let line = moved
                .entry((cash_class_for_group(group), name.clone()))
                .or_insert_with(|| (group.clone(), 0));
            line.1 -= signed;
        }
    }

    let mut sections = Vec::new();
    let mut net_change: i64 = 0;
    for class in CashClass::ALL {
        let mut items: Vec<CashFlowItem> = moved
            .iter()
            .filter(|((bucket, _), _)| *bucket == class)
            .map(|((_, ledger), (group, amount))| CashFlowItem {
                ledger: ledger.clone(),
                group: group.clone(),
                amount: *amount,
            })
            .filter(|item| item.amount != 0)
            .collect();
        items.sort_by(|a, b| a.ledger.cmp(&b.ledger));
        let total: i64 = items.iter().map(|item| item.amount).sum();
        net_change += total;
        sections.push(CashFlowSection {
            class,
            items,
            total,
        });
    }

    Ok(CashFlow {
        period_start: start,
        period_end: end,
        opening,
        sections,
        net_change,
        closing: opening + net_change,
    })
}

// ---------------------------------------------------------------------------
// Funds flow: sources and uses of working capital
// ---------------------------------------------------------------------------

/// Working capital: what the business owns and owes in the short run, cash included.
///
/// These are the accounts a funds flow statement deliberately leaves out of its two
/// columns -- the statement explains the *change* in this number, so the number itself
/// is the answer, not one of the workings.
const FUNDS_CURRENT_GROUPS: [&str; 9] = [
    crate::chart::GROUP_CASH,
    crate::chart::GROUP_BANK,
    "Sundry Debtors",
    "Stock-in-Hand",
    "Loans & Advances (Asset)",
    "Sundry Creditors",
    "Duties & Taxes",
    "Provisions",
    "Bank OD A/c",
];

/// Is this group long-term? Capital, borrowings, fixed assets and investments are the
/// four that move funds; everything else is working capital.
fn is_long_term_group(group: &str) -> bool {
    matches!(
        group,
        "Capital Account" | "Loans (Liability)" | "Fixed Assets" | "Investments"
    )
}

/// One line of the statement: a ledger, its group, and its effect on funds.
///
/// Signed: positive money came into the funds, negative money left them. A source is a
/// positive line, an application a negative one, and the screen decides which column to
/// draw it in -- the engine does not write the same rupee twice with two signs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FundsItem {
    pub ledger: String,
    pub group: String,
    pub amount: i64,
}

/// Sources and uses of working capital over a period.
///
/// The arithmetic, so a reader can check the statement instead of trusting it. Assets
/// equal liabilities plus capital plus profit, so splitting every account into long-term
/// and short-term gives
///
/// ```text
/// (long-term liabilities + capital + profit) - (long-term assets) = working capital
/// ```
///
/// and therefore
///
/// ```text
/// sources - applications = closing working capital - opening working capital
/// ```
///
/// Every long-term account contributes `credits - debits` to the sources side: capital
/// paid in, a loan taken and a fixed asset sold are all credits and all bring funds in;
/// a fixed asset bought and a loan repaid are debits and take funds out. The period's
/// profit brings funds in too, which is why it is a source even though no voucher
/// mentions it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FundsFlow {
    pub period_start: String,
    pub period_end: String,
    pub opening_working_capital: i64,
    pub closing_working_capital: i64,
    /// The period's profit, the first source: trading brought this in.
    pub profit: i64,
    /// Lines that brought funds in, each with a positive amount, sorted by ledger.
    pub sources: Vec<FundsItem>,
    /// Lines that took funds out, each with a negative amount, sorted by ledger.
    pub applications: Vec<FundsItem>,
    pub total_sources: i64,
    pub total_applications: i64,
    /// Sources less applications: what working capital had to absorb.
    pub net_change: i64,
}

impl FundsFlow {
    /// Sources less applications is the change in working capital. If this ever fails,
    /// the statement is lying about where the money went, so it is asserted rather than
    /// assumed.
    pub fn reconciles(&self) -> bool {
        self.net_change == self.closing_working_capital - self.opening_working_capital
    }
}

/// Working capital on a date: the short-term accounts, cash and bank included.
pub fn working_capital(conn: &Connection, company_id: i64, as_of: &str) -> Result<i64> {
    Ok(ledger_balances(conn, company_id, None, Some(as_of), true)?
        .iter()
        .filter(|balance| FUNDS_CURRENT_GROUPS.contains(&balance.group_name.as_str()))
        .map(|balance| balance.net())
        .sum())
}

/// Sources and uses of working capital over a period.
pub fn funds_flow(
    conn: &Connection,
    company: &Company,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<FundsFlow> {
    let (fy_start, fy_end) = fiscal_period(company)?;
    let start = date_from
        .filter(|s| !s.trim().is_empty())
        .map(dates::validate)
        .transpose()?
        .unwrap_or(fy_start);
    let end = date_to
        .filter(|s| !s.trim().is_empty())
        .map(dates::validate)
        .transpose()?
        .unwrap_or(fy_end);

    let day_before = dates::previous_day(&start)?;
    let opening_working_capital = working_capital(conn, company.id, &day_before)?;
    let closing_working_capital = working_capital(conn, company.id, &end)?;
    let profit = profit_and_loss(conn, company, Some(&start), Some(&end))?.profit();

    // Only the long-term accounts appear as lines: a source or an application is money
    // crossing the line between long-term and short-term, so a working-capital account
    // moving is the *result*, never one of the reasons.
    let balances = ledger_balances(conn, company.id, Some(&start), Some(&end), false)?;
    let mut sources = Vec::new();
    let mut applications = Vec::new();
    for balance in &balances {
        if !is_long_term_group(&balance.group_name) {
            continue;
        }
        let contribution = balance.credits - balance.debits;
        if contribution == 0 {
            continue;
        }
        let item = FundsItem {
            ledger: balance.name.clone(),
            group: balance.group_name.clone(),
            amount: contribution,
        };
        if contribution > 0 {
            sources.push(item);
        } else {
            applications.push(item);
        }
    }
    sources.sort_by(|a, b| a.ledger.cmp(&b.ledger));
    applications.sort_by(|a, b| a.ledger.cmp(&b.ledger));

    let drawn: i64 = sources.iter().map(|item| item.amount).sum();
    let spent: i64 = applications.iter().map(|item| item.amount).sum();
    let total_sources = profit + drawn;
    let total_applications = -spent;

    Ok(FundsFlow {
        period_start: start,
        period_end: end,
        opening_working_capital,
        closing_working_capital,
        profit,
        sources,
        applications,
        total_sources,
        total_applications,
        net_change: total_sources - total_applications,
    })
}

// ---------------------------------------------------------------------------
// stock: what is on the shelf, and how it got there
// ---------------------------------------------------------------------------

/// One item on the stock summary: what the shop started with, what moved, and what that
/// leaves -- in the item's own unit and in paise.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockRow {
    pub item: String,
    pub unit: String,
    /// The HSN code when the item master carries one, ready for GSTR-1 Table 12.
    pub hsn: Option<String>,
    /// Basis points: 1800 = 18%.
    pub gst_rate_bp: i64,
    /// Milli-units the shop started with.
    pub opening_qty: i64,
    /// Milli-units that came in.
    pub in_qty: i64,
    /// Milli-units that went out.
    pub out_qty: i64,
    /// Closing milli-units, signed: negative means the shop is short.
    pub closing_qty: i64,
    /// Milli-units the shop wants to be told at. Zero means no level was set.
    pub reorder_qty: i64,
    /// What the closing quantity is worth, in paise. Never negative.
    pub value: i64,
    /// The closing value at a rate, in paise per whole unit. Zero while short.
    pub average_rate: i64,
}

impl StockRow {
    /// True when the item is down to the level the shop set for it, or below.
    ///
    /// Zero is "no level", not a level of zero: an item nobody set a level for is never on this
    /// list, however little of it is left. Being short is a different question, and
    /// [`StockSummary::short_items`] answers it.
    pub fn is_below_reorder(&self) -> bool {
        self.reorder_qty > 0 && self.closing_qty <= self.reorder_qty
    }

    /// True when more has gone out than came in.
    pub fn is_short(&self) -> bool {
        self.closing_qty < 0
    }
}

/// Every item of the company, in name order, with the closing stock and its value.
///
/// This is the whole stock book in one page: the figures come from `stock::positions`,
/// which replays the live item lines, so the summary cannot disagree with the vouchers it
/// came from. `active_only` hides retired items from the screen without hiding their
/// history from anybody who asks for everything.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockSummary {
    pub rows: Vec<StockRow>,
    /// The closing value of every item on the page, in paise.
    pub total_value: i64,
    /// How many items are short. A shop that is short is told on the dashboard, not here
    /// alone, but the count belongs with the figures that produced it.
    pub short_items: usize,
    /// How many items are down to their reorder level or below: the shopping list.
    pub below_reorder: usize,
}

impl StockSummary {
    /// True when the shop has no items yet.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// The stock summary: one row per item, quantity and value, both sides of the movement.
pub fn stock_summary(
    conn: &Connection,
    company_id: i64,
    active_only: bool,
) -> Result<StockSummary> {
    let catalogue = items::list(conn, company_id, active_only)?;
    let details: std::collections::HashMap<i64, &Item> =
        catalogue.iter().map(|item| (item.id, item)).collect();

    let positions = stock::positions(conn, company_id, active_only)?;
    let mut rows = Vec::with_capacity(positions.len());
    let mut total_value = 0;
    let mut short_items = 0;
    let mut below_reorder = 0;

    for position in &positions {
        let item = details.get(&position.item_id);
        if position.is_short() {
            short_items += 1;
        }
        total_value += position.value;
        let row = StockRow {
            item: position.item_name.clone(),
            unit: position.unit.clone(),
            hsn: item.and_then(|item| item.hsn.clone()),
            gst_rate_bp: item.map(|item| item.gst_rate_bp).unwrap_or(0),
            opening_qty: position.opening_qty,
            in_qty: position.in_qty,
            out_qty: position.out_qty,
            closing_qty: position.qty,
            reorder_qty: item.map(|item| item.reorder_qty).unwrap_or(0),
            value: position.value,
            average_rate: position.average_rate(),
        };
        if row.is_below_reorder() {
            below_reorder += 1;
        }
        rows.push(row);
    }

    Ok(StockSummary {
        rows,
        total_value,
        short_items,
        below_reorder,
    })
}

/// One move of an item, with the balance it left behind.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemMovementRow {
    pub date: String,
    pub number: String,
    pub voucher_type: String,
    pub narration: String,
    /// Signed milli-units.
    pub quantity: i64,
    /// Paise per whole unit.
    pub rate: i64,
    /// Paise, always positive.
    pub amount: i64,
    /// Signed milli-units after this move.
    pub balance_qty: i64,
    /// Paise after this move, at the moving average.
    pub balance_value: i64,
}

/// One item's statement over a period: opening stock, every move, closing stock.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemLedger {
    pub item: String,
    pub unit: String,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    /// Milli-units before the period opened.
    pub opening_qty: i64,
    /// Paise the opening quantity was worth.
    pub opening_value: i64,
    pub rows: Vec<ItemMovementRow>,
    /// Signed milli-units after the last move in the period.
    pub closing_qty: i64,
    /// Paise after the last move in the period.
    pub closing_value: i64,
}

/// The item ledger: what moved this item and what it was worth after each move.
///
/// The opening line is the state the item was in *before* the period, replayed from the
/// same rule the summary uses, so the sheet adds up by hand: opening + the moves in the
/// period = closing.
pub fn item_ledger(
    conn: &Connection,
    company_id: i64,
    item_name: &str,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<ItemLedger> {
    let from = date_from.map(dates::validate).transpose()?;
    let to = date_to.map(dates::validate).transpose()?;
    let item = items::get(conn, company_id, item_name)?;
    let movements = stock::movements(conn, item.id)?;

    let mut stepper = Stepper::for_item(&item);
    for movement in &movements {
        if before_start(&movement.date, from.as_deref()) {
            stepper.step(movement.quantity, movement.amount);
        }
    }
    let opening_qty = stepper.qty();
    let opening_value = stepper.value();

    let mut rows = Vec::new();
    for movement in &movements {
        if before_start(&movement.date, from.as_deref()) || after_end(&movement.date, to.as_deref())
        {
            continue;
        }
        stepper.step(movement.quantity, movement.amount);
        rows.push(ItemMovementRow {
            date: movement.date.clone(),
            number: movement.number.clone(),
            voucher_type: movement.voucher_type.clone(),
            narration: movement.narration.clone(),
            quantity: movement.quantity,
            rate: movement.rate,
            amount: movement.amount,
            balance_qty: stepper.qty(),
            balance_value: stepper.value(),
        });
    }

    Ok(ItemLedger {
        item: item.name,
        unit: item.unit,
        period_start: from,
        period_end: to,
        opening_qty,
        opening_value,
        rows,
        closing_qty: stepper.qty(),
        closing_value: stepper.value(),
    })
}

/// True when `date` is before a period that starts on `start`. Dates are ISO, so the
/// string comparison is the calendar comparison.
fn before_start(date: &str, start: Option<&str>) -> bool {
    start.is_some_and(|start| date < start)
}

/// True when `date` is after a period that ends on `end`.
fn after_end(date: &str, end: Option<&str>) -> bool {
    end.is_some_and(|end| date > end)
}

// ---------------------------------------------------------------------------
// stock ageing: how long what is on the shelf has been sitting there (m130)
// ---------------------------------------------------------------------------
//
// A bill can be aged because it carries a date. A shelf cannot: what is on it today is a
// pile of purchases from different weeks, and the only honest way to say how old it is, is
// to take the goods out of the pile in the order they went in -- first in, first out -- and
// then look at what is left and when it arrived. That is the walk below, and it is the same
// walk the party ageing does to a shop's bills, so the two sheets speak one language:
// 0-30, 31-60, 61-90, 91-180, 180+.
//
// The bands hold **quantities**, not money. The books value the shelf at one moving average
// (`stock::Stepper`), and spreading that money over five bands would be a second valuation
// rule invented beside the first, on the same page as the stock summary. So the money stays
// where the books keep it: one value per item, and a total at the foot.

/// One item's stock, split by how long each part of it has been on the shelf.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockAgeRow {
    pub item: String,
    pub unit: String,
    /// Closing milli-units as at the report's day, positive: a short item is not on this
    /// sheet, because nothing is sitting there to age.
    pub qty: i64,
    /// What that quantity is worth, in paise: the shelf's own moving-average value, the
    /// same figure the stock summary carries.
    pub value: i64,
    /// Milli-units in each [`AGEING_BUCKETS`] band, in the same order. They add up to `qty`.
    pub buckets: Vec<i64>,
    /// How old the oldest goods on this row are, in days.
    pub oldest_days: i64,
}

/// What is on the shelf, aged as at a day.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockAgeing {
    pub as_on: String,
    /// The day the books open. Nothing on the shelf can be older than this, because the
    /// opening stock is the one part of it with no purchase date of its own -- it is as old
    /// as the books, the rule the party ageing already uses for an opening balance.
    pub books_open: String,
    pub buckets: Vec<String>,
    /// One row per item with something on the shelf: the most valuable first, then by name.
    pub rows: Vec<StockAgeRow>,
    /// The band totals in milli-units, in the same order as [`StockAgeing::buckets`].
    pub totals: Vec<i64>,
    pub total_qty: i64,
    pub total_value: i64,
    /// Items the shop is short of. They are counted rather than hidden: a shop reading an
    /// ageing sheet should know how many items it cannot age at all.
    pub short_items: usize,
}

impl StockAgeing {
    /// True when there is nothing on the shelf to age.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// Age the shelf: replay every item first in, first out, and band what is left by its age.
///
/// The replay is by quantity, because that is the only thing an age can be attached to
/// honestly -- a voucher's money has already been mixed into the average. A move after the
/// report's day is not in the pile yet, and a cancelled voucher is not a move at all
/// (`stock::STOCK_MOVES`), so the sheet can never include goods that never arrived.
pub fn stock_ageing(
    conn: &Connection,
    company: &Company,
    as_on: Option<&str>,
) -> Result<StockAgeing> {
    let as_on = match as_on {
        Some(value) if !value.trim().is_empty() => dates::validate(value)?,
        _ => dates::today(),
    };
    let (books_open, _) = fiscal_year_range(company)?;

    let mut rows = Vec::new();
    let mut short_items = 0;

    for item in items::list(conn, company.id, false)? {
        let moves = stock::movements(conn, item.id)?;

        // The pile, oldest first: the day the goods arrived and how much of them is left.
        let mut layers: Vec<(String, i64)> = Vec::new();
        let mut short = 0i64;
        if item.opening_qty > 0 {
            layers.push((books_open.clone(), item.opening_qty));
        } else if item.opening_qty < 0 {
            short = -item.opening_qty;
        }

        // The same walk as the item ledger, so the closing figure on this sheet is the
        // closing figure everywhere else.
        let mut stepper = Stepper::for_item(&item);
        for movement in &moves {
            if movement.date.as_str() > as_on.as_str() {
                break;
            }
            stepper.step(movement.quantity, movement.amount);

            if movement.quantity > 0 {
                // A bill that arrives while the shelf is short first fills the hole: only
                // the rest of it is stock, and only the rest of it can have an age.
                let mut landing = movement.quantity;
                if short > 0 {
                    let filled = landing.min(short);
                    short -= filled;
                    landing -= filled;
                }
                if landing > 0 {
                    layers.push((movement.date.clone(), landing));
                }
            } else if movement.quantity < 0 {
                let mut going = -movement.quantity;
                while going > 0 {
                    if layers.is_empty() {
                        short += going;
                        break;
                    }
                    let take = going.min(layers[0].1);
                    layers[0].1 -= take;
                    going -= take;
                    if layers[0].1 == 0 {
                        layers.remove(0);
                    }
                }
            }
        }

        let qty: i64 = layers.iter().map(|(_, left)| *left).sum();
        if qty <= 0 {
            if stepper.is_short() || short > 0 {
                short_items += 1;
            }
            continue;
        }

        let mut buckets = vec![0i64; AGEING_BUCKETS.len()];
        let mut oldest_days = 0;
        for (arrived, left) in &layers {
            let days = dates::days_between(arrived, &as_on)?.max(0);
            oldest_days = oldest_days.max(days);
            buckets[bucket_for_age(days)] += *left;
        }

        rows.push(StockAgeRow {
            item: item.name.clone(),
            unit: item.unit.clone(),
            qty,
            value: stepper.value(),
            buckets,
            oldest_days,
        });
    }

    // The most money first: a shop fixes the shelf it can see the cost of.
    rows.sort_by(|a, b| b.value.cmp(&a.value).then_with(|| a.item.cmp(&b.item)));

    let mut totals = vec![0i64; AGEING_BUCKETS.len()];
    for row in &rows {
        for (band, qty) in row.buckets.iter().enumerate() {
            totals[band] += *qty;
        }
    }
    let total_qty: i64 = rows.iter().map(|row| row.qty).sum();
    let total_value: i64 = rows.iter().map(|row| row.value).sum();

    Ok(StockAgeing {
        as_on,
        books_open,
        buckets: ageing_bucket_names(),
        rows,
        totals,
        total_qty,
        total_value,
        short_items,
    })
}

// ---------------------------------------------------------------------------
// movement analysis: what moved, and how much of what was there moved (m130)
// ---------------------------------------------------------------------------
//
// The stock summary says where the shelf stands. This says what happened to it between two
// days: what the shop started with, what came in, what went out, and what that left -- in
// the item's own unit and in rupees. The line a shopkeeper reads is the last column: of
// everything that was on the shelf this month (the opening stock plus the purchases), how
// much actually left the door.
//
// The money is the books' own, walked with the same stepper as everywhere else, and it adds
// up by hand: opening + in - out = closing, to the paisa, on every row.

/// One item's movement over a period, both in its own unit and in paise.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovementRow {
    pub item: String,
    pub unit: String,
    /// Milli-units on the shelf before the period opened.
    pub opening_qty: i64,
    pub opening_value: i64,
    /// Milli-units that came in, and the value they added.
    pub in_qty: i64,
    pub in_value: i64,
    /// Milli-units that went out, and the value they took off the shelf.
    pub out_qty: i64,
    pub out_value: i64,
    /// Milli-units and paise after the last move in the period.
    pub closing_qty: i64,
    pub closing_value: i64,
    /// How much of what the shop had moved, in basis points: 10_000 is everything that
    /// was on the shelf went out of the door. Zero while there was nothing to move.
    pub moved_bp: i64,
}

impl MovementRow {
    /// True when nothing came in and nothing went out in the window.
    pub fn is_idle(&self) -> bool {
        self.in_qty == 0 && self.out_qty == 0
    }
}

/// The whole shop's movement over a period: one row per item, with the totals under them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovementAnalysis {
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    pub rows: Vec<MovementRow>,
    pub total_opening_value: i64,
    pub total_in_value: i64,
    pub total_out_value: i64,
    pub total_closing_value: i64,
    /// Items that did not move at all in the window: the shelf a shop is paying for and not
    /// selling. Counted, because that is the number the report is opened for.
    pub idle_items: usize,
}

impl MovementAnalysis {
    /// True when the shop has no items yet.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// What moved between two days: opening, in, out and closing, per item.
///
/// The money is taken from the drop and the rise of the shelf's own value around each move,
/// not from the bill's amount: goods sold at a profit take off what they cost the shop, not
/// what they sold for. That is what makes the sheet add up -- opening + in - out = closing
/// -- to the paisa.
pub fn movement_analysis(
    conn: &Connection,
    company_id: i64,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<MovementAnalysis> {
    let from = date_from.map(dates::validate).transpose()?;
    let to = date_to.map(dates::validate).transpose()?;

    let mut rows = Vec::new();
    let mut idle_items = 0;
    let mut total_opening_value = 0;
    let mut total_in_value = 0;
    let mut total_out_value = 0;
    let mut total_closing_value = 0;

    for item in items::list(conn, company_id, false)? {
        let moves = stock::movements(conn, item.id)?;

        // The shelf as it stood the day before the period opened.
        let mut stepper = Stepper::for_item(&item);
        for movement in &moves {
            if before_start(&movement.date, from.as_deref()) {
                stepper.step(movement.quantity, movement.amount);
            }
        }
        let opening_qty = stepper.qty();
        let opening_value = stepper.value();

        let mut in_qty = 0;
        let mut in_value = 0;
        let mut out_qty = 0;
        let mut out_value = 0;
        for movement in &moves {
            if before_start(&movement.date, from.as_deref())
                || after_end(&movement.date, to.as_deref())
            {
                continue;
            }
            let before = stepper.value();
            stepper.step(movement.quantity, movement.amount);
            let after = stepper.value();
            if movement.quantity > 0 {
                in_qty += movement.quantity;
                in_value += after - before;
            } else if movement.quantity < 0 {
                out_qty += -movement.quantity;
                out_value += before - after;
            }
        }

        let available = opening_qty + in_qty;
        let row = MovementRow {
            item: item.name.clone(),
            unit: item.unit.clone(),
            opening_qty,
            opening_value,
            in_qty,
            in_value,
            out_qty,
            out_value,
            closing_qty: stepper.qty(),
            closing_value: stepper.value(),
            moved_bp: share_bp(out_qty, available),
        };
        if row.is_idle() {
            idle_items += 1;
        }
        total_opening_value += row.opening_value;
        total_in_value += row.in_value;
        total_out_value += row.out_value;
        total_closing_value += row.closing_value;
        rows.push(row);
    }

    Ok(MovementAnalysis {
        period_start: from,
        period_end: to,
        rows,
        total_opening_value,
        total_in_value,
        total_out_value,
        total_closing_value,
        idle_items,
    })
}

// ---------------------------------------------------------------------------
// item profitability: what the goods earned (m131)
// ---------------------------------------------------------------------------
//
// The stock summary says what is on the shelf; the movement sheet says what left it. Neither
// says whether the shop made anything, because both read the shelf's money, and a sale's
// money is the customer's price. This sheet puts the two side by side, item by item: what the
// lines were billed at (before tax), what those goods cost the shop when they left the shelf,
// and the difference.
//
// The cost is the drop in the shelf's own value around each sale -- the same walk
// [`movement_analysis`] takes -- so the cost column here and the out value there cannot
// disagree, and a sale at a different price does not move what the goods cost.
//
// A credit note takes the sale and the margin back with the goods: it is a return, and a
// return that still showed a profit would be a sheet telling two stories. What comes off the
// cost is what the goods cost when they went out -- the shelf's average before the return --
// and not the rate the note billed them back at, or a return would book a profit of its own.

/// One item's trade in a period: what it sold for, what it cost, and the margin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfitRow {
    pub item: String,
    pub unit: String,
    /// Milli-units sold in the window, net of what came back.
    pub qty: i64,
    /// Paise the lines were billed at, before tax, net of credit notes.
    pub sale_value: i64,
    /// Paise the goods cost the shop as they left the shelf, net of what came back.
    pub cost_value: i64,
    /// `sale_value - cost_value`. Below zero means the shop sold at a loss.
    pub margin: i64,
    /// The margin as a share of the sale value, in basis points: 2000 is 20%. Signed, so a
    /// loss reads as a loss. Zero when there was nothing to sell.
    pub margin_bp: i64,
}

impl ProfitRow {
    /// True when the goods went out for less than they cost.
    pub fn is_loss(&self) -> bool {
        self.margin < 0
    }
}

/// What every item earned over a period.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemProfitability {
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    /// One row per item that sold something: the best margin first, then by name.
    pub rows: Vec<ProfitRow>,
    pub total_sale_value: i64,
    pub total_cost_value: i64,
    pub total_margin: i64,
    /// The whole shop's margin as a share of its sales, in basis points.
    pub total_margin_bp: i64,
    /// How many items went out below cost: the number a shopkeeper opens this for.
    pub below_cost: usize,
}

impl ItemProfitability {
    /// True when nothing was sold in the window.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// What each item earned between two days, costed at the shelf's own average.
pub fn item_profitability(
    conn: &Connection,
    company_id: i64,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<ItemProfitability> {
    let from = date_from.map(dates::validate).transpose()?;
    let to = date_to.map(dates::validate).transpose()?;

    let mut rows = Vec::new();
    for item in items::list(conn, company_id, false)? {
        let moves = stock::movements(conn, item.id)?;

        // The shelf is walked from its opening stock, because the average the goods left at
        // is the average of everything that came before them, in or out of the window.
        let mut stepper = Stepper::for_item(&item);
        let mut qty = 0i64;
        let mut sale_value = 0i64;
        let mut cost_value = 0i64;

        for movement in &moves {
            if after_end(&movement.date, to.as_deref()) {
                break;
            }
            let before = stepper.value();
            let before_qty = stepper.qty();
            stepper.step(movement.quantity, movement.amount);
            if before_start(&movement.date, from.as_deref()) {
                continue;
            }
            let after = stepper.value();
            match movement.voucher_type.as_str() {
                "sale" => {
                    qty += -movement.quantity;
                    sale_value += movement.amount;
                    cost_value += before - after;
                }
                "credit_note" => {
                    // The goods came back, so the sale and its margin come back with them --
                    // at the cost they left at, which is the shelf's average before the
                    // return, not the rate the note billed them back at.
                    qty -= movement.quantity;
                    sale_value -= movement.amount;
                    cost_value -= share_of(before, movement.quantity, before_qty);
                }
                // A purchase, a debit note or a stock journal moves the shelf, and moves the
                // average with it, but it is not a sale and has no margin of its own.
                _ => {}
            }
        }

        if qty == 0 && sale_value == 0 {
            continue;
        }
        let margin = sale_value - cost_value;
        rows.push(ProfitRow {
            item: item.name.clone(),
            unit: item.unit.clone(),
            qty,
            sale_value,
            cost_value,
            margin,
            margin_bp: share_bp(margin, sale_value),
        });
    }

    // The best margin first: the sheet is read from the top, and a loss has no business
    // hiding under a page of profit.
    rows.sort_by(|a, b| b.margin.cmp(&a.margin).then_with(|| a.item.cmp(&b.item)));

    let total_sale_value: i64 = rows.iter().map(|row| row.sale_value).sum();
    let total_cost_value: i64 = rows.iter().map(|row| row.cost_value).sum();
    let total_margin = total_sale_value - total_cost_value;

    Ok(ItemProfitability {
        period_start: from,
        period_end: to,
        below_cost: rows.iter().filter(|row| row.is_loss()).count(),
        total_sale_value,
        total_cost_value,
        total_margin,
        total_margin_bp: share_bp(total_margin, total_sale_value),
        rows,
    })
}

// ---------------------------------------------------------------------------
// actual vs billed: what left the shop and what has a bill against it (m131)
// ---------------------------------------------------------------------------
//
// A delivery challan sends goods out before the bill is written -- that is what it is for --
// and a bill later takes the challan over (`voucher.billed_as`). The question this sheet
// answers is the one the shop asks at the end of the month: which goods went out of the
// godown and still have no bill against them.
//
// So the sheet reads the two papers side by side, item by item: what went out on challans,
// what was billed, the difference between them, and -- because a difference can also mean a
// bill that billed last month's challan -- how much of the difference is goods whose challan
// nobody has billed yet.

/// One item's goods out against its goods billed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BilledRow {
    pub item: String,
    pub unit: String,
    /// Milli-units that went out on delivery challans in the window.
    pub sent_qty: i64,
    /// Milli-units billed on sales in the window.
    pub billed_qty: i64,
    /// `sent_qty - billed_qty`: positive means more went out than was billed.
    pub difference: i64,
    /// Milli-units out on a challan nobody has billed yet. This is the part of the
    /// difference that is real waiting, and not a bill that billed an older challan.
    pub waiting_qty: i64,
}

impl BilledRow {
    /// True when goods left the shop on a challan with no bill against it.
    pub fn is_waiting(&self) -> bool {
        self.waiting_qty != 0
    }
}

/// Every item's goods out, against the bills written for them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActualVsBilled {
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    /// One row per item that moved on a challan or a bill: the most waiting first.
    pub rows: Vec<BilledRow>,
    pub total_sent_qty: i64,
    pub total_billed_qty: i64,
    pub total_difference: i64,
    pub total_waiting_qty: i64,
    /// How many items have goods out with no bill against them.
    pub open_items: usize,
}

impl ActualVsBilled {
    /// True when neither a challan nor a bill moved in the window.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// What went out on a challan and what was billed, item by item.
///
/// A challan keeps its lines after a bill takes it over -- the paper does not become a bill --
/// so both sides are counted and the difference is what the shop still has to write a bill
/// for. A cancelled challan sent nothing, and a cancelled bill wanted nothing.
pub fn actual_vs_billed(
    conn: &Connection,
    company_id: i64,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> Result<ActualVsBilled> {
    let from = date_from.map(dates::validate).transpose()?;
    let to = date_to.map(dates::validate).transpose()?;

    let mut stmt = conn.prepare(
        "SELECT i.name, i.unit,
                SUM(CASE WHEN v.voucher_type = 'delivery_challan' THEN -l.quantity ELSE 0 END),
                SUM(CASE WHEN v.voucher_type = 'sale' THEN -l.quantity ELSE 0 END),
                SUM(CASE WHEN v.voucher_type = 'delivery_challan' AND v.billed_as IS NULL
                         THEN -l.quantity ELSE 0 END)
         FROM voucher_line l
         JOIN voucher v ON v.id = l.voucher_id
         JOIN item i ON i.id = l.item_id
         WHERE i.company_id = ?1
           AND v.cancelled_at IS NULL
           AND v.voucher_type IN ('delivery_challan', 'sale')
           AND (?2 IS NULL OR v.date >= ?2)
           AND (?3 IS NULL OR v.date <= ?3)
         GROUP BY i.id, i.name, i.unit",
    )?;
    let found = stmt.query_map(params![company_id, from, to], |row| {
        Ok(BilledRow {
            item: row.get(0)?,
            unit: row.get(1)?,
            sent_qty: row.get(2)?,
            billed_qty: row.get(3)?,
            difference: 0,
            waiting_qty: row.get(4)?,
        })
    })?;

    let mut rows = Vec::new();
    for row in found {
        let mut row = row?;
        row.difference = row.sent_qty - row.billed_qty;
        if row.sent_qty == 0 && row.billed_qty == 0 {
            continue;
        }
        rows.push(row);
    }

    // The goods nobody has billed come first: that is the list the shop works down.
    rows.sort_by(|a, b| {
        b.waiting_qty
            .cmp(&a.waiting_qty)
            .then_with(|| a.item.cmp(&b.item))
    });

    let total_sent_qty: i64 = rows.iter().map(|row| row.sent_qty).sum();
    let total_billed_qty: i64 = rows.iter().map(|row| row.billed_qty).sum();
    let total_waiting_qty: i64 = rows.iter().map(|row| row.waiting_qty).sum();

    Ok(ActualVsBilled {
        period_start: from,
        period_end: to,
        open_items: rows.iter().filter(|row| row.is_waiting()).count(),
        rows,
        total_sent_qty,
        total_billed_qty,
        total_difference: total_sent_qty - total_billed_qty,
        total_waiting_qty,
    })
}

// ---------------------------------------------------------------------------
// the registers: one kind of voucher, one list, one total (m77)
// ---------------------------------------------------------------------------
//
// A register is the day book narrowed to one kind of paper: every sale in the month, every
// payment, every journal. It is the first thing a shop prints when the accountant asks "what
// did you sell in November", and until now the answer was the vouchers screen with a filter
// set by hand and no total at the foot.
//
// So: one function, one shape, eight registers -- the eight money vouchers. The three
// documents are not among them: an order is not money and has its own screen.

/// One line of a register: one voucher, as the register writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterRow {
    pub date: String,
    pub number: String,
    /// Who or what the paper is about. A bill's party where the voucher has one (the debtor
    /// for a sale, the creditor for a purchase, the addressed party for a document), and
    /// otherwise the two sides of an account-to-account voucher: `Rent / Cash`.
    pub particulars: String,
    pub narration: String,
    /// Rupees: the voucher's own total, which is the sum of its debits.
    pub amount: i64,
    /// A cancelled voucher stays on the register -- on paper it is struck through, not torn
    /// out -- and its money is out of the total.
    pub cancelled: bool,
}

/// One register: a window, and every voucher of one kind in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Register {
    pub voucher_type: VoucherType,
    pub from: Option<String>,
    pub to: Option<String>,
    pub rows: Vec<RegisterRow>,
    /// The total of the vouchers that still stand.
    pub total: i64,
    /// How many rows are cancelled: `rows.len() - live` without counting twice.
    pub cancelled_count: usize,
}

impl Register {
    /// How many lines the register has, cancelled ones included.
    pub fn count(&self) -> usize {
        self.rows.len()
    }

    /// Is there nothing in the window?
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// How many lines still stand.
    pub fn live(&self) -> usize {
        self.rows.len() - self.cancelled_count
    }

    /// The name a file and a heading both use: `sale_register`.
    pub fn name(&self) -> &'static str {
        register_name(self.voucher_type)
    }
}

/// The register's own name, keyed by the kind of voucher it holds.
///
/// It is the voucher kind with `_register` on the end (`sale` -> `sale_register`), written out
/// in full rather than formatted so the value is `&'static str`: a file name, a JSON `kind` and
/// an i18n key all need the same string without allocating it every frame.
/// One party's line in a party-wise register: how many bills, and what they came to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartyLine {
    pub party: String,
    /// Bills of this kind on this party, cancelled ones left out.
    pub vouchers: usize,
    /// Bills that were cancelled: on the list, out of the total, the same rule every report keeps.
    pub cancelled: usize,
    /// What the live bills came to, in paise.
    pub amount: i64,
}

/// A register read party by party instead of bill by bill: "who did we sell to, and for how much".
///
/// The same single scan a register does, gathered by the bill's debtors (or creditors) line
/// instead of per voucher -- and the same rule for which line names the party, so a figure here
/// and the rate on that party's statement can never disagree: the first line of the bill in the
/// debtor or creditor group.
///
/// READ-ONLY: nothing here writes, and a party's row is a sum of bill totals. A shop that wants
/// the bills themselves asks for the kind's own register.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartyRegister {
    pub voucher_type: VoucherType,
    pub from: Option<String>,
    pub to: Option<String>,
    /// One row per party, by name.
    pub rows: Vec<PartyLine>,
    /// What the live bills come to, which is what the rows add up to.
    pub total: i64,
    /// Bills of this kind with no debtor or creditor line at all -- a cash sale, say. They are in
    /// the book and on the kind's own register, but they belong to no party row, so they are
    /// counted here rather than quietly dropped.
    pub unattributed: usize,
}

impl PartyRegister {
    /// The name the picker, the heading and the file name all use.
    pub fn name(&self) -> &'static str {
        party_register_name(self.voucher_type)
    }

    /// How many bills the rows hold, cancelled ones included -- the count the list shows.
    pub fn count(&self) -> usize {
        self.rows
            .iter()
            .map(|row| row.vouchers + row.cancelled)
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// The stable name of a party-wise register, by the kind of voucher it counts.
pub fn party_register_name(kind: VoucherType) -> &'static str {
    match kind {
        VoucherType::Sale => "sale_register_by_party",
        VoucherType::CreditNote => "credit_note_register_by_party",
        VoucherType::Purchase => "purchase_register_by_party",
        _ => "debit_note_register_by_party",
    }
}

/// The group whose ledger line names the party on this kind of voucher, or `None` when the kind
/// has no party at all. The same match [`register`] makes.
pub fn party_group(kind: VoucherType) -> Option<&'static str> {
    match kind {
        VoucherType::Sale | VoucherType::CreditNote => Some(crate::chart::GROUP_DEBTORS),
        VoucherType::Purchase | VoucherType::DebitNote => Some(crate::chart::GROUP_CREDITORS),
        _ => None,
    }
}

/// A party-wise register: `sale` or `purchase` (and their notes), over a window.
pub fn party_register(
    conn: &Connection,
    company_id: i64,
    kind: VoucherType,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<PartyRegister> {
    let Some(wanted_group) = party_group(kind) else {
        return Err(BookselfError::validation(format!(
            "{} bills name no party -- only a sale, a purchase and their notes do",
            kind.as_str().replace('_', " ")
        )));
    };
    let from = given_date(from)?;
    let to = given_date(to)?;

    // One scan, and only the rows this report is about: the bill, its total (written when it was
    // posted, schema v18), and the ledger line that names the party. The party group is read once
    // as an id instead of joined group by group, and the scan is left unordered -- the map below
    // keeps its own note of which line came first. An `ORDER BY` over five lakh party lines was a
    // temp B-tree built for nothing a min in Rust does not do.
    let mut stmt = conn.prepare(
        "SELECT v.id, v.total_paise, v.cancelled_at, e.position, e.id, l.name
         FROM voucher v
         JOIN voucher_entry e ON e.voucher_id = v.id
         JOIN ledger l ON l.id = e.ledger_id
         WHERE v.company_id = ?1 AND v.voucher_type = ?2
           AND (?3 IS NULL OR v.date >= ?3)
           AND (?4 IS NULL OR v.date <= ?4)
           AND l.group_id = (SELECT id FROM account_group
                              WHERE company_id = ?1 AND name = ?5)",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![company_id, kind.as_str(), from, to, wanted_group],
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
            ))
        },
    )?;

    // A bill with two debtor lines is still one bill: the first one names it, the rest of its
    // lines are not a second sale. "First" is by position and then by id, which is the line the
    // ordered scan used to stop at -- so the row a party lands on does not move.
    let mut named: HashMap<i64, (i64, i64, String, i64, bool)> = HashMap::new();
    for row in rows {
        let (id, amount, cancelled_at, position, entry, party) = row?;
        let first = match named.get(&id) {
            Some((best_position, best_entry, ..)) => {
                (position, entry) < (*best_position, *best_entry)
            }
            None => true,
        };
        if first {
            named.insert(id, (position, entry, party, amount, cancelled_at.is_some()));
        }
    }

    let attributed = named.len() as i64;
    let mut by_party: BTreeMap<String, PartyLine> = BTreeMap::new();
    let mut total = 0i64;
    for bill in named.into_values() {
        let (_, _, party, amount, cancelled) = bill;
        let line = by_party.entry(party.clone()).or_insert(PartyLine {
            party,
            vouchers: 0,
            cancelled: 0,
            amount: 0,
        });
        if cancelled {
            line.cancelled += 1;
        } else {
            line.vouchers += 1;
            line.amount += amount;
            total += amount;
        }
    }

    // Bills of this kind that carry no party line are not on any row. Counted, so a figure that
    // does not match the kind's own register has a reason on the screen instead of a silence --
    // and counted by subtraction now, because the scan above already knows how many bills did
    // name a party: the `NOT EXISTS` this used to be walked the whole book a second time to
    // answer a question the first walk had answered. As a bonus the count is a covering read of
    // `idx_voucher_company_type_date` (schema), with no page of the book touched at all.
    let bills: i64 = conn.query_row(
        "SELECT COUNT(*) FROM voucher v
          WHERE v.company_id = ?1 AND v.voucher_type = ?2
            AND (?3 IS NULL OR v.date >= ?3)
            AND (?4 IS NULL OR v.date <= ?4)",
        rusqlite::params![company_id, kind.as_str(), from, to],
        |row| row.get(0),
    )?;
    let unattributed = (bills - attributed).max(0);

    Ok(PartyRegister {
        voucher_type: kind,
        from,
        to,
        rows: by_party.into_values().collect(),
        total,
        unattributed: unattributed as usize,
    })
}

pub fn register_name(kind: VoucherType) -> &'static str {
    match kind {
        VoucherType::Sale => "sale_register",
        VoucherType::Purchase => "purchase_register",
        VoucherType::Payment => "payment_register",
        VoucherType::Receipt => "receipt_register",
        VoucherType::Contra => "contra_register",
        VoucherType::Journal => "journal_register",
        VoucherType::CreditNote => "credit_note_register",
        VoucherType::DebitNote => "debit_note_register",
        // The documents are not money and have no register: the callers that ask are told so
        // by `register` itself, and this name is what a caller that did not ask gets. A stock
        // journal is not money either -- it has no legs to register -- but it has a register
        // of its own, line by line: `stock_journal_register` below.
        VoucherType::PurchaseOrder | VoucherType::SalesOrder | VoucherType::DeliveryChallan => {
            "document_register"
        }
        VoucherType::StockJournal => "stock_journal_register",
    }
}

/// Every voucher kind that has a register, in the order the voucher screens list them.
pub const REGISTER_KINDS: [VoucherType; 8] = [
    VoucherType::Sale,
    VoucherType::Purchase,
    VoucherType::Payment,
    VoucherType::Receipt,
    VoucherType::Contra,
    VoucherType::Journal,
    VoucherType::CreditNote,
    VoucherType::DebitNote,
];

/// One register, over one window.
///
/// A blank date is "not given", the engine's habit everywhere: a register with no window is
/// every voucher of its kind. Only the eight money vouchers have a register -- a document is
/// asked for by name and refused rather than answered with an empty list.
/// One register row while it is being built: the voucher's own facts, and what its ledger lines
/// said about it. A voucher is a run of rows in the scan, so the row is finished when the scan
/// moves to the next voucher.
struct RegisterBuild {
    id: i64,
    date: String,
    number: String,
    narration: String,
    cancelled: bool,
    /// The party the voucher itself names, which only a document does.
    party: Option<String>,
    /// The debtor or creditor on the bill, which is the first line whose ledger sits in that
    /// group -- the same line `bill::party_of` would have found.
    bill_party: Option<String>,
    debits: Vec<String>,
    credits: Vec<String>,
    total: i64,
}

impl RegisterBuild {
    fn new(
        id: i64,
        date: String,
        number: String,
        narration: String,
        cancelled_at: Option<String>,
    ) -> Self {
        Self {
            id,
            date,
            number,
            narration,
            cancelled: cancelled_at.is_some(),
            party: None,
            bill_party: None,
            debits: Vec::new(),
            credits: Vec::new(),
            total: 0,
        }
    }

    fn into_row(self) -> RegisterRow {
        let particulars = match self
            .party
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            Some(party) => party.to_string(),
            None => match self.bill_party {
                Some(party) => party,
                // Account to account: the two sides, in the order the voucher wrote them.
                None if self.debits.is_empty() && self.credits.is_empty() => String::new(),
                None => format!("{} / {}", self.debits.join(", "), self.credits.join(", ")),
            },
        };
        RegisterRow {
            date: self.date,
            number: self.number,
            particulars,
            narration: self.narration,
            amount: self.total,
            cancelled: self.cancelled,
        }
    }
}

pub fn register(
    conn: &Connection,
    company_id: i64,
    kind: VoucherType,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<Register> {
    if !kind.posts_ledger() {
        return Err(BookselfError::validation(format!(
            "{} posts no ledger legs, so it has no money register: {}",
            kind.as_str().replace('_', " "),
            if kind.is_document() {
                "a document has its own register on the documents screen"
            } else {
                "a stock journal has its own register of the goods it moved"
            }
        )));
    }
    let from = given_date(from)?;
    let to = given_date(to)?;
    // One scan of this kind's vouchers, in voucher order, with each ledger line beside it: the
    // row, its total and its particulars are all built from that single pass. The old shape asked
    // for a voucher, then for that voucher's lines, then for each line's ledger -- three or four
    // questions per voucher, which on a ten-lakh book of sales is millions of them and forty-five
    // seconds. Nothing about the answer changes: same rows, same order, same total.
    let wanted_group = match kind {
        VoucherType::Sale | VoucherType::CreditNote => Some(crate::chart::GROUP_DEBTORS),
        VoucherType::Purchase | VoucherType::DebitNote => Some(crate::chart::GROUP_CREDITORS),
        _ => None,
    };

    let mut stmt = conn.prepare(
        "SELECT v.id, v.date, v.number, v.narration, v.cancelled_at, v.party,
                e.side, l.name, g.name, e.amount
         FROM voucher v
         LEFT JOIN voucher_entry e ON e.voucher_id = v.id
         LEFT JOIN ledger l ON l.id = e.ledger_id
         LEFT JOIN account_group g ON g.id = l.group_id
         WHERE v.company_id = ?1 AND v.voucher_type = ?2
           AND (?3 IS NULL OR v.date >= ?3)
           AND (?4 IS NULL OR v.date <= ?4)
         ORDER BY v.date, v.id, e.position, e.id",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![company_id, kind.as_str(), from, to],
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<i64>>(9)?,
            ))
        },
    )?;

    let mut built: Vec<RegisterRow> = Vec::new();
    let mut total = 0i64;
    let mut cancelled_count = 0usize;
    let mut open: Option<RegisterBuild> = None;

    for row in rows {
        let (id, date, number, narration, cancelled_at, party, side, ledger, group, amount) = row?;
        if open.as_ref().map(|build| build.id) != Some(id) {
            if let Some(done) = open.take() {
                let row = done.into_row();
                if row.cancelled {
                    cancelled_count += 1;
                } else {
                    total += row.amount;
                }
                built.push(row);
            }
            open = Some(RegisterBuild::new(
                id,
                date,
                number,
                narration,
                cancelled_at,
            ));
        }
        let Some(build) = open.as_mut() else {
            continue;
        };
        build.party = build.party.take().or(party);
        let (Some(side), Some(ledger), Some(amount)) = (side, ledger, amount) else {
            continue;
        };
        if build.bill_party.is_none() && wanted_group.is_some() && group.as_deref() == wanted_group
        {
            build.bill_party = Some(ledger.clone());
        }
        match side.as_str() {
            "debit" => {
                build.total += amount;
                build.debits.push(ledger);
            }
            _ => build.credits.push(ledger),
        }
    }
    if let Some(done) = open.take() {
        let row = done.into_row();
        if row.cancelled {
            cancelled_count += 1;
        } else {
            total += row.amount;
        }
        built.push(row);
    }

    Ok(Register {
        voucher_type: kind,
        from,
        to,
        rows: built,
        total,
        cancelled_count,
    })
}

// ---------------------------------------------------------------------------
// the stock journal register: goods in and out, and no money at all
// ---------------------------------------------------------------------------
//
// A stock journal cannot join the eight money registers above: it has no legs, so a register
// row's `amount` -- a voucher's money total -- would be a figure it never had. What it has is
// item lines, each with its own direction, so its register is read line by line instead: the
// journal, the item, the signed quantity, and what the goods were worth moving at the shelf's
// own rate. The foot separates what came in from what went out, the way the stock reports do,
// and a cancelled journal is on the list and out of both totals -- the register rule everywhere.

/// One line of the stock journal register: one item line of one journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StockJournalRow {
    pub date: String,
    pub number: String,
    pub item: String,
    pub unit: String,
    /// Signed milli-units: positive brought goods in, negative took them out.
    pub quantity: i64,
    /// Paise per whole unit, in rupees -- the shelf's moving average at posting, read off the
    /// line's base figures the way every stock report reads them.
    pub rate: i64,
    /// Paise, always positive as the line stores it: the direction is the quantity's sign,
    /// never the amount's.
    pub amount: i64,
    pub narration: String,
    /// A cancelled journal stays on the register, marked, and its goods are out of the totals.
    pub cancelled: bool,
}

/// Every stock journal in a window, line by line: what came in, what went out, and the
/// difference between them, in paise of goods moved -- never a money total, because a stock
/// journal posts no money.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StockJournalRegister {
    pub from: Option<String>,
    pub to: Option<String>,
    pub rows: Vec<StockJournalRow>,
    /// Paise of goods the live journals brought in.
    pub total_in_value: i64,
    /// Paise of goods the live journals took out, as a positive magnitude.
    pub total_out_value: i64,
    /// How many journals the rows came from, cancelled ones included.
    pub journals: usize,
    /// How many of those journals are cancelled: on the list, out of the totals.
    pub cancelled_count: usize,
}

impl StockJournalRegister {
    /// How many lines the register has, cancelled ones included. A journal with three items
    /// is three lines here, where a money register would have called it one voucher.
    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// What the live journals added to the shelf, in paise: in less out, signed.
    pub fn net_value(&self) -> i64 {
        self.total_in_value - self.total_out_value
    }

    /// The name a file and a heading both use: `stock_journal_register`.
    pub fn name(&self) -> &'static str {
        register_name(VoucherType::StockJournal)
    }
}

/// The stock journal register over a window: every journal of the company, each item line
/// signed the way it was posted.
///
/// A blank date is "not given", the register's habit everywhere. One scan of the journals
/// with their lines beside them, oldest first -- the same order the day book reads them in.
pub fn stock_journal_register(
    conn: &Connection,
    company_id: i64,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<StockJournalRegister> {
    let from = given_date(from)?;
    let to = given_date(to)?;
    let mut stmt = conn.prepare(
        "SELECT v.date, v.number, v.narration, v.cancelled_at,
                i.name, i.unit, l.quantity,
                CASE WHEN l.base_rate <> 0 THEN l.base_rate ELSE l.rate END,
                CASE WHEN l.base_amount <> 0 THEN l.base_amount ELSE l.amount END
         FROM voucher v
         JOIN voucher_line l ON l.voucher_id = v.id
         JOIN item i ON i.id = l.item_id
         WHERE v.company_id = ?1 AND v.voucher_type = ?2
           AND (?3 IS NULL OR v.date >= ?3)
           AND (?4 IS NULL OR v.date <= ?4)
         ORDER BY v.date, v.id, l.position, l.id",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![company_id, VoucherType::StockJournal.as_str(), from, to],
        |row| {
            Ok(StockJournalRow {
                date: row.get(0)?,
                number: row.get(1)?,
                narration: row.get(2)?,
                cancelled: row.get::<_, Option<String>>(3)?.is_some(),
                item: row.get(4)?,
                unit: row.get(5)?,
                quantity: row.get(6)?,
                rate: row.get(7)?,
                amount: row.get(8)?,
            })
        },
    )?;

    let mut built = Vec::new();
    let mut total_in_value = 0i64;
    let mut total_out_value = 0i64;
    let mut seen: HashSet<String> = HashSet::new();
    let mut cancelled: HashSet<String> = HashSet::new();
    for row in rows {
        let row = row?;
        seen.insert(row.number.clone());
        if row.cancelled {
            cancelled.insert(row.number.clone());
        } else if row.quantity > 0 {
            total_in_value += row.amount;
        } else if row.quantity < 0 {
            total_out_value += row.amount;
        }
        built.push(row);
    }

    Ok(StockJournalRegister {
        from,
        to,
        journals: seen.len(),
        cancelled_count: cancelled.len(),
        rows: built,
        total_in_value,
        total_out_value,
    })
}

/// A date the caller gave, or `None` when it gave nothing: a blank box is not the year zero.
fn given_date(value: Option<&str>) -> Result<Option<String>> {
    match value {
        Some(text) if !text.trim().is_empty() => Ok(Some(dates::validate(text)?)),
        _ => Ok(None),
    }
}

/// Who or what a voucher is about, in the words a register line can carry.
fn particulars_of(conn: &Connection, voucher: &Voucher) -> Result<String> {
    // A document carries the party it is addressed to.
    if let Some(party) = voucher
        .party
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        return Ok(party.to_string());
    }

    // A bill's party: the debtor it was billed to, or the creditor it was billed by.
    let kind = voucher.voucher_type;
    if matches!(
        kind,
        VoucherType::Sale
            | VoucherType::Purchase
            | VoucherType::CreditNote
            | VoucherType::DebitNote
    ) {
        let group = if matches!(kind, VoucherType::Sale | VoucherType::CreditNote) {
            crate::chart::GROUP_DEBTORS
        } else {
            crate::chart::GROUP_CREDITORS
        };
        if let Ok(party) = crate::bill::party_of(conn, voucher, group) {
            return Ok(party.name);
        }
    }

    // Account to account: the two sides, in the order the voucher wrote them.
    let mut debits: Vec<&str> = Vec::new();
    let mut credits: Vec<&str> = Vec::new();
    for entry in &voucher.entries {
        if entry.side == Side::Debit {
            debits.push(entry.ledger_name.as_str());
        } else {
            credits.push(entry.ledger_name.as_str());
        }
    }
    if debits.is_empty() && credits.is_empty() {
        return Ok(String::new());
    }
    Ok(format!("{} / {}", debits.join(", "), credits.join(", ")))
}

// ---------------------------------------------------------------------------
// group vouchers: every voucher that touched one group
// ---------------------------------------------------------------------------
//
// A register answers "what is in the sale book". This answers the other half of the question a
// shopkeeper asks while he is reading the chart: "what has been written against *this* group".
// A group is not an account, it is a branch -- Sundry Debtors holds Ram Traders today and three
// more parties tomorrow, and Current Assets holds that and the cash box as well -- so the
// vouchers counted are the ones whose legs landed anywhere on the branch.
//
// Two things it deliberately does not do. It does not add up the group's **balance**: the trial
// balance and the chart already do that, and a second arithmetic is a second answer to the same
// question. And it does not count a voucher twice for touching two ledgers under the same group:
// the contra that moved the cash into the bank is one line on the report, not two.

/// The report's own name: the string the picker, the file name and the JSON envelope use.
pub const GROUP_VOUCHERS_NAME: &str = "group_vouchers";

/// One group's vouchers: the group asked for, the branch it counts, and every voucher whose legs
/// landed anywhere on it.
///
/// The rows are the register's rows, because it is the register's question -- which paper, when,
/// about whom, and for how much -- asked of a branch of the chart instead of a voucher type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupVouchers {
    /// The group as the chart spells it: `Current Assets`.
    pub group: String,
    /// Its nature, read off the chart and never guessed: `asset`, `liability`, ...
    pub nature: String,
    /// How many groups were counted: the one asked for and every group under it.
    pub groups: usize,
    /// How many ledgers hang on the branch. A master is not dated, so the window does not move
    /// this figure -- the rule [`Statistics`] reads out loud.
    pub ledgers: usize,
    pub from: Option<String>,
    pub to: Option<String>,
    pub rows: Vec<RegisterRow>,
    /// The total of the vouchers that still stand.
    pub total: i64,
    /// How many rows are cancelled: `rows.len() - live`, without counting twice.
    pub cancelled_count: usize,
}

impl GroupVouchers {
    /// The name a heading and a file both use: `group_vouchers`.
    pub fn name(&self) -> &'static str {
        GROUP_VOUCHERS_NAME
    }

    /// How many lines the report has, cancelled ones included.
    pub fn count(&self) -> usize {
        self.rows.len()
    }

    /// Is there nothing in the window?
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// How many lines still stand.
    pub fn live(&self) -> usize {
        self.rows.len() - self.cancelled_count
    }
}

/// Every voucher that touched one group, over one window.
///
/// A blank group is refused rather than answered with every voucher: a report about one group
/// with no group named is not a report. A group nobody has posted to answers with an empty list,
/// because a company the day after it was created is a normal state and every screen still has
/// to draw.
pub fn group_vouchers(
    conn: &Connection,
    company_id: i64,
    group: &str,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<GroupVouchers> {
    let name = group.trim();
    if name.is_empty() {
        return Err(BookselfError::validation(
            "pick a group first — group vouchers is about one group",
        ));
    }
    let chart = coa::groups(conn, company_id)?;
    let Some(wanted) = chart.iter().find(|row| row.name.eq_ignore_ascii_case(name)) else {
        return Err(BookselfError::validation(format!(
            "there is no group called {name}"
        )));
    };
    let branch = branch_of(&chart, wanted.id);

    // Which group each ledger hangs on, in one query; then the vouchers the engine already loads
    // are read against it. A voucher matches when **one of its own legs** landed on the branch.
    // A document has no legs at all, which is why no order and no challan is ever on this list --
    // the same reason it is on no trial balance.
    let mut hung_on: HashMap<i64, i64> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT id, group_id FROM ledger WHERE company_id = ?1")?;
        let rows = stmt.query_map([company_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (ledger_id, group_id) = row?;
            hung_on.insert(ledger_id, group_id);
        }
    }
    let ledgers = hung_on.values().filter(|id| branch.contains(*id)).count();

    let from = given_date(from)?;
    let to = given_date(to)?;
    let vouchers = voucher::list(
        conn,
        company_id,
        &VoucherFilter {
            kind: None,
            date_from: from.as_deref(),
            date_to: to.as_deref(),
            limit: None,
            // A cancelled voucher stays on the list, marked and out of the total: the register's
            // rule, and this is a register asked of a group.
            include_cancelled: true,
        },
    )?;

    let mut report = GroupVouchers {
        group: wanted.name.clone(),
        nature: wanted.nature.clone(),
        groups: branch.len(),
        ledgers,
        from,
        to,
        rows: Vec::new(),
        total: 0,
        cancelled_count: 0,
    };
    for voucher in &vouchers {
        let touched = voucher.entries.iter().any(|entry| {
            hung_on
                .get(&entry.ledger_id)
                .is_some_and(|id| branch.contains(id))
        });
        if !touched {
            continue;
        }
        let cancelled = voucher.is_cancelled();
        let amount = voucher.total();
        if cancelled {
            report.cancelled_count += 1;
        } else {
            report.total += amount;
        }
        report.rows.push(RegisterRow {
            date: voucher.date.clone(),
            number: voucher.number.clone(),
            particulars: particulars_of(conn, voucher)?,
            narration: voucher.narration.clone(),
            amount,
            cancelled,
        });
    }
    Ok(report)
}

/// The group and everything hanging under it, by id.
///
/// A loop rather than a recursion, and it stops when a pass adds nothing: the window cannot make
/// a loop in the chart, but a hand-edited file could, and a report that never comes back is worse
/// than a report that is wrong.
fn branch_of(chart: &[GroupRow], root: i64) -> HashSet<i64> {
    let mut counted = HashSet::from([root]);
    let mut grew = true;
    while grew {
        grew = false;
        for row in chart {
            if let Some(parent) = row.parent {
                if counted.contains(&parent) && counted.insert(row.id) {
                    grew = true;
                }
            }
        }
    }
    counted
}

// ---------------------------------------------------------------------------
// statistics: what the shop did, counted
// ---------------------------------------------------------------------------

/// One kind's share of the shop's activity: how many vouchers, how many of those were
/// cancelled, and the rupees the live ones moved.
///
/// A document moves no money, so its amount is `0` -- the count is still the truth about
/// the paper a shop pushed on that day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindTally {
    pub kind: VoucherType,
    /// Vouchers that still stand.
    pub live: usize,
    /// Vouchers that were voided: on the list, out of the total, same rule as a register.
    pub cancelled: usize,
    /// The rupees the live vouchers moved. Always `0` for a document.
    pub amount: i64,
}

/// The busiest day in the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyDay {
    pub date: String,
    pub vouchers: usize,
    pub amount: i64,
}

/// The shop, counted: masters, vouchers by kind, and the days they landed on.
///
/// Nothing here is a new reading of the books -- every figure is a count of what the other
/// reports already add up. That is the point of the screen: a shopkeeper asks *how much did I
/// write this month* as often as *what is my profit*, and the answer should not be a hunt
/// through six reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statistics {
    pub from: Option<String>,
    pub to: Option<String>,
    /// Ledgers on the chart of accounts.
    pub ledgers: usize,
    /// Groups a ledger can hang under.
    pub groups: usize,
    /// Items on the stock master, retired ones included.
    pub items: usize,
    /// How many of those are retired.
    pub retired_items: usize,
    /// One row per kind that did something in the window, in the voucher screens' order.
    pub kinds: Vec<KindTally>,
    /// Vouchers that still stand, every kind.
    pub live: usize,
    /// Vouchers that were voided in the window.
    pub cancelled: usize,
    /// Ledger lines the live vouchers wrote: what the books actually hold.
    pub entries: usize,
    /// How many different days the shop posted on.
    pub days_worked: usize,
    pub first_day: Option<String>,
    pub last_day: Option<String>,
    /// The day with the most vouchers on it, the earliest such day on a tie.
    pub busiest: Option<BusyDay>,
}

impl Statistics {
    /// Nothing was posted in the window. The masters are still counted -- they are there
    /// whether or not the shop sold anything.
    pub fn is_empty(&self) -> bool {
        self.live == 0 && self.cancelled == 0
    }

    /// Everything that was written, cancelled ones included.
    pub fn total(&self) -> usize {
        self.live + self.cancelled
    }

    /// The rupees every live voucher moved, whatever kind it was.
    pub fn amount(&self) -> i64 {
        self.kinds.iter().map(|tally| tally.amount).sum()
    }
}

/// Every kind the books can hold, money first: the order a tally list reads in.
fn every_kind() -> impl Iterator<Item = VoucherType> {
    VoucherType::ALL.into_iter().chain(VoucherType::DOCUMENTS)
}

/// The shop, counted, over one window.
///
/// One walk of the vouchers answers everything the screen asks: the tally per kind, the
/// total, the ledger lines, and the days -- so the counts cannot disagree with each other
/// the way two queries would. A cancelled voucher is counted as cancelled and nothing else:
/// it is not work that stands, so it is not on the days, not in the lines and not in the
/// rupees. A blank date is no window, as everywhere else in the engine.
pub fn statistics(
    conn: &Connection,
    company_id: i64,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<Statistics> {
    let from = given_date(from)?;
    let to = given_date(to)?;

    // One row per voucher and nothing else: the counts, the days and the rupees are all in the
    // voucher row and its total. Reading the vouchers the old way built every voucher with every
    // ledger line attached -- a fetch per voucher, four million of them on a ten-lakh book -- to
    // answer questions a single grouped scan answers: thirty-nine seconds became a second.
    let summaries = voucher::summaries(
        conn,
        company_id,
        &VoucherFilter {
            kind: None,
            date_from: from.as_deref(),
            date_to: to.as_deref(),
            limit: None,
            include_cancelled: true,
        },
    )?;

    // How many ledger lines the live vouchers have between them, which the report calls
    // `entries`. The count is kept on the voucher (schema v18), so this adds a lakh small numbers
    // together instead of walking thirty-six lakh legs to count them.
    let entries: i64 = conn.query_row(
        "SELECT COALESCE(SUM(entry_count), 0) FROM voucher
         WHERE company_id = ?1 AND cancelled_at IS NULL
           AND (?2 IS NULL OR date >= ?2)
           AND (?3 IS NULL OR date <= ?3)",
        rusqlite::params![company_id, from, to],
        |row| row.get(0),
    )?;

    // Masters are not dated: a ledger is on the chart whether it was used this month or not.
    let all_items = items::list(conn, company_id, false)?;
    let active_items = items::list(conn, company_id, true)?;

    let mut tallies: Vec<KindTally> = every_kind()
        .map(|kind| KindTally {
            kind,
            live: 0,
            cancelled: 0,
            amount: 0,
        })
        .collect();

    let mut statistics = Statistics {
        from,
        to,
        ledgers: ledger::list(conn, company_id, None)?.len(),
        groups: ledger::list_groups(conn, company_id)?.len(),
        items: all_items.len(),
        retired_items: all_items.len().saturating_sub(active_items.len()),
        kinds: Vec::new(),
        live: 0,
        cancelled: 0,
        entries: 0,
        days_worked: 0,
        first_day: None,
        last_day: None,
        busiest: None,
    };

    // One entry per day that had work on it: how many vouchers, and what they moved.
    let mut days: BTreeMap<String, (usize, i64)> = BTreeMap::new();

    for summary in &summaries {
        let Some(tally) = tallies
            .iter_mut()
            .find(|tally| tally.kind == summary.voucher_type)
        else {
            continue;
        };
        if summary.is_cancelled() {
            tally.cancelled += 1;
            statistics.cancelled += 1;
            continue;
        }
        let amount = summary.total;
        tally.live += 1;
        tally.amount += amount;
        statistics.live += 1;
        let day = days.entry(summary.date.clone()).or_insert((0, 0));
        day.0 += 1;
        day.1 += amount;
    }
    statistics.entries = entries as usize;

    statistics.kinds = tallies
        .into_iter()
        .filter(|tally| tally.live > 0 || tally.cancelled > 0)
        .collect();
    statistics.days_worked = days.len();
    // A `BTreeMap` walks its keys in order, so the first and last day are its ends.
    statistics.first_day = days.keys().next().cloned();
    statistics.last_day = days.keys().next_back().cloned();
    // The busiest day, and on a tie the earlier one: two shops with the same numbers should
    // read the same line.
    statistics.busiest = days
        .into_iter()
        .max_by(|a, b| a.1 .0.cmp(&b.1 .0).then_with(|| b.0.cmp(&a.0)))
        .map(|(date, (vouchers, amount))| BusyDay {
            date,
            vouchers,
            amount,
        });

    Ok(statistics)
}
