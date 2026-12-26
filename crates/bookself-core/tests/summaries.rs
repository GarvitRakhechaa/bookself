//! Voucher list rows: one query for the day book and the cancel screen.
//!
//! The rule this file protects: a list row must say the same thing as the voucher it
//! points at. The day book shows a total, and the day book must not disagree with the
//! trial balance that the same voucher feeds.

mod common;

use bookself_core::models::VoucherType;
use bookself_core::voucher::{self, PurchaseInput, SaleInput, VoucherFilter};
use bookself_core::Voucher;
use common::{fixture, FY_START, LATER};

fn sale(f: &common::Fixture, party: &str, taxable: i64, date: &str) -> Voucher {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party,
            taxable,
            gst_rate_bp: 1800,
            date: Some(date),
            narration: "listed",
            ..Default::default()
        },
    )
    .expect("sale")
    .voucher
}

fn purchase(f: &common::Fixture, supplier: &str, taxable: i64, date: &str) -> Voucher {
    voucher::purchase(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier,
            taxable,
            gst_rate_bp: 1800,
            date: Some(date),
            narration: "listed",
            ..Default::default()
        },
    )
    .expect("purchase")
    .voucher
}

#[test]
fn a_summary_matches_its_voucher() {
    let f = fixture();
    let posted = sale(&f, "Ram Traders", 100_000, FY_START);

    let rows = voucher::summaries(&f.conn, f.company.id, &VoucherFilter::default()).expect("rows");
    assert_eq!(rows.len(), 1);
    let row = &rows[0];

    assert_eq!(row.id, posted.id);
    assert_eq!(row.number, posted.number);
    assert_eq!(row.date, FY_START);
    assert_eq!(row.voucher_type, VoucherType::Sale);
    assert_eq!(
        row.total,
        posted.total(),
        "the list total is the voucher total"
    );
    assert_eq!(row.total, 118_000, "1,000.00 + 18% GST");
    assert!(!row.is_cancelled());
    assert_eq!(row.cancel_reason_text(), "");
}

#[test]
fn a_cancelled_voucher_leaves_the_live_list() {
    let f = fixture();
    let kept = sale(&f, "Ram Traders", 100_000, FY_START);
    let gone = sale(&f, "Shyam Stores", 50_000, FY_START);
    voucher::cancel(&f.conn, gone.id, "wrong party").expect("cancel");

    let live = voucher::summaries(&f.conn, f.company.id, &VoucherFilter::default()).expect("live");
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].id, kept.id);

    let audit = voucher::summaries(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            include_cancelled: true,
            ..Default::default()
        },
    )
    .expect("audit list");
    assert_eq!(audit.len(), 2);

    let cancelled = audit
        .iter()
        .find(|row| row.id == gone.id)
        .expect("the cancelled row is kept for the audit trail");
    assert!(cancelled.is_cancelled());
    assert_eq!(cancelled.cancel_reason_text(), "wrong party");
    assert_eq!(cancelled.total, 59_000, "the amount is still readable");
}

#[test]
fn the_list_narrows_by_kind() {
    let f = fixture();
    sale(&f, "Ram Traders", 100_000, FY_START);
    purchase(&f, "Shyam Supplies", 200_000, FY_START);

    let only_sales = voucher::summaries(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            kind: Some(VoucherType::Sale),
            ..Default::default()
        },
    )
    .expect("sales");
    assert_eq!(only_sales.len(), 1);
    assert_eq!(only_sales[0].voucher_type, VoucherType::Sale);

    let only_purchases = voucher::summaries(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            kind: Some(VoucherType::Purchase),
            ..Default::default()
        },
    )
    .expect("purchases");
    assert_eq!(only_purchases.len(), 1);
    assert_eq!(only_purchases[0].voucher_type, VoucherType::Purchase);
}

#[test]
fn the_list_narrows_by_date() {
    let f = fixture();
    sale(&f, "Ram Traders", 100_000, FY_START);
    sale(&f, "Ram Traders", 50_000, LATER);

    let from_later = voucher::summaries(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            date_from: Some(LATER),
            ..Default::default()
        },
    )
    .expect("from later");
    assert_eq!(from_later.len(), 1);
    assert_eq!(from_later[0].date, LATER);

    let up_to_start = voucher::summaries(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            date_to: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("up to start");
    assert_eq!(up_to_start.len(), 1);
    assert_eq!(up_to_start[0].date, FY_START);

    // An empty string means "no bound", not "a date of nothing".
    let everything = voucher::summaries(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            date_from: Some(""),
            date_to: Some("   "),
            ..Default::default()
        },
    )
    .expect("no bounds");
    assert_eq!(everything.len(), 2);
}

#[test]
fn the_limit_keeps_the_oldest_first() {
    let f = fixture();
    sale(&f, "Ram Traders", 10_000, FY_START);
    sale(&f, "Ram Traders", 20_000, "2026-06-15");
    sale(&f, "Ram Traders", 30_000, LATER);

    let first_two = voucher::summaries(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            limit: Some(2),
            ..Default::default()
        },
    )
    .expect("limited");
    assert_eq!(first_two.len(), 2);
    assert_eq!(first_two[0].date, FY_START);
    assert_eq!(first_two[1].date, "2026-06-15");
}

#[test]
fn summaries_agree_with_the_full_list() {
    let f = fixture();
    common::seed_demo(&f);

    let full = voucher::list(&f.conn, f.company.id, &VoucherFilter::default()).expect("list");
    let rows = voucher::summaries(&f.conn, f.company.id, &VoucherFilter::default()).expect("rows");

    assert_eq!(rows.len(), full.len(), "same set of vouchers");
    assert_eq!(rows.len(), 7, "the demo books");
    for (row, voucher) in rows.iter().zip(full.iter()) {
        assert_eq!(row.id, voucher.id);
        assert_eq!(row.number, voucher.number);
        assert_eq!(row.date, voucher.date);
        assert_eq!(row.total, voucher.total());
    }
}

#[test]
fn an_empty_company_has_no_summaries() {
    let f = fixture();
    let rows = voucher::summaries(&f.conn, f.company.id, &VoucherFilter::default()).expect("rows");
    assert!(rows.is_empty());
}
