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

use crate::company::fiscal_year_range;
use crate::dates;
use crate::error::{BookselfError, Result};
use crate::ledger;
use crate::models::{Company, LedgerBalance, Side, Voucher};
use crate::voucher::{self, VoucherFilter};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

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

    let mut movement_stmt = conn.prepare(
        "SELECT e.ledger_id,
                SUM(CASE WHEN e.side = 'debit'  THEN e.amount ELSE 0 END) AS debits,
                SUM(CASE WHEN e.side = 'credit' THEN e.amount ELSE 0 END) AS credits
         FROM voucher_entry e JOIN voucher v ON v.id = e.voucher_id
         WHERE v.company_id = ?1
           AND v.cancelled_at IS NULL
           AND (?2 IS NULL OR v.date >= ?2)
           AND (?3 IS NULL OR v.date <= ?3)
         GROUP BY e.ledger_id",
    )?;
    let mut movements: std::collections::HashMap<i64, (i64, i64)> =
        std::collections::HashMap::new();
    let rows = movement_stmt.query_map(params![company_id, from, to], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (ledger_id, debits, credits) = row?;
        movements.insert(ledger_id, (debits, credits));
    }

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
        "SELECT v.date, v.number, v.id, e.side, e.amount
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
        ))
    })?;

    let mut running = opening;
    let mut out = Vec::new();
    for row in raw {
        let (date, number, voucher_id, side, amount) = row?;
        let debit = if side == "debit" { amount } else { 0 };
        let credit = if side == "credit" { amount } else { 0 };
        running += debit - credit;
        out.push(StatementRow {
            date,
            number,
            particulars: contra_particulars(conn, voucher_id, ledger.id)?,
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
}

pub fn snapshot(conn: &Connection, company: &Company) -> Result<Snapshot> {
    let tb = trial_balance(conn, company.id, None)?;
    let balances = ledger_balances(conn, company.id, None, None, true)?;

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
        trial_balance_ok: tb.balanced(),
        total_debit: tb.total_debit,
        total_credit: tb.total_credit,
        cash_and_bank: sum_for("Cash-in-Hand") + sum_for("Bank Accounts"),
        receivables: sum_for("Sundry Debtors"),
        payables: -sum_for("Sundry Creditors"),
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
