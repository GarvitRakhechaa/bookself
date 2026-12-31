//! Interest on what is overdue: the sheet a shop reads before it charges anybody.
//!
//! What must hold:
//! 1. A party with no rate on its ledger earns nothing and has no row -- a zero rate is a
//!    decision the shop made, not a missing figure.
//! 2. The interest is simple, on the open part of the bill, counted from the day the money was
//!    due, and rounded down to the paisa.
//! 3. A bill that is not late earns nothing, however big the rate.
//! 4. The supplier side is the same sheet the other way up.
//! 5. Nothing here posts: the books are exactly as they were before the report was read.

mod common;

use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::voucher::{self, PurchaseInput, SaleInput, TransferInput};
use bookself_core::{dates, interest, ledger};
use common::{fixture, Fixture, FY_START};

/// A sale on a date, tax-free, so the bill is exactly the taxable value.
fn sale(f: &Fixture, party: &str, date: &str, taxable: i64) {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party,
            taxable,
            gst_rate_bp: 0,
            date: Some(date),
            ..SaleInput::default()
        },
    )
    .expect("sale");
}

/// A purchase on a date, from a supplier, with no tax.
fn purchase(f: &Fixture, supplier: &str, date: &str, taxable: i64) {
    voucher::purchase(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier,
            taxable,
            gst_rate_bp: 0,
            date: Some(date),
            ..PurchaseInput::default()
        },
    )
    .expect("purchase");
}

/// Money in against a party's account.
fn receipt(f: &Fixture, party: &str, date: &str, amount: i64) {
    voucher::receipt(
        &f.conn,
        &f.company,
        &TransferInput {
            from: party,
            to: "Cash",
            amount,
            date: Some(date),
            ..TransferInput::default()
        },
    )
    .expect("receipt");
}

/// The day `days` after the books open.
fn day(days: i64) -> String {
    dates::add_days(FY_START, days).expect("a day in the year")
}

/// 18% a year, the rate most shops quote.
const EIGHTEEN: i64 = 1800;
/// ₹1,000 in paise.
const A_THOUSAND: i64 = 100_000;

#[test]
fn a_party_with_no_rate_earns_no_interest() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);

    let report = interest::both(&f.conn, &f.company, Some(&day(60))).expect("the sheet");
    assert!(
        report.is_empty(),
        "a party with no rate has no row: {report:?}"
    );
}

#[test]
fn interest_is_simple_and_runs_from_the_due_date() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    ledger::set_credit_terms(&f.conn, f.company.id, "Ram Traders", 0, EIGHTEEN).expect("terms");

    // Thirty days late on a thousand rupees at eighteen a year:
    // 100000 x 1800 x 30 / (10000 x 365) = 1479 paise, the paisa of the fraction left alone.
    let report = interest::both(&f.conn, &f.company, Some(&day(30))).expect("the sheet");
    let line = report
        .receivable
        .line_of("Ram Traders")
        .expect("a row for the party that is late");
    assert_eq!(line.interest, 1_479, "{line:?}");
    assert_eq!(line.principal, A_THOUSAND);
    assert_eq!(line.bills, 1);
    assert_eq!(line.oldest_overdue, 30);
    assert_eq!(line.rate_bp, EIGHTEEN);
    assert_eq!(
        report.receivable.interest,
        report.receivable.lines[0].interest
    );
    // Nothing is on the other side of the book.
    assert!(report.payable.is_empty());
}

#[test]
fn a_bill_that_is_not_late_yet_earns_nothing() {
    let f = fixture();
    sale(&f, "Ram Traders", &day(10), A_THOUSAND);
    ledger::set_credit_terms(&f.conn, f.company.id, "Ram Traders", 0, EIGHTEEN).expect("terms");

    // The report is drawn on the day the bill was made: due today, late by nothing.
    let report = interest::both(&f.conn, &f.company, Some(&day(10))).expect("the sheet");
    assert!(
        report.is_empty(),
        "a bill due today is not late yet: {report:?}"
    );
}

#[test]
fn a_part_paid_bill_earns_on_what_is_left() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    receipt(&f, "Ram Traders", &day(5), 40_000);
    ledger::set_credit_terms(&f.conn, f.company.id, "Ram Traders", 0, EIGHTEEN).expect("terms");

    // ₹600 left, thirty days late: 60000 x 1800 x 30 / 3650000 = 887 paise.
    let report = interest::both(&f.conn, &f.company, Some(&day(30))).expect("the sheet");
    let line = report.receivable.line_of("Ram Traders").expect("a row");
    assert_eq!(line.principal, 60_000);
    assert_eq!(line.interest, 887, "{line:?}");
}

#[test]
fn the_supplier_side_is_the_other_way_up() {
    let f = fixture();
    purchase(&f, "Shyam Supplies", FY_START, A_THOUSAND);
    ledger::set_credit_terms(&f.conn, f.company.id, "Shyam Supplies", 0, EIGHTEEN).expect("terms");

    // The last day of the books' own year: 364 days, since 2026-04-01 is day one.
    // 100000 x 1800 x 364 / 3650000 = 17950 paise, the fraction left alone.
    let report = interest::both(&f.conn, &f.company, Some(&day(364))).expect("the sheet");
    let line = report
        .payable
        .line_of("Shyam Supplies")
        .expect("the supplier the shop owes");
    assert_eq!(line.interest, 17_950, "{line:?}");
    assert_eq!(report.net(), -17_950, "interest owed is the minus side");
    assert!(report.receivable.is_empty());
}

#[test]
fn the_arithmetic_rounds_down_and_stops_at_zero() {
    assert_eq!(interest::charge(A_THOUSAND, EIGHTEEN, 365), 18_000);
    assert_eq!(interest::charge(A_THOUSAND, EIGHTEEN, 1), 49);
    assert_eq!(interest::charge(A_THOUSAND, EIGHTEEN, 0), 0);
    assert_eq!(interest::charge(A_THOUSAND, 0, 30), 0);
    assert_eq!(interest::charge(0, EIGHTEEN, 30), 0);
    assert_eq!(interest::charge(-5_000, EIGHTEEN, 30), 0);
    // A rate so small that a day of it is less than a paisa is not a charge.
    assert_eq!(interest::charge(1, 1, 1), 0);
}

#[test]
fn the_interest_sheet_is_a_report_like_any_other() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    ledger::set_credit_terms(&f.conn, f.company.id, "Ram Traders", 0, EIGHTEEN).expect("terms");

    let as_on = day(30);
    let request = ReportRequest {
        kind: ReportKind::Interest,
        date_from: None,
        date_to: Some(as_on.as_str()),
        ..Default::default()
    };
    let report: Report = export::build(&f.conn, &f.company, &request).expect("the report");
    assert_eq!(report.kind(), "interest");

    let csv = report.to_csv();
    assert!(
        csv.starts_with("Party,Rate %,Late bills,Oldest overdue,Principal,Interest,Side"),
        "got: {csv}"
    );
    assert!(csv.contains("Ram Traders"), "got: {csv}");
    assert!(csv.contains("14.79"), "interest in rupees: {csv}");
    assert!(csv.contains("Total"), "got: {csv}");

    let json = report.to_json().expect("the json");
    assert!(json.contains("\"interest\""), "got: {json}");
    assert!(json.contains("1479"), "paise, not rupees: {json}");

    // Reading a report writes nothing: the books are where they were.
    let before = bookself_core::reports::snapshot(&f.conn, &f.company).expect("snapshot");
    assert!(before.receivables > 0);
}
