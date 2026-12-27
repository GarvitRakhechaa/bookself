//! Bank statements: read the CSV a bank gives you, and see how it lines up with the books.
//!
//! Two separate jobs, deliberately kept apart:
//!
//! * [`BankStatement::parse`] turns a bank's CSV into lines. Indian banks disagree about
//!   column names, date order and how they write a withdrawal, so the reader is forgiving
//!   about shape and strict about meaning: no date column or no amount column is an error,
//!   never a guess.
//! * [`reconcile`] matches those lines against one ledger's statement, by amount and by a
//!   date window, and lists what only the bank has and what only the books have.
//!
//! **What this does not do: post anything.** A bank line says "UPI/RAM TRADERS/4471"; which
//! ledger that belongs to, and whether it is a sale or a loan, is a judgement about the
//! shop, not about the file. The screen shows the two sides; the bookkeeper decides, and
//! posts the entry through the same voucher forms as always.

use crate::dates;
use crate::error::{BookselfError, Result};
use crate::money;
use crate::reports;
use rusqlite::Connection;

/// One line of a bank statement, as the bank wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementLine {
    /// ISO date, normalised from whatever the bank wrote.
    pub date: String,
    pub narration: String,
    /// Signed paise from the account holder's side: positive is money in, negative money
    /// out. A deposit is a credit in the bank's own words, which is a debit in the books.
    pub amount: i64,
    /// The bank's running balance after this line, when the file has one.
    pub balance: Option<i64>,
}

/// A whole statement file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BankStatement {
    pub lines: Vec<StatementLine>,
    /// The balance on the last line that carried one.
    pub closing_balance: Option<i64>,
}

impl BankStatement {
    /// Read a bank's CSV.
    pub fn parse(text: &str) -> Result<BankStatement> {
        let rows = rows(text);
        if rows.is_empty() {
            return Err(BookselfError::validation("the file is empty"));
        }

        // Banks put the account number and the period above the table, so the header is
        // whichever row names a date and an amount -- not necessarily the first.
        let (header_index, columns) = rows
            .iter()
            .enumerate()
            .find_map(|(index, row)| columns(row).map(|columns| (index, columns)))
            .ok_or_else(|| {
                BookselfError::validation(
                    "no header row with a date and an amount column was found",
                )
            })?;

        let mut statement = BankStatement::default();
        for row in rows.iter().skip(header_index + 1) {
            let Some(date) = row.get(columns.date).and_then(|cell| date_of(cell)) else {
                // A closing line, a page footer, or a line with no date: not a transaction.
                continue;
            };
            let Some(amount) = columns.amount_of(row) else {
                continue;
            };
            let narration = columns
                .narration
                .and_then(|index| row.get(index))
                .map(|text| text.trim().to_string())
                .unwrap_or_default();
            let balance = columns
                .balance
                .and_then(|index| row.get(index))
                .and_then(|cell| amount_of(cell));
            if let Some(balance) = balance {
                statement.closing_balance = Some(balance);
            }
            statement.lines.push(StatementLine {
                date,
                narration,
                amount,
                balance,
            });
        }

        if statement.lines.is_empty() {
            return Err(BookselfError::validation(
                "the header was found but no line had both a date and an amount",
            ));
        }
        Ok(statement)
    }

    /// The first and last date the statement covers.
    pub fn period(&self) -> Option<(String, String)> {
        let first = self.lines.first()?.date.clone();
        let last = self.lines.last()?.date.clone();
        Some((first.min(last.clone()), last))
    }

    /// Everything that came in, and everything that went out, in paise.
    pub fn totals(&self) -> (i64, i64) {
        let mut money_in = 0;
        let mut money_out = 0;
        for line in &self.lines {
            if line.amount >= 0 {
                money_in += line.amount;
            } else {
                money_out += -line.amount;
            }
        }
        (money_in, money_out)
    }
}

/// One line of the ledger's own statement, as the books have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookLine {
    pub date: String,
    pub voucher: String,
    pub particulars: String,
    /// Signed paise in the bank's direction: positive is money into the account.
    pub amount: i64,
}

/// A statement line and the book line it turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankMatch {
    pub statement: StatementLine,
    pub book: BookLine,
    /// How many days apart the two dates are; zero when they agree.
    pub gap_days: i64,
}

/// The two sides, and the three lists that matter: what matched, what only the bank has
/// (an unpresented cheque, a bank charge, a wrong amount in the books), and what only the
/// books have (a payment the bank has not seen yet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconciliation {
    pub ledger_name: String,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    pub matched: Vec<BankMatch>,
    pub only_in_statement: Vec<StatementLine>,
    pub only_in_books: Vec<BookLine>,
    /// Closing balance the bank states, when the file carries one.
    pub statement_closing: Option<i64>,
    /// Closing balance the books show for the ledger at the end of the statement period.
    pub book_closing: i64,
}

impl Reconciliation {
    /// Matched, statement-only and books-only, as three counts for a one-line summary.
    pub fn counts(&self) -> (usize, usize, usize) {
        (
            self.matched.len(),
            self.only_in_statement.len(),
            self.only_in_books.len(),
        )
    }

    /// Bank closing less book closing: zero when the two agree, `None` when the file did
    /// not say what the bank thinks the balance is.
    ///
    /// It is not an error when this is not zero: a cheque written on the 30th and cleared
    /// on the 2nd makes the two sides differ by exactly that cheque until it clears.
    pub fn difference(&self) -> Option<i64> {
        self.statement_closing
            .map(|closing| closing - self.book_closing)
    }
}

/// Match a statement against one ledger's own statement, allowing `window_days` of drift
/// between the date the bank used and the date in the books.
///
/// Three days is the usual window for an Indian bank: a cheque written on Friday is often
/// cleared on Monday. The window is a parameter rather than a constant so a caller -- and a
/// test -- can say what it means.
pub fn reconcile(
    conn: &Connection,
    company_id: i64,
    ledger_name: &str,
    statement: &BankStatement,
    window_days: i64,
) -> Result<Reconciliation> {
    let (start, end) = statement
        .period()
        .unwrap_or_else(|| (dates::today(), dates::today()));

    let book = reports::ledger_statement(conn, company_id, ledger_name, Some(&start), Some(&end))?;
    let lines: Vec<BookLine> = book
        .rows
        .iter()
        .map(|row| BookLine {
            date: row.date.clone(),
            voucher: row.number.clone(),
            particulars: row.particulars.clone(),
            amount: row.debit - row.credit,
        })
        .collect();

    let mut used = vec![false; lines.len()];
    let mut matched = Vec::new();
    let mut only_in_statement = Vec::new();

    for line in &statement.lines {
        let mut best: Option<(usize, i64)> = None;
        for (index, candidate) in lines.iter().enumerate() {
            if used[index] || candidate.amount != line.amount {
                continue;
            }
            let Ok(gap) = dates::days_between(&candidate.date, &line.date) else {
                continue;
            };
            let gap = gap.abs();
            if gap > window_days {
                continue;
            }
            // Closest date wins; the first one wins a tie, and the books are in date order.
            match best {
                Some((_, best_gap)) if best_gap <= gap => {}
                _ => best = Some((index, gap)),
            }
        }
        match best {
            Some((index, gap)) => {
                used[index] = true;
                matched.push(BankMatch {
                    statement: line.clone(),
                    book: lines[index].clone(),
                    gap_days: gap,
                });
            }
            None => only_in_statement.push(line.clone()),
        }
    }

    let only_in_books = lines
        .iter()
        .enumerate()
        .filter(|(index, _)| !used[*index])
        .map(|(_, line)| line.clone())
        .collect();

    Ok(Reconciliation {
        ledger_name: ledger_name.to_string(),
        period_start: Some(start),
        period_end: Some(end),
        matched,
        only_in_statement,
        only_in_books,
        statement_closing: statement.closing_balance,
        book_closing: book.closing,
    })
}

// ---------------------------------------------------------------------------
// the CSV reader: forgiving about shape, strict about meaning
// ---------------------------------------------------------------------------

/// The columns a header row named, by index.
struct Columns {
    date: usize,
    narration: Option<usize>,
    withdrawal: Option<usize>,
    deposit: Option<usize>,
    amount: Option<usize>,
    kind: Option<usize>,
    balance: Option<usize>,
}

impl Columns {
    /// The signed amount for a row, from a withdrawal/deposit pair when the file has one,
    /// or from a single amount column with a Dr/Cr marker when it does not.
    fn amount_of(&self, row: &[String]) -> Option<i64> {
        let at = |index: Option<usize>| -> Option<i64> {
            index
                .and_then(|index| row.get(index))
                .and_then(|cell| amount_of(cell))
        };
        if let Some(out) = at(self.withdrawal) {
            return Some(-out.abs());
        }
        if let Some(incoming) = at(self.deposit) {
            return Some(incoming.abs());
        }
        let value = at(self.amount)?;
        let marker = self
            .kind
            .and_then(|index| row.get(index))
            .map(|cell| cell.trim().to_ascii_lowercase())
            .unwrap_or_default();
        // "Dr" on a bank statement means the bank debited the account: money went out.
        if marker.starts_with("dr") && value > 0 {
            return Some(-value);
        }
        Some(value)
    }
}

fn columns(header: &[String]) -> Option<Columns> {
    let names: Vec<String> = header
        .iter()
        .map(|cell| cell.trim().to_ascii_lowercase())
        .collect();
    let find = |needles: &[&str], avoid: Option<&str>| -> Option<usize> {
        names.iter().position(|name| {
            needles.iter().any(|needle| name.contains(needle))
                && avoid.map(|avoid| !name.contains(avoid)).unwrap_or(true)
        })
    };

    // "Transaction date" and "Txn date" beat a plain "Value date", which is the date the
    // money settled, not the date of the transaction.
    let date = find(&["txn date", "transaction date"], None)
        .or_else(|| find(&["date"], Some("value")))
        .or_else(|| find(&["date"], None))?;

    let narration = find(
        &[
            "narration",
            "description",
            "particulars",
            "remarks",
            "details",
        ],
        None,
    );
    let withdrawal = find(&["withdrawal", "withdrawals", "debit"], None);
    let deposit = find(&["deposit", "deposits", "credit"], None);
    let amount = if withdrawal.is_none() && deposit.is_none() {
        find(&["amount"], None)
    } else {
        None
    };
    if withdrawal.is_none() && deposit.is_none() && amount.is_none() {
        return None;
    }

    Some(Columns {
        date,
        narration,
        withdrawal,
        deposit,
        amount,
        kind: find(&["dr/cr", "dr / cr", "type"], None),
        balance: find(&["balance"], None),
    })
}

/// Split the file into rows of cells, honouring quotes the way a bank's export does:
/// `"UPI/RAM TRADERS, JAIPUR"` is one cell, not two.
fn rows(text: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        out.push(cells(line));
    }
    out
}

fn cells(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => {
                out.push(current.trim().to_string());
                current = String::new();
            }
            '\t' if !quoted => {
                out.push(current.trim().to_string());
                current = String::new();
            }
            _ => current.push(ch),
        }
    }
    out.push(current.trim().to_string());
    out
}

/// `500.00`, `1,234.56`, `(500.00)`, `500.00 Dr`, `-500` -- all of them, or `None` when the
/// cell is blank or words.
fn amount_of(cell: &str) -> Option<i64> {
    let text = cell.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(paise) = money::parse_amount(text) {
        return Some(paise);
    }
    // A trailing Dr/Cr marker, which some exports put in the amount cell itself.
    let lower = text.to_ascii_lowercase();
    let stripped = lower
        .strip_suffix("dr")
        .or_else(|| lower.strip_suffix("cr"))
        .map(str::trim)?;
    let paise = money::parse_amount(stripped).ok()?;
    if lower.ends_with("dr") {
        Some(-paise.abs())
    } else {
        Some(paise.abs())
    }
}

/// `2026-04-01`, `01/04/2026`, `01-04-2026`, `01.04.2026` -- normalised to ISO.
fn date_of(cell: &str) -> Option<String> {
    let text = cell.trim();
    if text.is_empty() {
        return None;
    }
    if dates::validate(text).is_ok() {
        return Some(text.to_string());
    }
    let parts: Vec<&str> = text.split(['/', '-', '.']).collect();
    if parts.len() != 3 {
        return None;
    }
    let day: u32 = parts[0].trim().parse().ok()?;
    let month: u32 = parts[1].trim().parse().ok()?;
    let year: i64 = parts[2].trim().parse().ok()?;
    let iso = format!("{year:04}-{month:02}-{day:02}");
    dates::validate(&iso).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_narration_stays_one_cell() {
        let cells = cells(r#"01/04/2026,"UPI/RAM TRADERS, JAIPUR",-500.00,1000.00"#);
        assert_eq!(cells[1], "UPI/RAM TRADERS, JAIPUR");
        assert_eq!(cells.len(), 4);
    }

    #[test]
    fn amounts_and_dates_arrive_in_every_shape_a_bank_uses() {
        assert_eq!(amount_of("1,234.56"), Some(123_456));
        assert_eq!(amount_of("(500.00)"), Some(-50_000));
        assert_eq!(amount_of("500.00 Dr"), Some(-50_000));
        assert_eq!(amount_of("500.00 Cr"), Some(50_000));
        assert_eq!(amount_of(""), None);
        assert_eq!(amount_of("opening balance"), None);

        assert_eq!(date_of("01/04/2026").as_deref(), Some("2026-04-01"));
        assert_eq!(date_of("01-04-2026").as_deref(), Some("2026-04-01"));
        assert_eq!(date_of("2026-04-01").as_deref(), Some("2026-04-01"));
        assert_eq!(date_of("31/02/2026"), None, "31 February is not a date");
    }
}
