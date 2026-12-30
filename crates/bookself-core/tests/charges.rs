//! Charges and TCS on a bill (m103).
//!
//! Three things a wrong bill costs a shop, and the reason these tests exist:
//!
//! 1. a charge that is added **after** the tax, so the GST on the freight is never charged;
//! 2. a TCS that lands in the GST figures, so the shop's return claims tax it never collected;
//! 3. a paper whose rows do not add up to the figure printed under them.
//!
//! The first test is the sample this was built against, to the paisa: 1,27,145.00 of goods plus
//! 1,271.45 of charges is 1,28,416.45 of taxable value, 9% + 9% of it is 11,557.48 twice, and
//! the total rounds to 1,51,531.00.

mod common;

use bookself_core::bill::Bill;
use bookself_core::models::Side;
use bookself_core::voucher::{self, Charges, Discount, SaleInput};
use common::{fixture, Fixture};

/// One sale, posted and read back the way the paper reads it.
fn sale_with(f: &Fixture, charges: Charges, tcs_bp: i64) -> Bill {
    let posted = voucher::sale_with_items_charged(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            party_gstin: Some("08AAACR1234F1Z9"),
            place_of_supply: Some("08"),
            taxable: 12_714_500,
            gst_rate_bp: 1_800,
            discount: Discount::None,
            round_off: true,
            narration: "",
            ..Default::default()
        },
        &[],
        charges,
        tcs_bp,
    )
    .expect("sale");
    Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill")
}

/// 1,27,145.00 + 1,271.45 of charges, 18% GST, rounded.
fn the_sample() -> Charges {
    Charges {
        transport: 100_000,
        packing: 27_145,
        testing: 0,
    }
}

#[test]
fn the_sample_bill_adds_up_to_the_paisa() {
    let f = fixture();
    let bill = sale_with(&f, the_sample(), 0);

    assert_eq!(bill.gross, 12_714_500, "1,27,145.00 of goods");
    assert_eq!(bill.charges.total(), 127_145, "1,271.45 of charges");
    // The charges are inside the taxable value: 1,27,145.00 + 1,271.45.
    assert_eq!(bill.taxable, 12_841_645, "1,28,416.45 taxable");

    // 9% + 9% of that, to the paisa.
    let row = bill.tax_rows.first().expect("a taxed bill");
    assert_eq!(row.cgst, 1_155_748, "11,557.48 CGST");
    assert_eq!(row.sgst, 1_155_748, "11,557.48 SGST");
    assert_eq!(bill.tax_total, 2_311_496, "23,114.96 tax");

    // 1,51,531.41 exact, rounded down to the rupee by 41 paisa.
    assert_eq!(bill.round_off, -41);
    assert_eq!(bill.total, 15_153_100, "1,51,531.00");
}

#[test]
fn the_bill_there_is_no_charge_posts_exactly_as_before() {
    // The plain screen and the charged one are one arithmetic: with nothing to add they must
    // post the same voucher, to the paisa. This is what makes m103 safe for every bill already
    // in the books.
    let f = fixture();
    let plain = voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            party_gstin: Some("08AAACR1234F1Z9"),
            place_of_supply: Some("08"),
            taxable: 12_714_500,
            gst_rate_bp: 1_800,
            round_off: true,
            ..Default::default()
        },
        &[],
    )
    .expect("plain sale");
    let plain = Bill::build(&f.conn, &f.company, plain.voucher.id).expect("bill");

    let charged = sale_with(&f, Charges::NONE, 0);
    assert_eq!(plain.total, charged.total);
    assert_eq!(plain.taxable, charged.taxable);
    assert!(charged.charges.is_none());
    assert_eq!(charged.tcs, 0);
}

#[test]
fn the_legs_of_a_charged_bill_balance() {
    let f = fixture();
    let bill = sale_with(&f, the_sample(), 0);
    let posted = voucher::get_by_number(&f.conn, f.company.id, &bill.number).expect("voucher");

    let mut debits = 0;
    let mut credits = 0;
    for entry in &posted.entries {
        match entry.side {
            Side::Debit => debits += entry.amount,
            Side::Credit => credits += entry.amount,
        }
    }
    assert_eq!(debits, credits, "every posting balances");
    // And the party's own leg is the paper's total, to the paisa. (The two sides need not equal
    // the total: the paisa the rounding moved sits on the other side of it when the bill was
    // rounded down.)
    let party = posted
        .entries
        .iter()
        .find(|entry| entry.ledger_name == "Ram Traders")
        .expect("the party's own leg");
    assert_eq!(party.side, Side::Debit);
    assert_eq!(
        party.amount, bill.total,
        "the customer owes what the paper says"
    );
}

#[test]
fn a_charge_cannot_be_negative_and_is_refused_by_name() {
    let f = fixture();
    let error = voucher::sale_with_items_charged(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1_800,
            ..Default::default()
        },
        &[],
        Charges {
            transport: -1,
            ..Charges::NONE
        },
        0,
    )
    .expect_err("a negative charge is not money");
    let text = error.to_string();
    assert!(
        text.contains("transport"),
        "the shop is told which box is wrong: {text}"
    );
}

#[test]
fn tcs_is_collected_after_the_tax_and_on_its_own_ledger() {
    let f = fixture();
    // 0.1% -- the rate s.206C(1H) is usually read at -- on a bill of 1,27,145.00.
    let bill = sale_with(&f, the_sample(), 10);

    // TCS is 0.1% of what the buyer is billed: value + GST.
    let base = bill.taxable + bill.tax_total;
    assert_eq!(bill.tcs_bp, 10);
    assert_eq!(bill.tcs, voucher::tcs_for(base, 10));
    assert!(bill.tcs > 0);

    // It is not GST and it is not inside the taxable value: the taxable value is the goods and
    // the charges only, which is what GSTR-1 and 3B read.
    assert_eq!(bill.taxable, 12_841_645);
    assert_eq!(bill.tax_total, 2_311_496);

    // It is a liability of the shop's, under Duties & Taxes, and its own ledger.
    let ledger = bookself_core::ledger::get(
        &f.conn,
        f.company.id,
        bookself_core::chart::LEDGER_TCS_PAYABLE,
    )
    .expect("the TCS ledger was created by the bill that collected it");
    assert_eq!(ledger.group_name, bookself_core::chart::GROUP_DUTIES);

    // And the bill still adds up: value + tax + TCS + rounding is the party's leg.
    assert_eq!(
        bill.taxable + bill.tax_total + bill.tcs + bill.round_off,
        bill.total
    );
}

#[test]
fn a_bill_that_collects_no_tcs_leaves_no_ledger_behind() {
    // A shop that never collects TCS has no business reading a ledger it has never touched.
    let f = fixture();
    let bill = sale_with(&f, the_sample(), 0);
    assert_eq!(bill.tcs, 0);
    assert!(bookself_core::ledger::find(
        &f.conn,
        f.company.id,
        bookself_core::chart::LEDGER_TCS_PAYABLE
    )
    .expect("lookup")
    .is_none());
}
