//! The entry-screen backend: what a voucher will do before it is posted.
//!
//! The rule this file protects: a form that is filled in and abandoned must leave no
//! trace, and the numbers it showed must be the numbers that get posted.

mod common;

use bookself_core::models::{Side, Voucher, VoucherType};
use bookself_core::voucher::{
    self, JournalInput, LegQuote, PurchaseInput, SaleInput, TransferInput,
};
use bookself_core::{chart, ledger, reports, BookselfError};
use common::{fixture, FY_START};

fn credit_for(voucher: &bookself_core::Voucher, name: &str) -> i64 {
    voucher
        .entries
        .iter()
        .filter(|entry| entry.ledger_name == name && entry.side == Side::Credit)
        .map(|entry| entry.amount)
        .sum()
}

fn debit_for(voucher: &bookself_core::Voucher, name: &str) -> i64 {
    voucher
        .entries
        .iter()
        .filter(|entry| entry.ledger_name == name && entry.side == Side::Debit)
        .map(|entry| entry.amount)
        .sum()
}

#[test]
fn quoting_a_sale_writes_nothing() {
    let f = fixture();
    let ledgers_before = ledger::list(&f.conn, f.company.id, None)
        .expect("ledgers")
        .len();

    let quote = voucher::quote_sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Walk-in Customer",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("quote");

    assert_eq!(quote.taxable, 100_000);
    assert_eq!(quote.cgst, 9_000);
    assert_eq!(quote.sgst, 9_000);
    assert_eq!(quote.igst, 0);
    assert_eq!(quote.tax(), 18_000);
    assert_eq!(quote.total, 118_000);
    assert!(quote.is_intra_state());

    // No voucher, no ledger: the party is created by the post, not by the form.
    assert_eq!(voucher::count(&f.conn, f.company.id).expect("count"), 0);
    assert_eq!(
        ledger::list(&f.conn, f.company.id, None)
            .expect("ledgers")
            .len(),
        ledgers_before
    );
    assert!(ledger::find(&f.conn, f.company.id, "Walk-in Customer")
        .expect("find")
        .is_none());
}

#[test]
fn quote_matches_the_posted_voucher() {
    let f = fixture();
    let input = SaleInput {
        party: "Ram Traders",
        taxable: 333_300,
        gst_rate_bp: 1800,
        date: Some(FY_START),
        narration: "Quoted, then posted",
        ..Default::default()
    };

    let quote = voucher::quote_sale(&f.conn, &f.company, &input).expect("quote");
    let posted = voucher::sale(&f.conn, &f.company, &input).expect("sale");

    assert_eq!(posted.voucher.total(), quote.total);
    assert_eq!(credit_for(&posted.voucher, "Sales A/c"), quote.taxable);
    assert_eq!(credit_for(&posted.voucher, "CGST Output"), quote.cgst);
    assert_eq!(credit_for(&posted.voucher, "SGST Output"), quote.sgst);
    assert_eq!(credit_for(&posted.voucher, "IGST Output"), quote.igst);
}

#[test]
fn an_inter_state_quote_uses_igst() {
    let f = fixture();
    let quote = voucher::quote_sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Maharashtra Trader",
            taxable: 100_000,
            gst_rate_bp: 1800,
            place_of_supply: Some("27"),
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("quote");

    assert_eq!(quote.igst, 18_000);
    assert_eq!(quote.cgst, 0);
    assert_eq!(quote.sgst, 0);
    assert!(!quote.is_intra_state());
    assert!(quote.notes.is_empty(), "a known state needs no warning");
}

#[test]
fn the_odd_paisa_goes_to_sgst_in_the_quote_too() {
    let f = fixture();
    let quote = voucher::quote_sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 333_300,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("quote");

    assert_eq!(quote.tax(), 59_994, "no paisa lost to rounding");
    assert_eq!(quote.cgst, 29_997);
    assert_eq!(quote.sgst, 29_997);
}

#[test]
fn a_zero_rate_quote_has_no_tax_lines() {
    let f = fixture();
    let quote = voucher::quote_sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 50_000,
            gst_rate_bp: 0,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("quote");

    assert_eq!(quote.tax(), 0);
    assert_eq!(quote.total, 50_000);
}

#[test]
fn a_quote_without_state_codes_warns_but_still_answers() {
    let f = common::fixture_without_state();
    let quote = voucher::quote_sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("quote");

    assert_eq!(quote.cgst, 9_000, "assumes intra-state");
    assert_eq!(
        quote.notes.len(),
        1,
        "the UI must be able to explain itself"
    );
    assert!(quote.notes[0].contains("state code"));
}

#[test]
fn a_quote_refuses_what_the_post_would_refuse() {
    let f = fixture();

    let blank = voucher::quote_sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "   ",
            taxable: 100_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect_err("blank party");
    assert!(matches!(blank, BookselfError::Validation(_)), "{blank}");

    let zero = voucher::quote_sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 0,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect_err("zero amount");
    assert!(matches!(zero, BookselfError::Validation(_)), "{zero}");
    assert_eq!(voucher::count(&f.conn, f.company.id).expect("count"), 0);
}

#[test]
fn a_purchase_quote_mirrors_the_sale_quote() {
    let f = fixture();
    let quote = voucher::quote_purchase(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable: 200_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("quote");
    assert_eq!(quote.total, 236_000);
    assert_eq!(quote.tax(), 36_000);

    let posted = voucher::purchase(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable: 200_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("purchase");

    // The tax sits on the debit side for a purchase: it is input credit.
    assert_eq!(debit_for(&posted.voucher, "CGST Input"), quote.cgst);
    assert_eq!(debit_for(&posted.voucher, "SGST Input"), quote.sgst);
    assert_eq!(debit_for(&posted.voucher, "Purchase A/c"), quote.taxable);
}

#[test]
fn the_next_number_is_shown_but_not_reserved() {
    let f = fixture();
    let first = voucher::next_number_preview(&f.conn, &f.company, VoucherType::Sale).expect("next");
    assert_eq!(first, "SAL-0001");

    // Opening the form twice must not burn a number.
    let again = voucher::next_number_preview(&f.conn, &f.company, VoucherType::Sale).expect("next");
    assert_eq!(again, first);

    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");
    assert_eq!(posted.voucher.number, first, "the preview was the truth");

    let after = voucher::next_number_preview(&f.conn, &f.company, VoucherType::Sale).expect("next");
    assert_eq!(after, "SAL-0002");
}

#[test]
fn numbers_are_previewed_per_type() {
    let f = fixture();
    let sale = voucher::next_number_preview(&f.conn, &f.company, VoucherType::Sale).expect("sale");
    let purchase =
        voucher::next_number_preview(&f.conn, &f.company, VoucherType::Purchase).expect("purchase");
    let journal =
        voucher::next_number_preview(&f.conn, &f.company, VoucherType::Journal).expect("journal");

    assert_eq!(sale, "SAL-0001");
    assert_ne!(sale, purchase);
    assert_ne!(purchase, journal);
}

#[test]
fn a_quote_and_the_report_agree_after_posting() {
    let f = fixture();
    let quote = voucher::quote_sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("quote");
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");

    let tb = reports::trial_balance(&f.conn, f.company.id, None).expect("tb");
    assert!(tb.balanced());
    let party = tb
        .rows
        .iter()
        .find(|row| row.name == "Ram Traders")
        .expect("debtor row");
    assert_eq!(
        party.net(),
        quote.total,
        "the debtor owes exactly the quote"
    );
}

// ---------------------------------------------------------------------------
// M2.2: receipt, payment, contra and journal quoted before posting
// ---------------------------------------------------------------------------

/// A debtor that already exists, because a transfer will not invent one.
fn open_party(f: &common::Fixture) {
    ledger::ensure(
        &f.conn,
        f.company.id,
        "Ram Traders",
        chart::GROUP_DEBTORS,
        Some("08"),
        None,
    )
    .expect("party ledger");
}

fn legs_as_rows(quote: &LegQuote) -> Vec<(String, Side, i64)> {
    quote
        .legs
        .iter()
        .map(|leg| (leg.ledger.clone(), leg.side, leg.amount))
        .collect()
}

fn entries_as_rows(voucher: &Voucher) -> Vec<(String, Side, i64)> {
    voucher
        .entries
        .iter()
        .map(|entry| (entry.ledger_name.clone(), entry.side, entry.amount))
        .collect()
}

#[test]
fn a_receipt_quote_shows_the_two_legs_and_writes_nothing() {
    let f = fixture();
    open_party(&f);
    let quote = voucher::quote_transfer(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Ram Traders",
            to: "Cash",
            amount: 500_000,
            date: Some(FY_START),
            narration: "Part payment",
            ..Default::default()
        },
    )
    .expect("quote");

    assert_eq!(quote.legs.len(), 2);
    assert_eq!(
        quote.legs[0].ledger, "Ram Traders",
        "money leaves the debtor"
    );
    assert_eq!(quote.legs[0].side, Side::Credit);
    assert_eq!(quote.legs[1].ledger, "Cash");
    assert_eq!(quote.legs[1].side, Side::Debit);
    assert_eq!(quote.debit_total(), 500_000);
    assert_eq!(quote.credit_total(), 500_000);
    assert!(quote.balanced());
    assert!(quote.notes.is_empty());

    assert_eq!(voucher::count(&f.conn, f.company.id).expect("count"), 0);
}

#[test]
fn a_receipt_quote_matches_the_posted_voucher() {
    let f = fixture();
    open_party(&f);
    let input = TransferInput {
        from: "Ram Traders",
        to: "Bank",
        amount: 250_000,
        date: Some(FY_START),
        narration: "NEFT in",
        ..Default::default()
    };

    let quote = voucher::quote_transfer(&f.conn, &f.company, &input).expect("quote");
    let posted = voucher::receipt(&f.conn, &f.company, &input).expect("receipt");

    assert_eq!(legs_as_rows(&quote), entries_as_rows(&posted.voucher));
}

#[test]
fn a_transfer_quote_refuses_what_the_post_refuses() {
    let f = fixture();
    open_party(&f);

    let zero = voucher::quote_transfer(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Ram Traders",
            to: "Cash",
            amount: 0,
            ..Default::default()
        },
    )
    .expect_err("zero amount");
    assert!(matches!(zero, BookselfError::Validation(_)), "{zero}");

    let same = voucher::quote_transfer(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Cash",
            to: "Cash",
            amount: 100,
            ..Default::default()
        },
    )
    .expect_err("same ledger twice");
    assert!(matches!(same, BookselfError::Validation(_)), "{same}");

    assert_eq!(voucher::count(&f.conn, f.company.id).expect("count"), 0);
}

#[test]
fn a_transfer_quote_refuses_an_unknown_ledger() {
    let f = fixture();
    let missing = voucher::quote_transfer(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Nobody",
            to: "Cash",
            amount: 100,
            ..Default::default()
        },
    )
    .expect_err("unknown ledger");
    assert!(matches!(missing, BookselfError::NotFound(_)), "{missing}");
    assert_eq!(voucher::count(&f.conn, f.company.id).expect("count"), 0);
}

#[test]
fn a_journal_quote_shows_both_sides() {
    let f = fixture();
    let quote = voucher::quote_journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Cash",
            credit: "Bank",
            amount: 30_000,
            date: Some(FY_START),
            narration: "Cash withdrawn",
            ..Default::default()
        },
    )
    .expect("quote");

    assert_eq!(quote.legs.len(), 2);
    assert_eq!(quote.legs[0].ledger, "Cash");
    assert_eq!(quote.legs[0].side, Side::Debit);
    assert_eq!(quote.legs[1].ledger, "Bank");
    assert_eq!(quote.legs[1].side, Side::Credit);
    assert!(quote.balanced());
    assert_eq!(voucher::count(&f.conn, f.company.id).expect("count"), 0);
}

#[test]
fn a_journal_quote_matches_the_posted_voucher() {
    let f = fixture();
    let input = JournalInput {
        debit: "Cash",
        credit: "Bank",
        amount: 30_000,
        date: Some(FY_START),
        narration: "Cash withdrawn",
        ..Default::default()
    };

    let quote = voucher::quote_journal(&f.conn, &f.company, &input).expect("quote");
    let posted = voucher::journal(&f.conn, &f.company, &input).expect("journal");

    assert_eq!(legs_as_rows(&quote), entries_as_rows(&posted.voucher));
}

#[test]
fn a_journal_quote_refuses_the_same_ledger_on_both_sides() {
    let f = fixture();
    let same = voucher::quote_journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Cash",
            credit: "Cash",
            amount: 100,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect_err("same ledger");
    assert!(matches!(same, BookselfError::Validation(_)), "{same}");
    assert_eq!(voucher::count(&f.conn, f.company.id).expect("count"), 0);
}

#[test]
fn transfer_numbers_are_previewed_and_not_burned() {
    let f = fixture();
    open_party(&f);
    let first = voucher::next_number_preview(&f.conn, &f.company, VoucherType::Receipt)
        .expect("next receipt number");
    assert_eq!(first, "RCT-0001");
    assert_eq!(
        voucher::next_number_preview(&f.conn, &f.company, VoucherType::Receipt).expect("next"),
        first,
        "opening the form twice burns nothing"
    );

    let posted = voucher::receipt(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Ram Traders",
            to: "Cash",
            amount: 100_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("receipt");
    assert_eq!(posted.voucher.number, first);

    assert_eq!(
        voucher::next_number_preview(&f.conn, &f.company, VoucherType::Receipt).expect("next"),
        "RCT-0002"
    );
}
