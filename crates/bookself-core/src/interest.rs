//! Interest on what is overdue: the money a shop charges a customer for being kept waiting, and
//! the money a supplier charges the shop for the same.
//!
//! The figure is **simple interest on the open part of a bill, counted from the day the money was
//! due** -- the due date bill-wise already works out: the bill's own date plus the credit days
//! entered on it, and the bill's own date when none were. A bill that is not late yet earns
//! nothing, because a shop charges for being kept waiting and not for being owed.
//!
//! The rate is the one on the ledger's own master (`ledger.interest_rate`, basis points a year,
//! 1800 = 18.00%). A party with no rate has no interest and does not appear at all: a zero here
//! means "the shop does not charge this one", which is nearly every party until it is filled in.
//!
//! Nothing in this module posts. An interest figure is a **report** until the shop decides to
//! charge it: the journal that takes it into the books needs an interest ledger and a date, and
//! both are the shopkeeper's decisions, not the engine's. Until then this is the sheet read
//! before that call is made.
//!
//! The walk is bill-wise's walk. [`crate::billwise::both`] has already opened every bill and
//! settled the receipts against it, so an interest sheet is that sheet read with a rate and a
//! count of days on it -- the same figures to the paisa, plus arithmetic.

use crate::billwise;
use crate::error::Result;
use crate::models::Company;
use crate::reports::AgeingSide;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The year an annual rate is a year of: 365 days, flat.
///
/// A leap day does not make a shop's rate wrong, and counting a real year would make the same
/// bill cost more in a leap February than in a March of the same length -- a difference no
/// shopkeeper could explain to the party paying it.
pub const YEAR_DAYS: i64 = 365;

/// Basis points to a rupee: 10,000 basis points is 100%.
pub const BASIS_POINTS: i64 = 10_000;

/// One party's interest: what it is late with, how late, and what that comes to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Line {
    pub ledger_id: i64,
    pub party: String,
    /// The rate on the ledger, in basis points a year: 1800 is 18.00%.
    pub rate_bp: i64,
    /// The open part of the bills that are past their due date, in paise. A bill that is not
    /// late is not in it, and neither is the paid part of a late one.
    pub principal: i64,
    /// How many late bills make up [`Line::principal`].
    pub bills: usize,
    /// The longest any of them has been late, in days: the number a shop quotes down the phone.
    pub oldest_overdue: i64,
    /// Simple interest on each late bill from its due date to the report's day, in paise.
    pub interest: i64,
}

/// One side of the books: customers who owe the shop, or suppliers the shop owes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Side {
    pub side: AgeingSide,
    /// Parties with something late and a rate to charge on it, most interest first.
    pub lines: Vec<Line>,
    /// What is late on this side, in paise.
    pub principal: i64,
    /// What the interest on it comes to, in paise: the sum of the rows.
    pub interest: i64,
}

impl Side {
    /// True when nobody on this side is late with anything the shop charges for.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// One party's row, when it has one.
    pub fn line_of<'a>(&'a self, party: &str) -> Option<&'a Line> {
        self.lines.iter().find(|line| line.party == party)
    }
}

/// Both sides as at one day: what the Reports screen draws and what `interest` exports.
///
/// A shop reads the two sides as one page -- interest it earns on top, interest it owes under it
/// -- so the engine hands them over together, already dated.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Interest {
    pub as_on: String,
    pub receivable: Side,
    pub payable: Side,
}

impl Interest {
    /// True when neither side has a row: no party is late, or no party has a rate.
    pub fn is_empty(&self) -> bool {
        self.receivable.is_empty() && self.payable.is_empty()
    }

    /// Interest earned less interest owed, in paise.
    pub fn net(&self) -> i64 {
        self.receivable.interest - self.payable.interest
    }
}

/// Both sides as at a day (the book's own last day when `as_on` is empty).
pub fn both(conn: &Connection, company: &Company, as_on: Option<&str>) -> Result<Interest> {
    let bills = billwise::both(conn, company, as_on)?;
    let rates = rates(conn, company.id)?;
    Ok(Interest {
        as_on: bills.as_on.clone(),
        receivable: side(&bills.receivable, &rates),
        payable: side(&bills.payable, &rates),
    })
}

/// Every ledger's rate, by id. A ledger with no rate is left out, so a lookup that misses is a
/// party the shop charges nothing -- not an error.
fn rates(conn: &Connection, company_id: i64) -> Result<HashMap<i64, i64>> {
    let mut stmt = conn.prepare(
        "SELECT id, interest_rate FROM ledger
          WHERE company_id = ?1 AND interest_rate > 0",
    )?;
    let rows = stmt.query_map([company_id], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
    })?;
    let mut rates = HashMap::new();
    for row in rows {
        let (id, rate) = row?;
        rates.insert(id, rate);
    }
    Ok(rates)
}

/// One side of a bill-wise sheet, read with rates and days on it.
fn side(book: &billwise::BillWise, rates: &HashMap<i64, i64>) -> Side {
    let mut lines: Vec<Line> = Vec::new();
    for party in &book.parties {
        let Some(rate_bp) = rates.get(&party.ledger_id).copied() else {
            continue;
        };
        let late: Vec<&billwise::Bill> = party
            .bills
            .iter()
            .filter(|bill| bill.is_overdue())
            .collect();
        if late.is_empty() {
            continue;
        }
        let principal: i64 = late.iter().map(|bill| bill.balance).sum();
        let interest: i64 = late
            .iter()
            .map(|bill| charge(bill.balance, rate_bp, bill.overdue))
            .sum();
        // Nothing to charge is nothing to show: a rate so small, or a bill so new, that the
        // interest has not reached a paisa yet is a row of zeroes and a question on the phone.
        if interest <= 0 {
            continue;
        }
        lines.push(Line {
            ledger_id: party.ledger_id,
            party: party.party.clone(),
            rate_bp,
            principal,
            bills: late.len(),
            oldest_overdue: late.iter().map(|bill| bill.overdue).max().unwrap_or(0),
            interest,
        });
    }
    // Most interest first: the row a shop rings about is the one at the top.
    lines.sort_by(|a, b| {
        b.interest
            .cmp(&a.interest)
            .then_with(|| a.party.cmp(&b.party))
    });
    let principal = lines.iter().map(|line| line.principal).sum();
    let interest = lines.iter().map(|line| line.interest).sum();
    Side {
        side: book.side,
        lines,
        principal,
        interest,
    }
}

/// Simple interest on `principal` for `days` at `rate_bp` a year, in paise, rounded down.
///
/// Rounded down and not to the nearest paisa, on purpose: the paisa the shop does not charge is
/// the one it cannot be accused of inventing. The multiplication is in `i128` because ten lakh
/// vouchers' worth of a party's bill times a rate times a year of days is more than a `i64` will
/// hold on a bad day.
pub fn charge(principal: i64, rate_bp: i64, days: i64) -> i64 {
    if principal <= 0 || rate_bp <= 0 || days <= 0 {
        return 0;
    }
    let top = i128::from(principal) * i128::from(rate_bp) * i128::from(days);
    (top / i128::from(BASIS_POINTS * YEAR_DAYS)) as i64
}
