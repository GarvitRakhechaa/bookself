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
//! The sheet is a **report** until the shop decides to charge it. [`both`] only reads; [`post`]
//! is the press that takes it into the books, and it is a press on purpose: an interest figure
//! the shop never agreed to is a party ringing up about a bill it never saw. One journal goes in
//! per party, dated the sheet's own as-on day, for the interest that party's late bills have
//! come to:
//!
//! * a customer who kept the shop waiting -- the party **debited** (he owes it now), interest
//!   credited to [`crate::chart::LEDGER_INTEREST_INCOME`], because the money is earned and not a
//!   correction of the sale;
//! * a supplier the shop kept waiting -- interest debited to
//!   [`crate::chart::LEDGER_INTEREST_EXPENSE`], the party **credited**, because the shop owes it.
//!
//! Both ledgers are created the first time a shop charges anybody, the way TCS Payable is: a
//! shop that charges nothing has no business reading an account it has never touched. No GST leg
//! is written -- this is the plain money charge, and a shop that has to put tax on it raises a
//! debit note, which is a different paper with a different number series.
//!
//! Interest is charged on **bills**, never on interest. The journals this module writes land in
//! the bill-wise sheet as on-account rows like any other journal debit -- the shop chases them
//! there, and they are part of what the party owes -- but [`both`] leaves this module's own
//! journals out of the base it charges on, so yesterday's charge does not earn today's. That is
//! what "simple" means, and it is the only reading a party in an argument will accept.
//!
//! Pressing twice does not charge twice. Every journal this module writes opens with
//! [`MARKER`] and the day, and a party that already has one of those on that day is left alone
//! and counted in [`Charged::skipped`] instead. A cancelled one does not count, so cancelling
//! the journal and pressing again re-posts it -- the deliberate way to correct a figure.
//!
//! The walk is bill-wise's walk. [`crate::billwise::both`] has already opened every bill and
//! settled the receipts against it, so an interest sheet is that sheet read with a rate and a
//! count of days on it -- the same figures to the paisa, plus arithmetic.

use crate::billwise;
use crate::chart;
use crate::editlog;
use crate::error::Result;
use crate::ledger;
use crate::models::{Company, Voucher, VoucherType};
use crate::money;
use crate::reports::AgeingSide;
use crate::voucher::{self, LineInput};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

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
    let ours = our_journals(conn, company.id)?;
    Ok(Interest {
        as_on: bills.as_on.clone(),
        receivable: side(&bills.receivable, &rates, &ours),
        payable: side(&bills.payable, &rates, &ours),
    })
}

/// The interest journals this module has already written: the rows the sheet must not charge
/// interest on again.
///
/// A journal that debits a customer is a bill to bill-wise -- an on-account one, since it is not
/// a sale -- so without this list the charge of the first of the month would be part of what the
/// first of the next month is charged on, and a shop charging 18% a year would be compounding it
/// twelve times a year without ever deciding to.
fn our_journals(conn: &Connection, company_id: i64) -> Result<HashSet<i64>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM voucher
          WHERE company_id = ?1 AND voucher_type = ?2 AND narration LIKE ?3",
    )?;
    let rows = stmt.query_map(
        params![
            company_id,
            VoucherType::Journal.as_str(),
            format!("{MARKER}%")
        ],
        |row| row.get::<_, i64>(0),
    )?;
    let mut ids = HashSet::new();
    for row in rows {
        ids.insert(row?);
    }
    Ok(ids)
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
fn side(book: &billwise::BillWise, rates: &HashMap<i64, i64>, ours: &HashSet<i64>) -> Side {
    let mut lines: Vec<Line> = Vec::new();
    for party in &book.parties {
        let Some(rate_bp) = rates.get(&party.ledger_id).copied() else {
            continue;
        };
        // Late, and not this module's own charge: see [`our_journals`].
        let late: Vec<&billwise::Bill> = party
            .bills
            .iter()
            .filter(|bill| bill.is_overdue() && !ours.contains(&bill.voucher_id))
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

// ---------------------------------------------------------------------------
// taking the sheet into the books
// ---------------------------------------------------------------------------

/// The words every journal this module writes begins with, then the sheet's own day.
///
/// It exists for one reason: a shop can press the same button twice, and the second press must
/// not charge a party twice. The day is in the marker because interest charged on the same party
/// on a later day is a **new** charge and must be allowed.
pub const MARKER: &str = "Interest on what was late as on ";

/// One party's charge, once it is in the books.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Charge {
    pub ledger_id: i64,
    pub party: String,
    pub side: AgeingSide,
    /// What the journal was for, in paise: the party's interest on the sheet.
    pub interest: i64,
    /// The late part of the party's bills the charge was worked out on, in paise.
    pub principal: i64,
    /// The number a person know the voucher by, `JRN-0007`.
    pub number: String,
    pub voucher_id: i64,
}

/// What one press of "post the interest" did.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Charged {
    /// The day the journals are dated, which is the sheet's own as-on day.
    pub as_on: String,
    /// One row per journal written, customers first, the way the sheet reads.
    pub charges: Vec<Charge>,
    /// Parties left alone because a journal for this day is already in the books for them.
    pub skipped: usize,
}

impl Charged {
    /// How many journals went in.
    pub fn count(&self) -> usize {
        self.charges.len()
    }

    /// True when nothing was written: no party is late, or all of them are already charged.
    pub fn is_empty(&self) -> bool {
        self.charges.is_empty()
    }

    /// Interest charged to customers, in paise.
    pub fn receivable(&self) -> i64 {
        self.total_on(AgeingSide::Receivable)
    }

    /// Interest the shop owes its suppliers, in paise.
    pub fn payable(&self) -> i64 {
        self.total_on(AgeingSide::Payable)
    }

    /// One side's journals added up, in paise.
    pub fn total_on(&self, side: AgeingSide) -> i64 {
        self.charges
            .iter()
            .filter(|charge| charge.side == side)
            .map(|charge| charge.interest)
            .sum()
    }

    /// The vouchers that went in, for a caller that wants to open one.
    pub fn numbers(&self) -> Vec<&str> {
        self.charges
            .iter()
            .map(|charge| charge.number.as_str())
            .collect()
    }
}

/// Take the interest sheet as at `as_on` into the books: one journal per party.
///
/// Each journal is its own voucher and its own transaction, so a party the engine refuses cannot
/// take the ones beside it down with it -- and it is refused *before* anything is written, which
/// is what a shop needs from a button that touches money. The ledgers an interest charge needs
/// are created only when there is something to charge on that side.
pub fn post(conn: &Connection, company: &Company, as_on: Option<&str>) -> Result<Charged> {
    let sheet = both(conn, company, as_on)?;
    let mut charged = Charged {
        as_on: sheet.as_on.clone(),
        charges: Vec::new(),
        skipped: 0,
    };
    if sheet.is_empty() {
        return Ok(charged);
    }

    for book in [&sheet.receivable, &sheet.payable] {
        if book.is_empty() {
            continue;
        }
        // Which way round the legs go. The party is the one being charged in both cases, so the
        // party's balance moves by the interest and the interest ledger takes the other side:
        // earned income for a customer, a cost of the shop's own for a supplier.
        let (interest_ledger, party_side) = match book.side {
            AgeingSide::Receivable => (chart::LEDGER_INTEREST_INCOME, crate::models::Side::Debit),
            AgeingSide::Payable => (chart::LEDGER_INTEREST_EXPENSE, crate::models::Side::Credit),
        };
        let group = match book.side {
            AgeingSide::Receivable => chart::GROUP_INDIRECT_INCOMES,
            AgeingSide::Payable => chart::GROUP_INDIRECT_EXPENSES,
        };
        let (interest, created) =
            ledger::ensure(conn, company.id, interest_ledger, group, None, None)?;
        if created {
            // An account the shop did not have is worth a line of its own: the next person to
            // look at the chart of accounts should not have to guess where it came from.
            editlog::record(
                conn,
                company.id,
                editlog::Kind::Ledger,
                editlog::Action::Created,
                interest.name.as_str(),
                &format!("created under {group} for the interest this shop charges"),
            )?;
        }

        for line in &book.lines {
            if already_posted(conn, company.id, &sheet.as_on, line.ledger_id)? {
                charged.skipped += 1;
                continue;
            }
            let legs = [
                LineInput {
                    ledger: line.party.as_str(),
                    side: party_side,
                    amount: line.interest,
                },
                LineInput {
                    ledger: interest.name.as_str(),
                    side: match party_side {
                        crate::models::Side::Credit => crate::models::Side::Debit,
                        _ => crate::models::Side::Credit,
                    },
                    amount: line.interest,
                },
            ];
            let posted: Voucher = voucher::post_lines(
                conn,
                company,
                VoucherType::Journal,
                Some(&sheet.as_on),
                &narration(line, &sheet.as_on),
                None,
                &legs,
            )?;
            charged.charges.push(Charge {
                ledger_id: line.ledger_id,
                party: line.party.clone(),
                side: book.side,
                interest: line.interest,
                principal: line.principal,
                number: posted.number,
                voucher_id: posted.id,
            });
        }
    }

    // The vouchers have each left their own line in the edit log (they post through the one
    // write path, which logs them); this is the line that says the sheet was *charged*, with
    // what the run came to, because that is the entry a shop goes looking for afterwards.
    if !charged.is_empty() {
        editlog::record(
            conn,
            company.id,
            editlog::Kind::Company,
            editlog::Action::Created,
            charged.as_on.as_str(),
            &format!(
                "posted {} interest journals: {} receivable, {} payable",
                charged.count(),
                money::format_paise(charged.receivable()),
                money::format_paise(charged.payable())
            ),
        )?;
    }
    Ok(charged)
}

/// True when this party already carries an interest journal for this day.
///
/// The test is the marker in the narration next to a leg on the party's own ledger, not the
/// narration alone: two parties charged on the same day share the words, so the words by
/// themselves would say everybody else is already done. A cancelled journal does not count,
/// which is what makes "cancel it and press again" work.
fn already_posted(conn: &Connection, company_id: i64, as_on: &str, ledger_id: i64) -> Result<bool> {
    let pattern = format!("{MARKER}{as_on}%");
    let found: Option<i64> = conn
        .query_row(
            "SELECT v.id
               FROM voucher v
               JOIN voucher_entry e ON e.voucher_id = v.id
              WHERE v.company_id = ?1
                AND v.date = ?2
                AND v.voucher_type = ?3
                AND v.cancelled_at IS NULL
                AND e.ledger_id = ?4
                AND v.narration LIKE ?5
              LIMIT 1",
            params![
                company_id,
                as_on,
                VoucherType::Journal.as_str(),
                ledger_id,
                pattern
            ],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// What an interest journal says: the figure, what it was charged on, how late that was, and the
/// rate it was worked out at -- so the party reading the entry can check the arithmetic without
/// asking for the sheet.
fn narration(line: &Line, as_on: &str) -> String {
    let bills = if line.bills == 1 { "bill" } else { "bills" };
    format!(
        "{MARKER}{as_on}: {} on {}, oldest {} days late at {}% a year ({bills_n} late {bills})",
        money::format_paise(line.interest),
        money::format_paise(line.principal),
        line.oldest_overdue,
        money::rate_text(line.rate_bp),
        bills_n = line.bills
    )
}
