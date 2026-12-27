//! Credit notes and debit notes: the sale and the purchase, reversed.
//!
//! A note is not a stored "negative voucher". It is an ordinary double entry with the
//! sides swapped, which is why the reports need to know nothing about notes: the GST
//! summary and the profit fall by a note because the ledgers they read went the other way.

mod common;

use bookself_core::error::BookselfError;
use bookself_core::models::Side;
use bookself_core::reports;
use bookself_core::voucher::{self, PurchaseInput, SaleInput};
use common::{fixture, FY_START};

/// Maharashtra. The company's own state is 08 (Rajasthan), so this is an inter-state supply.
const INTER_STATE: &str = "27";

fn sale_input<'a>(party: &'a str, taxable: i64, place: Option<&'a str>) -> SaleInput<'a> {
    SaleInput {
        party,
        taxable,
        gst_rate_bp: 1800,
        place_of_supply: place,
        date: Some(FY_START),
        narration: "returned goods",
        ..Default::default()
    }
}

fn purchase_input(supplier: &str, taxable: i64) -> PurchaseInput<'_> {
    PurchaseInput {
        supplier,
        taxable,
        gst_rate_bp: 1800,
        date: Some(FY_START),
        narration: "returned goods",
        ..Default::default()
    }
}

fn amount_for(voucher: &bookself_core::models::Voucher, ledger: &str, side: Side) -> i64 {
    voucher
        .entries
        .iter()
        .find(|entry| entry.ledger_name == ledger && entry.side == side)
        .map(|entry| entry.amount)
        .unwrap_or(0)
}

#[test]
fn a_credit_note_reverses_a_sale() {
    let f = fixture();
    let sale = voucher::sale(
        &f.conn,
        &f.company,
        &sale_input("Ram Traders", 100_000, None),
    )
    .expect("sale");
    assert_eq!(sale.voucher.number, "SAL-0001");

    let note = voucher::credit_note(
        &f.conn,
        &f.company,
        &sale_input("Ram Traders", 100_000, None),
    )
    .expect("credit note");
    assert_eq!(note.voucher.number, "CRN-0001");

    // The party is square again and the books are empty: nothing left to report.
    let trial_balance = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");
    assert!(trial_balance.balanced());
    assert_eq!(trial_balance.total_debit, 0);
    assert_eq!(trial_balance.total_credit, 0);
    assert!(trial_balance.rows.is_empty());
}

#[test]
fn a_credit_note_carries_the_sale_side_reversed() {
    let f = fixture();
    let note = voucher::credit_note(
        &f.conn,
        &f.company,
        &sale_input("Ram Traders", 100_000, None),
    )
    .expect("credit note");

    // Sales 1,000 Dr, CGST + SGST 90 each Dr, party 1,180 Cr: the sale's four lines, flipped.
    assert_eq!(amount_for(&note.voucher, "Sales A/c", Side::Debit), 100_000);
    assert_eq!(amount_for(&note.voucher, "CGST Output", Side::Debit), 9_000);
    assert_eq!(amount_for(&note.voucher, "SGST Output", Side::Debit), 9_000);
    assert_eq!(
        amount_for(&note.voucher, "Ram Traders", Side::Credit),
        118_000
    );
    let debit: i64 = note
        .voucher
        .entries
        .iter()
        .filter(|entry| entry.side == Side::Debit)
        .map(|entry| entry.amount)
        .sum();
    let credit: i64 = note
        .voucher
        .entries
        .iter()
        .filter(|entry| entry.side == Side::Credit)
        .map(|entry| entry.amount)
        .sum();
    assert_eq!(debit, credit);
}

#[test]
fn a_credit_note_takes_its_gst_out_of_the_summary() {
    let f = fixture();
    voucher::sale(
        &f.conn,
        &f.company,
        &sale_input("Ram Traders", 100_000, None),
    )
    .expect("sale");
    let before = reports::gst_summary(&f.conn, &f.company, Some(FY_START), Some(FY_START))
        .expect("gst summary");
    assert_eq!(before.net_payable(), 18_000);

    voucher::credit_note(
        &f.conn,
        &f.company,
        &sale_input("Ram Traders", 25_000, None),
    )
    .expect("credit note");
    let after = reports::gst_summary(&f.conn, &f.company, Some(FY_START), Some(FY_START))
        .expect("gst summary");
    assert_eq!(after.net_payable(), 18_000 - 4_500);
}

#[test]
fn an_inter_state_credit_note_uses_igst() {
    let f = fixture();
    let note = voucher::credit_note(
        &f.conn,
        &f.company,
        &sale_input("Mumbai Traders", 50_000, Some(INTER_STATE)),
    )
    .expect("credit note");

    assert_eq!(amount_for(&note.voucher, "IGST Output", Side::Debit), 9_000);
    assert_eq!(amount_for(&note.voucher, "CGST Output", Side::Debit), 0);
    assert_eq!(amount_for(&note.voucher, "SGST Output", Side::Debit), 0);
}

#[test]
fn a_debit_note_reverses_a_purchase() {
    let f = fixture();
    let purchase = voucher::purchase(
        &f.conn,
        &f.company,
        &purchase_input("Sharma Steels", 60_000),
    )
    .expect("purchase");
    assert_eq!(purchase.voucher.number, "PUR-0001");

    let note = voucher::debit_note(
        &f.conn,
        &f.company,
        &purchase_input("Sharma Steels", 60_000),
    )
    .expect("debit note");
    assert_eq!(note.voucher.number, "DBN-0001");

    // Purchase 600 Cr, CGST + SGST 54 each Cr, supplier 708 Dr.
    assert_eq!(
        amount_for(&note.voucher, "Purchase A/c", Side::Credit),
        60_000
    );
    assert_eq!(amount_for(&note.voucher, "CGST Input", Side::Credit), 5_400);
    assert_eq!(amount_for(&note.voucher, "SGST Input", Side::Credit), 5_400);
    assert_eq!(
        amount_for(&note.voucher, "Sharma Steels", Side::Debit),
        70_800
    );

    let trial_balance = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");
    assert!(trial_balance.balanced());
    assert_eq!(trial_balance.total_debit, 0);
}

#[test]
fn notes_use_their_own_number_series() {
    let f = fixture();
    let sale = voucher::sale(
        &f.conn,
        &f.company,
        &sale_input("Ram Traders", 10_000, None),
    )
    .expect("sale");
    let credit = voucher::credit_note(&f.conn, &f.company, &sale_input("Ram Traders", 5_000, None))
        .expect("credit note");
    let purchase = voucher::purchase(
        &f.conn,
        &f.company,
        &purchase_input("Sharma Steels", 10_000),
    )
    .expect("purchase");
    let debit = voucher::debit_note(&f.conn, &f.company, &purchase_input("Sharma Steels", 5_000))
        .expect("debit note");

    assert_eq!(sale.voucher.number, "SAL-0001");
    assert_eq!(credit.voucher.number, "CRN-0001");
    assert_eq!(purchase.voucher.number, "PUR-0001");
    assert_eq!(debit.voucher.number, "DBN-0001");
}

#[test]
fn a_note_refuses_what_the_voucher_it_reverses_refuses() {
    let f = fixture();
    assert!(
        matches!(
            voucher::credit_note(&f.conn, &f.company, &sale_input("  ", 10_000, None)),
            Err(BookselfError::Validation(_))
        ),
        "a blank party should be refused"
    );
    assert!(
        matches!(
            voucher::debit_note(&f.conn, &f.company, &purchase_input("Sharma Steels", 0)),
            Err(BookselfError::Validation(_))
        ),
        "a zero amount should be refused"
    );
}

#[test]
fn a_quote_and_the_note_it_previews_agree() {
    let f = fixture();
    let input = sale_input("Ram Traders", 40_000, None);
    let quote = voucher::quote_credit_note(&f.conn, &f.company, &input).expect("quote");
    let note = voucher::credit_note(&f.conn, &f.company, &input).expect("credit note");

    assert_eq!(quote.total, 47_200);
    assert_eq!(quote.tax(), 7_200);
    assert_eq!(
        amount_for(&note.voucher, "Ram Traders", Side::Credit),
        quote.total
    );
}
