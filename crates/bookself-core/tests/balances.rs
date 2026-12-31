//! The running balances (schema v18): the figures the reports read, held against the entries
//! they were built from.
//!
//! `voucher_entry` is the truth. Everything here exists to prove that the kept copy of it -- the
//! one `post` and `cancel_at` maintain, and the one a trial balance now reads instead of adding
//! thirty-six lakh legs up again -- says exactly the same thing, through every window a report
//! can ask for.

mod common;

use bookself_core::voucher::{self, SaleInput};
use bookself_core::{balances, money, reports, voucher::VoucherFilter};
use common::{fixture, seed_demo, FY_START, LATER};
use rusqlite::Connection;
use std::collections::HashMap;

/// What the entries themselves say, one `(debits, credits)` per ledger -- the answer every
/// report is trying to give, computed the slow way on purpose.
fn truth(
    conn: &Connection,
    company_id: i64,
    from: Option<&str>,
    to: Option<&str>,
) -> HashMap<i64, (i64, i64)> {
    let mut stmt = conn
        .prepare(
            "SELECT e.ledger_id,
                    SUM(CASE WHEN e.side = 'debit'  THEN e.amount ELSE 0 END),
                    SUM(CASE WHEN e.side = 'credit' THEN e.amount ELSE 0 END)
               FROM voucher_entry e JOIN voucher v ON v.id = e.voucher_id
              WHERE v.company_id = ?1 AND v.cancelled_at IS NULL
                AND (?2 IS NULL OR v.date >= ?2)
                AND (?3 IS NULL OR v.date <= ?3)
              GROUP BY e.ledger_id",
        )
        .expect("the entries query");

    let mut out = HashMap::new();
    let rows = stmt
        .query_map(rusqlite::params![company_id, from, to], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .expect("the entries rows");
    for row in rows {
        let (ledger_id, debits, credits) = row.expect("a row");
        out.insert(ledger_id, (debits, credits));
    }
    out
}

/// The report's movement per ledger, with the same shape, so the two can be compared directly.
fn reported(
    conn: &Connection,
    company_id: i64,
    from: Option<&str>,
    to: Option<&str>,
) -> HashMap<i64, (i64, i64)> {
    reports::ledger_balances(conn, company_id, from, to, true)
        .expect("the report")
        .into_iter()
        .filter(|balance| balance.debits != 0 || balance.credits != 0)
        .map(|balance| (balance.ledger_id, (balance.debits, balance.credits)))
        .collect()
}

fn one_sale(f: &common::Fixture, date: &str) -> i64 {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: money::parse_amount("12000").unwrap(),
            gst_rate_bp: 1800,
            date: Some(date),
            narration: "Goods sold on credit",
            ..Default::default()
        },
    )
    .expect("sale")
    .voucher
    .id
}

#[test]
fn the_kept_balances_agree_with_the_entries() {
    let f = fixture();
    seed_demo(&f);
    one_sale(&f, LATER);

    // Nothing has been rebuilt by hand: the two write paths -- `post` for the sale above, and the
    // seed's own posts -- are the only things that touched the kept figures.
    let drift = balances::check(&f.conn, f.company.id).expect("check");
    assert!(drift.is_empty(), "drift: {drift:?}");
}

#[test]
fn every_window_reads_the_same_as_the_entries() {
    let f = fixture();
    seed_demo(&f);

    // A day with nothing on it, a day before anything, the fiscal year, and the whole book --
    // `ledger_balances` answers each with a different query, and each has to agree.
    let windows: [(&str, Option<&str>, Option<&str>); 5] = [
        ("the whole book", None, None),
        ("from the first day", Some(FY_START), None),
        ("up to the last day", None, Some(LATER)),
        ("the fiscal year so far", Some(FY_START), Some(LATER)),
        ("a day before anything", None, Some("2026-03-31")),
    ];

    for (label, from, to) in windows {
        assert_eq!(
            reported(&f.conn, f.company.id, from, to),
            truth(&f.conn, f.company.id, from, to),
            "the {label} window disagrees with the entries"
        );
    }
}

#[test]
fn a_cancelled_voucher_leaves_the_balances_and_keeps_its_total() {
    let f = fixture();
    seed_demo(&f);
    let id = one_sale(&f, LATER);

    let before = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");
    let total = voucher::summaries(&f.conn, f.company.id, &VoucherFilter::default())
        .expect("summaries")
        .into_iter()
        .find(|summary| summary.id == id)
        .expect("the sale")
        .total;
    assert!(total > 0, "a posted sale moved something");

    voucher::cancel(&f.conn, id, "wrong party").expect("cancel");

    // Out of the books: the money is gone from the movement, and the trial balance still foots.
    let after = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");
    assert!(
        after.balanced(),
        "a cancelled voucher keeps the books balanced"
    );
    assert!(
        after.total_debit < before.total_debit,
        "cancelling took the rupees back out: {} then {}",
        before.total_debit,
        after.total_debit
    );
    let drift = balances::check(&f.conn, f.company.id).expect("check");
    assert!(drift.is_empty(), "drift after a cancel: {drift:?}");

    // Still in the file, and still a voucher the shop wrote: its own figure does not move, which
    // is what the statistics screen counts. The live list leaves it out, so ask the audit list.
    let audit = VoucherFilter {
        include_cancelled: true,
        ..Default::default()
    };
    let still = voucher::summaries(&f.conn, f.company.id, &audit)
        .expect("summaries")
        .into_iter()
        .find(|summary| summary.id == id)
        .expect("the cancelled sale is still listed");
    assert_eq!(still.total, total, "a cancelled voucher keeps its total");
    assert!(still.is_cancelled());
}

#[test]
fn a_backdated_voucher_moves_no_earlier_day() {
    let f = fixture();
    seed_demo(&f);

    // Where the book stood the day before the fiscal year opened, and on its first day.
    let before_the_year = reported(&f.conn, f.company.id, None, Some("2026-03-31"));
    let first_day_before = reported(&f.conn, f.company.id, None, Some(FY_START));

    // Written today, dated the first day -- the way a shop catches up on a paper bill.
    one_sale(&f, FY_START);

    // A sum does not care in what order it was added up, so the kept figures cannot either: the
    // bill lands on its own day and the day before it is untouched.
    assert_eq!(
        reported(&f.conn, f.company.id, None, Some("2026-03-31")),
        before_the_year,
        "a bill dated the first day moved the day before it"
    );
    assert_ne!(
        reported(&f.conn, f.company.id, None, Some(FY_START)),
        first_day_before,
        "a backdated bill has to land on its own day"
    );

    let drift = balances::check(&f.conn, f.company.id).expect("check");
    assert!(drift.is_empty(), "drift after a backdated bill: {drift:?}");
}

#[test]
fn rebuilding_builds_what_the_writes_built() {
    let f = fixture();
    seed_demo(&f);
    one_sale(&f, LATER);

    let before: Vec<_> = [None, Some(FY_START)]
        .into_iter()
        .map(|from| reported(&f.conn, f.company.id, from, Some(LATER)))
        .collect();

    balances::rebuild(&f.conn, f.company.id).expect("rebuild");

    let after: Vec<_> = [None, Some(FY_START)]
        .into_iter()
        .map(|from| reported(&f.conn, f.company.id, from, Some(LATER)))
        .collect();
    assert_eq!(
        before, after,
        "a rebuild agrees with the writes it replaced"
    );

    let drift = balances::check(&f.conn, f.company.id).expect("check");
    assert!(drift.is_empty(), "drift after a rebuild: {drift:?}");
}

#[test]
fn the_doctor_still_reads_the_book_under_the_balances() {
    let f = fixture();
    seed_demo(&f);

    // Corruption under the kept figures: one leg grows by a paisa. The running balances know
    // nothing about it -- they were written when the voucher was posted -- and the screen would
    // still foot. The doctor must not: an audit that quotes a summary cannot audit the summary.
    f.conn
        .execute(
            "UPDATE voucher_entry SET amount = amount + 1
             WHERE id = (SELECT MIN(id) FROM voucher_entry)",
            [],
        )
        .expect("tamper");

    let report = bookself_core::integrity::doctor(&f.conn, Some(f.company.id)).expect("doctor");
    let failing: Vec<&str> = report
        .checks
        .iter()
        .filter(|check| !check.ok)
        .map(|check| check.name.as_str())
        .collect();
    assert!(
        failing.contains(&"Trial balance"),
        "the doctor reads the entries, not the balances: {failing:?}"
    );
    assert!(
        failing.contains(&"Running balances"),
        "and it says the kept figures no longer match: {failing:?}"
    );
}

#[test]
fn the_doctor_says_the_balances_hold() {
    let f = fixture();
    seed_demo(&f);

    let report = bookself_core::integrity::doctor(&f.conn, Some(f.company.id)).expect("doctor");
    let check = report
        .checks
        .iter()
        .find(|check| check.name == "Running balances")
        .expect("the doctor checks the running balances");
    assert!(check.ok, "{}", check.detail);
}
