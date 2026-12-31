//! Bill-wise outstanding: not "what does this party owe", but "which bills, due when".
//!
//! The ageing report ([`crate::reports::ageing`]) answers the first question by lumping a
//! party's rupees into buckets. A shop chasing money asks the second one: *which* bill, dated
//! when, due when, and how many days late. That is what this module holds.
//!
//! No new table is needed for it, and no new column on any existing one. A bill is a voucher
//! that charged the party's account -- a sale for a customer, a purchase for a supplier -- and
//! the money that settles it is every other voucher that moved that account. The engine walks a
//! party's ledger oldest first and lets each receipt settle the oldest open bill, which is
//! exactly how ageing allocates; the difference is that this walk remembers *which* bill it was
//! paying. So the totals here and the totals in ageing are the same figure reached the same way,
//! and the books do not have to grow to say it.
//!
//! What the ledger alone cannot say, this module refuses to pretend:
//!
//! * A line that charged the party but is not an invoice -- an opening balance, a journal entry,
//!   a rate difference -- is reported as a bill-shaped row flagged [`Bill::on_account`], with its
//!   own date and its own balance. Tally calls what is left over a "difference"; here it has a
//!   name, a date and a number.
//! * Money that arrived before any bill existed, or that outlasted the last one, is the party's
//!   advance: reported once per party, below the zero line, never counted as a bill.
//!
//! Two fields exist here that the ledger does not store and that a plain ageing report cannot
//! show, and they are the reason a shop wants this screen: the due date of each bill (the bill's
//! date plus the credit days typed into [`crate::bill_details`], or the bill's own date when none
//! were typed) and the days each bill is past that date.

use crate::bill_details;
use crate::company::fiscal_year_range;
use crate::dates;
use crate::error::Result;
use crate::models::{Company, VoucherType};
use crate::reports::AgeingSide;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// One open bill: a voucher that charged the party, and what is left on it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bill {
    /// The voucher behind the bill. Zero for an opening balance, which has no voucher.
    pub voucher_id: i64,
    /// The voucher's number, as the shop knows it. Empty for an opening balance.
    pub number: String,
    /// The bill's date.
    pub date: String,
    /// The day the money was due: [`Bill::date`] plus the credit days entered for the bill, or
    /// the bill's own date when none were. An on-account line is due the day it was made.
    pub due_date: String,
    /// The bill's age on the day this report was drawn.
    pub days: i64,
    /// Days past [`Bill::due_date`]. Zero while it is not due yet.
    pub overdue: i64,
    /// What the bill was for, on this side of the books.
    pub amount: i64,
    /// How much of it has been paid off already.
    pub settled: i64,
    /// What is still open. A bill that is fully paid is not listed at all, so this is never
    /// zero.
    pub balance: i64,
    /// The day money last moved against this bill, when any has.
    pub settled_on: Option<String>,
    /// True when the line charged the party but is not an invoice: an opening balance, a
    /// journal, a rate difference. Its number is the voucher's or empty, and nothing prints
    /// it as a bill.
    pub on_account: bool,
}

impl Bill {
    /// True when the money was due before the day the report was drawn.
    pub fn is_overdue(&self) -> bool {
        self.overdue > 0
    }

    /// True when part of it has been paid and part has not.
    pub fn is_part_paid(&self) -> bool {
        self.settled > 0 && self.balance > 0
    }
}

/// One party, with every bill that is still open, oldest first.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Party {
    pub ledger_id: i64,
    pub party: String,
    /// Open bills, oldest first: the order the money came in against them.
    pub bills: Vec<Bill>,
    /// What the party owes on this side, net: the sum of the open bills less any advance.
    /// This is the figure the ageing report shows for the same party, to the paisa.
    pub balance: i64,
    /// The part of [`Party::balance`] that is past its due date.
    pub overdue: i64,
    /// The longest any open bill of theirs has been late.
    pub oldest_overdue: i64,
    /// The next bill to fall due in the week after the report's day, and how much of it is
    /// open. Both are empty/zero when nothing is due that week.
    pub next_due: Option<String>,
    pub next_due_amount: i64,
    /// Money in hand that no bill is waiting for. It is not a bill, and it is already taken
    /// off [`Party::balance`].
    pub advance: i64,
    /// How many bills were paid in full and so are not listed.
    pub closed: usize,
}

impl Party {
    /// True when the shop is holding the party's money, not the other way round.
    pub fn is_in_advance(&self) -> bool {
        self.advance > 0
    }

    /// How many bills are still open.
    pub fn open_bills(&self) -> usize {
        self.bills.len()
    }
}

/// One side of the books, bill by bill, as at a day.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BillWise {
    pub as_on: String,
    pub side: AgeingSide,
    /// Parties with something open. The ones to ring first are at the top: late parties
    /// before current ones, the longest-late first.
    pub parties: Vec<Party>,
    /// Everything still owed on this side, advances taken off. Agrees with ageing.
    pub total: i64,
    /// The part of [`BillWise::total`] that is past its due date.
    pub overdue: i64,
    /// What falls due in the seven days after the report's day.
    pub due_next_week: i64,
    /// Bills paid in full, across all parties.
    pub closed: usize,
}

impl BillWise {
    /// True when nothing is owed and nothing is due on this side.
    pub fn is_empty(&self) -> bool {
        self.parties.is_empty()
    }

    /// The parties that are late, most overdue first: the ring-round list.
    pub fn chase(&self) -> Vec<&Party> {
        self.parties
            .iter()
            .filter(|party| party.overdue > 0)
            .collect()
    }

    /// The bills of one party, in the order they should be chased: latest first.
    pub fn bills_of<'a>(&'a self, party: &str) -> Option<&'a Party> {
        self.parties.iter().find(|line| line.party == party)
    }
}

/// Both sides of the books, bill by bill, as at one day: what the Reports screen draws
/// and what `bill_wise` exports.
///
/// A shop reads the two sides as one page -- money to come in on top, money to go out
/// under it -- so the engine hands them over together, already dated.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Both {
    pub as_on: String,
    pub receivable: BillWise,
    pub payable: BillWise,
}

impl Both {
    /// True when nobody owes anything and nothing is owed: the sheet is not worth a page.
    pub fn is_empty(&self) -> bool {
        self.receivable.is_empty() && self.payable.is_empty()
    }
}

/// Both sides as at a day (today when `as_on` is empty).
///
/// The two sides are the same walk twice -- a sale for a customer, a purchase for a
/// supplier -- so this is [`billwise`] called twice and dated once.
pub fn both(conn: &Connection, company: &Company, as_on: Option<&str>) -> Result<Both> {
    let receivable = billwise(conn, company, AgeingSide::Receivable, as_on)?;
    let payable = billwise(conn, company, AgeingSide::Payable, as_on)?;
    Ok(Both {
        as_on: receivable.as_on.clone(),
        receivable,
        payable,
    })
}

/// One movement on a party's account, summed per voucher and side: the walking order is
/// by voucher, so a voucher that touched the ledger twice still reads as one line.
struct Movement {
    voucher_id: i64,
    number: String,
    voucher_type: String,
    date: String,
    /// Which way the money went: `debit` or `credit`.
    side: String,
    /// The amount on that side, always positive.
    amount: i64,
}

/// The bill kinds that make a bill: a customer's sale, a supplier's purchase.
///
/// A receipt, a payment, a credit note and a debit note are not bills -- they are money or
/// paper moving against one -- and a journal is neither, so it lands on account.
fn bill_kind(side: AgeingSide) -> VoucherType {
    match side {
        AgeingSide::Receivable => VoucherType::Sale,
        AgeingSide::Payable => VoucherType::Purchase,
    }
}

/// Every open bill on one side of the books, as at a day (today when `as_on` is empty).
///
/// Cancelled vouchers are out of the books, exactly as everywhere else: voiding a wrong bill
/// takes it off this list, and the ageing report agrees.
pub fn billwise(
    conn: &Connection,
    company: &Company,
    side: AgeingSide,
    as_on: Option<&str>,
) -> Result<BillWise> {
    let as_on = match as_on {
        Some(value) if !value.trim().is_empty() => dates::validate(value)?,
        _ => dates::today(),
    };

    // The opening balance is dated the day the books open: it is as old as the books.
    let (opened, _) = fiscal_year_range(company)?;
    let kind = bill_kind(side);
    let charge = side.charge().as_str();

    // Credit days, per voucher, in one query: the due date is the bill's date plus these.
    let mut days_stmt = conn.prepare(
        "SELECT b.voucher_id, b.payment_days
         FROM bill_details b JOIN voucher v ON v.id = b.voucher_id
         WHERE v.company_id = ?1 AND b.payment_days IS NOT NULL",
    )?;
    let credit_days: HashMap<i64, i64> = days_stmt
        .query_map([company.id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;

    let mut parties = conn.prepare(
        "SELECT l.id, l.name, l.opening_balance
         FROM ledger l JOIN account_group g ON g.id = l.group_id
         WHERE l.company_id = ?1 AND g.name = ?2
         ORDER BY l.name",
    )?;
    let ledgers = parties.query_map(params![company.id, side.group()], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;

    let mut out: Vec<Party> = Vec::new();
    for ledger in ledgers {
        let (ledger_id, party, opening) = ledger?;

        // A positive opening balance is a debit, so on the payable side it is money already
        // paid in advance -- it opens below the zero line, exactly like an advance does.
        let mut advance = if side == AgeingSide::Receivable {
            opening
        } else {
            -opening
        };
        let mut open: Vec<Bill> = Vec::new();
        let mut closed = 0usize;

        if advance > 0 {
            // Owed from before the books opened: as old as the books, and owed all along.
            let age = dates::days_between(&opened, &as_on)?.max(0);
            open.push(Bill {
                voucher_id: 0,
                number: String::new(),
                date: opened.clone(),
                due_date: opened.clone(),
                days: age,
                overdue: age,
                amount: advance,
                settled: 0,
                balance: advance,
                settled_on: None,
                on_account: true,
            });
            advance = 0;
        } else {
            // A negative opening balance is the party's money, not ours: keep it as an advance.
            advance = -advance;
        }

        // The same trap the ageing report fell into: this runs once per party, and asked the
        // other way round it reads the company's whole book for every one of them. `CROSS JOIN`
        // pins the order so the party's own entries are read first -- a handful of rows instead
        // of a book -- and the answer is the same rows in the same order.
        let mut entries = conn.prepare(
            "SELECT v.id, v.number, v.voucher_type, v.date, e.side, SUM(e.amount)
             FROM voucher_entry e CROSS JOIN voucher v ON v.id = e.voucher_id
             WHERE e.ledger_id = ?2 AND v.company_id = ?1
               AND v.cancelled_at IS NULL AND v.date <= ?3
             GROUP BY v.id, e.side
             ORDER BY v.date, v.id",
        )?;
        let rows = entries.query_map(params![company.id, ledger_id, as_on], |row| {
            Ok(Movement {
                voucher_id: row.get(0)?,
                number: row.get(1)?,
                voucher_type: row.get(2)?,
                date: row.get(3)?,
                side: row.get(4)?,
                amount: row.get(5)?,
            })
        })?;

        for row in rows {
            let movement = row?;
            let voucher_id = movement.voucher_id;
            let number = movement.number;
            let voucher_type = movement.voucher_type;
            let date = movement.date;
            let amount = movement.amount;
            let charging = if movement.side == charge {
                amount
            } else {
                -amount
            };
            if charging >= 0 {
                if charging == 0 {
                    continue;
                }
                let due_date = match credit_days.get(&voucher_id) {
                    Some(days) => bill_details::due_date(&date, *days)?,
                    None => date.clone(),
                };
                let mut bill = Bill {
                    voucher_id,
                    number,
                    days: dates::days_between(&date, &as_on)?.max(0),
                    overdue: dates::days_between(&due_date, &as_on)?.max(0),
                    due_date,
                    date,
                    amount: charging,
                    settled: 0,
                    balance: charging,
                    settled_on: None,
                    on_account: voucher_type != kind.as_str(),
                };
                // Money already in hand pays the new bill before it is even a day old.
                if advance > 0 {
                    let used = advance.min(bill.balance);
                    bill.settled += used;
                    bill.balance -= used;
                    bill.settled_on = Some(bill.date.clone());
                    advance -= used;
                }
                if bill.balance > 0 {
                    open.push(bill);
                } else {
                    closed += 1;
                }
                continue;
            }
            // A payment: it settles the oldest open bill first, and the rest of it carries on
            // to the next one -- which is what "oldest bill first" means when a party pays a
            // round figure against three bills.
            let mut left = -charging;
            while left > 0 && !open.is_empty() {
                let oldest = &mut open[0];
                let taken = oldest.balance.min(left);
                oldest.balance -= taken;
                oldest.settled += taken;
                oldest.settled_on = Some(date.clone());
                left -= taken;
                if oldest.balance == 0 {
                    open.remove(0);
                    closed += 1;
                }
            }
            // Money still left over is an advance, and it is not a bill.
            if left > 0 {
                advance += left;
            }
        }

        if open.is_empty() && advance == 0 && closed == 0 {
            continue;
        }

        let mut balance = 0i64;
        let mut overdue = 0i64;
        let mut oldest_overdue = 0i64;
        let mut next_due: Option<(i64, String)> = None;
        let mut next_due_amount = 0i64;
        for bill in &open {
            balance += bill.balance;
            if bill.overdue > 0 {
                overdue += bill.balance;
                oldest_overdue = oldest_overdue.max(bill.overdue);
            }
            let ahead = dates::days_between(&as_on, &bill.due_date)?;
            // Due inside the week after the report's day: what a shop should already be
            // collecting for.
            if ahead > 0 && ahead <= 7 {
                next_due_amount += bill.balance;
                let earlier = match &next_due {
                    Some((days, _)) => ahead < *days,
                    None => true,
                };
                if earlier {
                    next_due = Some((ahead, bill.due_date.clone()));
                }
            }
        }

        out.push(Party {
            ledger_id,
            party,
            bills: open,
            balance: balance - advance,
            overdue,
            oldest_overdue,
            next_due: next_due.map(|(_, date)| date),
            next_due_amount,
            advance,
            closed,
        });
    }

    // The chase list first, the longest-late at its head, then the biggest current balance.
    out.sort_by(|left, right| {
        (right.overdue > 0)
            .cmp(&(left.overdue > 0))
            .then_with(|| right.oldest_overdue.cmp(&left.oldest_overdue))
            .then_with(|| right.overdue.cmp(&left.overdue))
            .then_with(|| right.balance.cmp(&left.balance))
            .then_with(|| left.party.cmp(&right.party))
    });

    let total = out.iter().map(|party| party.balance).sum();
    let overdue = out.iter().map(|party| party.overdue).sum();
    let due_next_week = out.iter().map(|party| party.next_due_amount).sum();
    let closed = out.iter().map(|party| party.closed).sum();

    Ok(BillWise {
        as_on,
        side,
        parties: out,
        total,
        overdue,
        due_next_week,
        closed,
    })
}
