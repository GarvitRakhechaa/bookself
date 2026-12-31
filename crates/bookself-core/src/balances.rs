//! Running balances: the jod a report reads instead of walking the book (schema v18).
//!
//! Every accounting report used to add up `voucher_entry` from the beginning each time it ran,
//! so a report cost what the *book* cost and not what the report asked. At a lakh vouchers that
//! is thirty-six lakh legs: a trial balance read fourteen seconds, a balance sheet thirty, and
//! both grew with every bill the shop wrote.
//!
//! The figure those reports want is a moving total, and a moving total is kept, not recomputed.
//! So the engine keeps it, in the one place where the legs are already in hand: [`apply`] is
//! called by [`crate::voucher::post`] with `+1` when a voucher goes in, and by
//! [`crate::voucher::cancel_at`] with `-1` when one is voided. Nothing else writes entries --
//! `voucher_entry` has exactly one `INSERT` in the whole crate and no `UPDATE` or `DELETE` -- so
//! the two calls are the whole of the upkeep, and a backdated voucher needs no special case:
//! a sum does not care in what order it was added up.
//!
//! Three things are kept, all of them in paise, all of them by voucher:
//!
//! * `voucher.total_paise` / `voucher.entry_count` -- the voucher's own jod and how many legs it
//!   has. Cancelled vouchers keep both: the counts are of what the shop wrote, not of what it
//!   still owns.
//! * `ledger_balance` -- each ledger's lifetime jod, live vouchers only.
//! * `ledger_day` -- the same jod per ledger per day, which is what "as of a date" reads: the
//!   lifetime figure minus the days after that date.
//!
//! A ledger's **opening balance is not kept here.** It belongs to the ledger master, and a copy
//! of it in this module is how a trial balance starts counting it twice.
//!
//! Caches drift, so the drift is made findable: [`check`] recomputes from the entries and names
//! every ledger that disagrees, `integrity::doctor` runs it with the other checks, and
//! [`rebuild`] is the repair -- it throws the kept figures away and builds them again from
//! `voucher_entry`, which is always the truth.

use crate::error::Result;
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap};

/// Add one voucher's legs to the running balances (`sign = 1`) or take them out (`sign = -1`).
///
/// Called by `post` and by `cancel`, and by nothing else. One statement per ledger the voucher
/// touches, which for a bill is four or five -- small enough that posting a voucher costs what
/// it always cost.
pub fn apply(conn: &Connection, voucher_id: i64, sign: i64) -> Result<()> {
    let (company_id, date): (i64, String) = conn.query_row(
        "SELECT company_id, date FROM voucher WHERE id = ?1",
        [voucher_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;

    // Read the voucher's own legs, jodded per ledger: a bill with three lines on the same
    // purchase account is one row here, not three.
    let mut by_ledger: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    {
        let mut stmt = conn
            .prepare("SELECT ledger_id, side, amount FROM voucher_entry WHERE voucher_id = ?1")?;
        let rows = stmt.query_map([voucher_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (ledger_id, side, amount) = row?;
            let slot = by_ledger.entry(ledger_id).or_insert((0, 0));
            if side == "debit" {
                slot.0 += amount;
            } else {
                slot.1 += amount;
            }
        }
    }

    {
        let mut lifetime = conn.prepare(
            "INSERT INTO ledger_balance (ledger_id, company_id, debit_paise, credit_paise)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(ledger_id) DO UPDATE SET
                 debit_paise  = debit_paise  + excluded.debit_paise,
                 credit_paise = credit_paise + excluded.credit_paise",
        )?;
        let mut by_day = conn.prepare(
            "INSERT INTO ledger_day (ledger_id, company_id, date, debit_paise, credit_paise)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(ledger_id, date) DO UPDATE SET
                 debit_paise  = debit_paise  + excluded.debit_paise,
                 credit_paise = credit_paise + excluded.credit_paise",
        )?;
        for (ledger_id, (debits, credits)) in by_ledger {
            let debits = debits * sign;
            let credits = credits * sign;
            lifetime.execute(params![ledger_id, company_id, debits, credits])?;
            by_day.execute(params![ledger_id, company_id, date, debits, credits])?;
        }
    }
    Ok(())
}

/// Build one company's running balances again from `voucher_entry`, and its vouchers' own jod
/// with them. The repair behind the doctor's check, the step a migration ends with, and what a
/// test fixture that writes entries itself has to call once it is done.
pub fn rebuild(conn: &Connection, company_id: i64) -> Result<()> {
    conn.execute("DELETE FROM ledger_day WHERE company_id = ?1", [company_id])?;
    conn.execute(
        "DELETE FROM ledger_balance WHERE company_id = ?1",
        [company_id],
    )?;

    // The voucher's own figures: every voucher, cancelled ones too, because the counts are of
    // what the shop wrote. An index lookup per voucher, two of them -- this runs on a migration
    // and on a repair, not on every report.
    conn.execute(
        "UPDATE voucher SET
             total_paise = COALESCE((SELECT SUM(e.amount) FROM voucher_entry e
                                      WHERE e.voucher_id = voucher.id AND e.side = 'debit'), 0),
             entry_count = COALESCE((SELECT COUNT(*) FROM voucher_entry e
                                      WHERE e.voucher_id = voucher.id), 0)
         WHERE company_id = ?1",
        [company_id],
    )?;

    conn.execute(
        "INSERT INTO ledger_balance (ledger_id, company_id, debit_paise, credit_paise)
         SELECT e.ledger_id, v.company_id,
                SUM(CASE WHEN e.side = 'debit'  THEN e.amount ELSE 0 END),
                SUM(CASE WHEN e.side = 'credit' THEN e.amount ELSE 0 END)
           FROM voucher_entry e JOIN voucher v ON v.id = e.voucher_id
          WHERE v.company_id = ?1 AND v.cancelled_at IS NULL
          GROUP BY e.ledger_id",
        [company_id],
    )?;
    conn.execute(
        "INSERT INTO ledger_day (ledger_id, company_id, date, debit_paise, credit_paise)
         SELECT e.ledger_id, v.company_id, v.date,
                SUM(CASE WHEN e.side = 'debit'  THEN e.amount ELSE 0 END),
                SUM(CASE WHEN e.side = 'credit' THEN e.amount ELSE 0 END)
           FROM voucher_entry e JOIN voucher v ON v.id = e.voucher_id
          WHERE v.company_id = ?1 AND v.cancelled_at IS NULL
          GROUP BY e.ledger_id, v.date",
        [company_id],
    )?;
    Ok(())
}

/// [`rebuild`] for every company in the file -- the shape a migration needs, because a books
/// file can hold more than one shop.
pub fn rebuild_all(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("SELECT id FROM company")?;
    let ids = stmt
        .query_map([], |row| row.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    for id in ids {
        rebuild(conn, id)?;
    }
    Ok(())
}

/// The ledgers whose running balance disagrees with their entries, one sentence each. Empty means
/// the kept figures and the book say the same thing.
///
/// Three readings are compared, because three things can drift apart: the lifetime figure, the
/// per-day figure, and the two of them against the truth in `voucher_entry`.
pub fn check(conn: &Connection, company_id: i64) -> Result<Vec<String>> {
    let truth = by_ledger(
        conn,
        "SELECT e.ledger_id,
                SUM(CASE WHEN e.side = 'debit'  THEN e.amount ELSE 0 END),
                SUM(CASE WHEN e.side = 'credit' THEN e.amount ELSE 0 END)
           FROM voucher_entry e JOIN voucher v ON v.id = e.voucher_id
          WHERE v.company_id = ?1 AND v.cancelled_at IS NULL
          GROUP BY e.ledger_id",
        company_id,
    )?;
    let lifetime = by_ledger(
        conn,
        "SELECT ledger_id, debit_paise, credit_paise
           FROM ledger_balance WHERE company_id = ?1",
        company_id,
    )?;
    let days = by_ledger(
        conn,
        "SELECT ledger_id, SUM(debit_paise), SUM(credit_paise)
           FROM ledger_day WHERE company_id = ?1 GROUP BY ledger_id",
        company_id,
    )?;

    let mut wrong: BTreeMap<i64, Vec<&'static str>> = BTreeMap::new();
    for (ledger_id, entry) in &truth {
        if lifetime.get(ledger_id) != Some(entry) {
            note(&mut wrong, *ledger_id, "lifetime");
        }
        if days.get(ledger_id) != Some(entry) {
            note(&mut wrong, *ledger_id, "by day");
        }
    }
    // A ledger the kept figures know and the book does not: a voucher was taken out of the book
    // and left in the balance, which is the kind of drift a rebuild repairs.
    for ledger_id in lifetime.keys().chain(days.keys()) {
        if !truth.contains_key(ledger_id) {
            note(&mut wrong, *ledger_id, "not in the book");
        }
    }

    let mut out = Vec::with_capacity(wrong.len());
    for (ledger_id, parts) in wrong {
        let name: String = conn
            .query_row(
                "SELECT name FROM ledger WHERE id = ?1",
                [ledger_id],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| format!("ledger {ledger_id}"));
        out.push(format!(
            "{name}: running balance disagrees ({})",
            parts.join(", ")
        ));
    }
    Ok(out)
}

/// Name one ledger's disagreement, once.
fn note(wrong: &mut BTreeMap<i64, Vec<&'static str>>, ledger_id: i64, what: &'static str) {
    let parts = wrong.entry(ledger_id).or_default();
    if !parts.contains(&what) {
        parts.push(what);
    }
}

/// One `GROUP BY ledger_id` query read into a map. `?1` is always the company.
fn by_ledger(conn: &Connection, sql: &str, company_id: i64) -> Result<HashMap<i64, (i64, i64)>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([company_id], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            (row.get::<_, i64>(1)?, row.get::<_, i64>(2)?),
        ))
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let (ledger_id, jod) = row?;
        out.insert(ledger_id, jod);
    }
    Ok(out)
}
