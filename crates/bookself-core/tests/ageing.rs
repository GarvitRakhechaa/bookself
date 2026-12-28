//! Outstanding: what is still owed, in both directions, and how long each rupee has sat there.
//!
//! The books hold no bill-wise reference for a party, so ageing is FIFO: the oldest open bill
//! is the one a receipt settles first. That is what a shopkeeper means by "which bill is still
//! open", and every test here is that idea in one shape or another.

mod common;

use bookself_core::export::{self, ReportKind, ReportRequest};
use bookself_core::ledger;
use bookself_core::reports::{self, AgeingSide};
use bookself_core::voucher::{self, PurchaseInput, SaleInput, TransferInput};
use common::{fixture, Fixture, FY_START, LATER};

/// A sale on a date, for a party, with no tax so the figures are the figures.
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
            narration: "",
            ..TransferInput::default()
        },
    )
    .expect("receipt");
}

/// Money out to a supplier's account.
fn payment(f: &Fixture, supplier: &str, date: &str, amount: i64) {
    voucher::payment(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Cash",
            to: supplier,
            amount,
            date: Some(date),
            narration: "",
            ..TransferInput::default()
        },
    )
    .expect("payment");
}

/// Make sure a ledger is on file, so a transfer can name it.
fn open_ledger(f: &Fixture, name: &str, group: &str) {
    ledger::ensure(&f.conn, f.company.id, name, group, None, None).expect("ledger");
}

fn receivable(f: &Fixture, as_on: &str) -> reports::Ageing {
    reports::ageing(&f.conn, &f.company, AgeingSide::Receivable, Some(as_on)).expect("ageing")
}

#[test]
fn a_fresh_bill_is_in_the_first_bucket() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, 100_000);
    // Ten days later it is ten days old.
    let aged = receivable(&f, "2026-04-11");

    assert_eq!(
        aged.buckets,
        vec!["0-30", "31-60", "61-90", "91-180", "180+"]
    );
    assert_eq!(aged.rows.len(), 1);
    assert_eq!(aged.rows[0].party, "Ram Traders");
    assert_eq!(aged.rows[0].total, 100_000);
    assert_eq!(aged.rows[0].buckets, vec![100_000, 0, 0, 0, 0]);
    assert_eq!(aged.totals, vec![100_000, 0, 0, 0, 0]);
    assert_eq!(aged.total, 100_000);
}

#[test]
fn the_buckets_are_the_ages_a_shop_chases_by() {
    let f = fixture();
    // One bill inside each bucket, all read on the same day.
    sale(&f, "Ram Traders", "2026-10-10", 1_000); // 1 day
    sale(&f, "Shyam Stores", "2026-09-01", 2_000); // 40 days
    sale(&f, "Gita Hardware", "2026-07-15", 3_000); // 88 days
    sale(&f, "Mohan Traders", "2026-06-01", 4_000); // 132 days
    sale(&f, "Bansal Store", "2026-04-12", 5_000); // 182 days
    let aged = receivable(&f, "2026-10-11");

    let row = |party: &str| {
        aged.rows
            .iter()
            .find(|line| line.party == party)
            .unwrap_or_else(|| panic!("no row for {party}"))
            .clone()
    };
    assert_eq!(row("Ram Traders").buckets, vec![1_000, 0, 0, 0, 0]);
    assert_eq!(row("Shyam Stores").buckets, vec![0, 2_000, 0, 0, 0]);
    assert_eq!(row("Gita Hardware").buckets, vec![0, 0, 3_000, 0, 0]);
    assert_eq!(row("Mohan Traders").buckets, vec![0, 0, 0, 4_000, 0]);
    assert_eq!(row("Bansal Store").buckets, vec![0, 0, 0, 0, 5_000]);
    assert_eq!(aged.totals, vec![1_000, 2_000, 3_000, 4_000, 5_000]);
    assert_eq!(aged.total, 15_000);
}

#[test]
fn a_receipt_settles_the_oldest_bill_first() {
    let f = fixture();
    sale(&f, "Ram Traders", "2026-04-01", 10_000); // old
    sale(&f, "Ram Traders", "2026-09-01", 20_000); // new
    receipt(&f, "Ram Traders", "2026-09-10", 10_000);

    let aged = receivable(&f, "2026-09-20");
    // The 10,000 paid off April; what is left is September's, which is 19 days old.
    assert_eq!(aged.rows[0].total, 20_000);
    assert_eq!(aged.rows[0].buckets, vec![20_000, 0, 0, 0, 0]);
}

#[test]
fn a_part_payment_leaves_the_rest_in_the_bucket_it_was_always_in() {
    let f = fixture();
    sale(&f, "Ram Traders", "2026-04-01", 10_000);
    receipt(&f, "Ram Traders", "2026-06-01", 4_000);

    let aged = receivable(&f, "2026-06-02");
    assert_eq!(
        aged.rows[0].buckets,
        vec![0, 0, 6_000, 0, 0],
        "the bill is as old as it ever was; only the amount changed"
    );
}

#[test]
fn an_advance_shows_below_the_zero_line_and_is_not_old() {
    let f = fixture();
    open_ledger(&f, "Ram Traders", "Sundry Debtors");
    receipt(&f, "Ram Traders", "2026-04-05", 5_000);

    let aged = receivable(&f, "2026-09-30");
    assert_eq!(aged.rows[0].total, -5_000, "the shop owes the customer");
    assert_eq!(
        aged.rows[0].buckets,
        vec![-5_000, 0, 0, 0, 0],
        "an advance is not 150 days old -- it is simply not ours"
    );
}

#[test]
fn a_bill_after_the_date_is_not_outstanding_yet() {
    let f = fixture();
    sale(&f, "Ram Traders", LATER, 100_000);

    let aged = receivable(&f, FY_START);
    assert!(aged.is_empty(), "nothing had been billed on the first day");
}

#[test]
fn a_cancelled_bill_is_not_chased() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 0,
            date: Some("2026-04-01"),
            ..SaleInput::default()
        },
    )
    .expect("sale");
    voucher::cancel(&f.conn, posted.voucher.id, "typed twice").expect("cancel");

    assert!(receivable(&f, "2026-09-01").is_empty());
}

#[test]
fn the_other_side_of_the_books_ages_the_same_way() {
    let f = fixture();
    open_ledger(&f, "Acme Exports", "Sundry Creditors");
    purchase(&f, "Acme Exports", "2026-04-01", 50_000);
    purchase(&f, "Acme Exports", "2026-09-01", 30_000);
    payment(&f, "Acme Exports", "2026-09-05", 50_000);

    let payable = reports::ageing(&f.conn, &f.company, AgeingSide::Payable, Some("2026-09-20"))
        .expect("aged");
    assert_eq!(payable.side.label(), "payable");
    assert_eq!(payable.rows[0].party, "Acme Exports");
    assert_eq!(payable.rows[0].total, 30_000);
    assert_eq!(payable.rows[0].buckets, vec![30_000, 0, 0, 0, 0]);
}

#[test]
fn the_opening_balance_is_as_old_as_the_books() {
    let f = fixture();
    open_ledger(&f, "Ram Traders", "Sundry Debtors");
    let ram = ledger::get(&f.conn, f.company.id, "Ram Traders").expect("ledger");
    ledger::update(
        &f.conn,
        ram.id,
        &ledger::LedgerUpdate {
            opening: Some(7_500),
            ..ledger::LedgerUpdate::default()
        },
    )
    .expect("opening");

    // Read in December, the April opening is the oldest thing on the books.
    let aged = receivable(&f, LATER);
    assert_eq!(aged.rows[0].total, 7_500);
    assert_eq!(
        aged.rows[0].buckets,
        vec![0, 0, 0, 0, 7_500],
        "an opening balance was owed before the first voucher"
    );
}

#[test]
fn both_sides_come_out_of_one_call_and_one_file() {
    let f = fixture();
    sale(&f, "Ram Traders", "2026-04-01", 100_000);
    purchase(&f, "Acme Exports", "2026-04-01", 40_000);

    let both = reports::outstanding(&f.conn, &f.company, Some("2026-04-15")).expect("both sides");
    assert_eq!(both.receivable.total, 100_000);
    assert_eq!(both.payable.total, 40_000);
    assert_eq!(both.as_on, "2026-04-15");

    // And the same figures through the seam every screen and export shares.
    let report = export::build(
        &f.conn,
        &f.company,
        &ReportRequest {
            kind: ReportKind::Outstanding,
            date_to: Some("2026-04-15"),
            ..ReportRequest::default()
        },
    )
    .expect("built");
    assert_eq!(report.kind(), "outstanding");

    let csv = report.to_csv();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "Type,Party,Total,0-30,31-60,61-90,91-180,180+");
    assert!(lines
        .iter()
        .any(|line| line.starts_with("Receivable,Ram Traders,")));
    assert!(lines
        .iter()
        .any(|line| line.starts_with("Payable,Acme Exports,")));
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("Receivable,Total,1000.00,")),
        "the column totals are in the file: {csv}"
    );

    let json = report.to_json().expect("json");
    assert!(json.contains("\"kind\": \"outstanding\""));
    assert!(json.contains("\"receivable\""));
    assert!(json.contains("\"payable\""));
}

#[test]
fn the_biggest_debtor_is_at_the_top_of_the_list() {
    let f = fixture();
    sale(&f, "Small Buyer", "2026-04-01", 1_000);
    sale(&f, "Big Buyer", "2026-04-01", 90_000);
    sale(&f, "Middle Buyer", "2026-04-01", 20_000);

    let aged = receivable(&f, "2026-04-02");
    let names: Vec<&str> = aged.rows.iter().map(|row| row.party.as_str()).collect();
    assert_eq!(names, vec!["Big Buyer", "Middle Buyer", "Small Buyer"]);
}
