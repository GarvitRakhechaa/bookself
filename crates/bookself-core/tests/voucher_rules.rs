//! Double-entry rules: if these break, the books are lying.

mod common;

use bookself_core::error::BookselfError;
use bookself_core::models::Side;
use bookself_core::voucher::{
    self, JournalInput, LineInput, PurchaseInput, SaleInput, TransferInput, VoucherFilter,
};
use bookself_core::{ledger, money};
use common::{fixture, seed_demo, FY_START, LATER};

fn entries(voucher: &bookself_core::models::Voucher) -> Vec<(String, Side, i64)> {
    voucher
        .entries
        .iter()
        .map(|e| (e.ledger_name.clone(), e.side, e.amount))
        .collect()
}

fn amount_for(voucher: &bookself_core::models::Voucher, ledger: &str, side: Side) -> i64 {
    voucher
        .entries
        .iter()
        .find(|e| e.ledger_name == ledger && e.side == side)
        .map(|e| e.amount)
        .unwrap_or(0)
}

#[test]
fn sale_splits_cgst_and_sgst_for_intra_state() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000, // ₹1,000
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    let v = &posted.voucher;
    assert_eq!(amount_for(v, "Ram Traders", Side::Debit), 118_000); // ₹1,180
    assert_eq!(amount_for(v, "Sales A/c", Side::Credit), 100_000);
    assert_eq!(amount_for(v, "CGST Output", Side::Credit), 9_000);
    assert_eq!(amount_for(v, "SGST Output", Side::Credit), 9_000);
    assert_eq!(v.total(), 118_000);
    assert!(posted.notes.iter().any(|n| n.contains("Ram Traders")));
}

#[test]
fn sale_uses_igst_for_inter_state() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Delhi Buyer",
            taxable: 100_000,
            gst_rate_bp: 1800,
            place_of_supply: Some("07"),
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    let v = &posted.voucher;
    assert_eq!(amount_for(v, "IGST Output", Side::Credit), 18_000);
    assert_eq!(amount_for(v, "CGST Output", Side::Credit), 0);
}

#[test]
fn sale_without_gst_has_no_tax_lines() {
    let f = fixture();
    let posted = voucher::sale(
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
    .unwrap();
    assert_eq!(posted.voucher.entries.len(), 2);
    assert_eq!(posted.voucher.total(), 50_000);
}

#[test]
fn purchase_mirrors_sale() {
    let f = fixture();
    let posted = voucher::purchase(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable: 200_000, // ₹2,000
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    let v = &posted.voucher;
    assert_eq!(amount_for(v, "Purchase A/c", Side::Debit), 200_000);
    assert_eq!(amount_for(v, "Shyam Supplies", Side::Credit), 236_000);
    assert_eq!(amount_for(v, "CGST Input", Side::Debit), 18_000);
    assert_eq!(amount_for(v, "SGST Input", Side::Debit), 18_000);
}

#[test]
fn payment_and_receipt_follow_the_transfer_rule() {
    let f = fixture();
    ledger::create(
        &f.conn,
        f.company.id,
        &ledger::NewLedger::new("Shyam Supplies", "Sundry Creditors"),
    )
    .unwrap();

    let payment = voucher::payment(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Bank",
            to: "Shyam Supplies",
            amount: 150_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(amount_for(&payment.voucher, "Bank", Side::Credit), 150_000);
    assert_eq!(
        amount_for(&payment.voucher, "Shyam Supplies", Side::Debit),
        150_000
    );

    let receipt = voucher::receipt(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Cash",
            to: "Bank",
            amount: 90_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(amount_for(&receipt.voucher, "Cash", Side::Credit), 90_000);
    assert_eq!(amount_for(&receipt.voucher, "Bank", Side::Debit), 90_000);
}

#[test]
fn unbalanced_voucher_is_rejected_and_nothing_is_written() {
    let f = fixture();
    let err = voucher::post_lines(
        &f.conn,
        &f.company,
        bookself_core::VoucherType::Journal,
        Some(FY_START),
        "",
        None,
        &[
            LineInput {
                ledger: "Cash",
                side: Side::Debit,
                amount: 100_000,
            },
            LineInput {
                ledger: "Capital",
                side: Side::Credit,
                amount: 90_000,
            },
        ],
    )
    .unwrap_err();

    assert!(matches!(err, BookselfError::Validation(_)));
    assert!(err.to_string().contains("does not balance"));

    let count: i64 = f
        .conn
        .query_row("SELECT COUNT(*) FROM voucher", [], |r| r.get(0))
        .unwrap();
    let lines: i64 = f
        .conn
        .query_row("SELECT COUNT(*) FROM voucher_entry", [], |r| r.get(0))
        .unwrap();
    assert_eq!((count, lines), (0, 0), "failed post must leave no rows");
}

#[test]
fn rejects_zero_and_negative_amounts() {
    let f = fixture();
    for amount in [0, -100] {
        let err = voucher::post_lines(
            &f.conn,
            &f.company,
            bookself_core::VoucherType::Journal,
            Some(FY_START),
            "",
            None,
            &[
                LineInput {
                    ledger: "Cash",
                    side: Side::Debit,
                    amount,
                },
                LineInput {
                    ledger: "Capital",
                    side: Side::Credit,
                    amount,
                },
            ],
        )
        .unwrap_err();
        assert!(err.to_string().contains("greater than zero"));
    }
}

#[test]
fn rejects_single_line_and_duplicate_sides() {
    let f = fixture();
    let single = voucher::post_lines(
        &f.conn,
        &f.company,
        bookself_core::VoucherType::Journal,
        Some(FY_START),
        "",
        None,
        &[LineInput {
            ledger: "Cash",
            side: Side::Debit,
            amount: 1_000,
        }],
    )
    .unwrap_err();
    assert!(single.to_string().contains("at least two lines"));

    let duplicate = voucher::post_lines(
        &f.conn,
        &f.company,
        bookself_core::VoucherType::Journal,
        Some(FY_START),
        "",
        None,
        &[
            LineInput {
                ledger: "Cash",
                side: Side::Debit,
                amount: 1_000,
            },
            LineInput {
                ledger: "Cash",
                side: Side::Debit,
                amount: 2_000,
            },
            LineInput {
                ledger: "Capital",
                side: Side::Credit,
                amount: 3_000,
            },
        ],
    )
    .unwrap_err();
    assert!(duplicate.to_string().contains("twice"));
}

#[test]
fn rejects_dates_outside_the_financial_year() {
    let f = fixture();
    let err = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            date: Some("1999-01-01"),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("outside the financial year"));

    // A date inside the year but after the start is fine.
    assert!(voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            date: Some(LATER),
            ..Default::default()
        },
    )
    .is_ok());
}

#[test]
fn unknown_ledger_is_an_error_for_strict_posters() {
    let f = fixture();
    let err = voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Ghost",
            credit: "Capital",
            amount: 1_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(err, BookselfError::NotFound(_)));
}

#[test]
fn voucher_numbers_increment_per_type() {
    let f = fixture();
    let first = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();
    let second = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 20_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();
    let payment = voucher::payment(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Bank",
            to: "Cash",
            amount: 5_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    assert_eq!(first.voucher.number, "SAL-0001");
    assert_eq!(second.voucher.number, "SAL-0002");
    assert_eq!(payment.voucher.number, "PMT-0001");
}

#[test]
fn duplicate_voucher_number_is_rejected() {
    let f = fixture();
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            date: Some(FY_START),
            number: Some("SAL-0001"),
            ..Default::default()
        },
    )
    .unwrap();

    let err = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            date: Some(FY_START),
            number: Some("SAL-0001"),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(err, BookselfError::Duplicate(_)), "got {err:?}");
}

#[test]
fn new_party_ledger_is_created_with_a_note() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Brand New Customer",
            taxable: 10_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    assert!(posted
        .notes
        .iter()
        .any(|n| n.contains("Brand New Customer")));
    let created = ledger::find(&f.conn, f.company.id, "Brand New Customer")
        .unwrap()
        .expect("ledger exists");
    assert_eq!(created.group_name, "Sundry Debtors");
}

#[test]
fn listing_and_filtering_vouchers() {
    let f = fixture();
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();
    voucher::payment(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Bank",
            to: "Cash",
            amount: 5_000,
            date: Some(LATER),
            ..Default::default()
        },
    )
    .unwrap();

    let all = voucher::list(&f.conn, f.company.id, &VoucherFilter::default()).unwrap();
    assert_eq!(all.len(), 2);

    let sales = voucher::list(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            kind: Some(bookself_core::VoucherType::Sale),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(sales.len(), 1);
    assert_eq!(sales[0].total(), 11_800);

    let later_only = voucher::list(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            date_from: Some(LATER),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(later_only.len(), 1);
}

#[test]
fn tax_rounding_and_odd_paisa_split() {
    // 18% of ₹3,333 = ₹599.94 -> 59,994 paise
    assert_eq!(
        voucher::tax_for(money::parse_amount("3333").unwrap(), 1800),
        59_994
    );
    // 18% of ₹1,000 = ₹180 exactly
    assert_eq!(voucher::tax_for(100_000, 1800), 18_000);
    // 12.5% handled as basis points
    assert_eq!(voucher::tax_for(100_000, 1250), 12_500);
    // Odd paisa goes to SGST, never lost
    assert_eq!(voucher::split_cgst_sgst(59_994), (29_997, 29_997));
    assert_eq!(voucher::split_cgst_sgst(101), (50, 51));
}

#[test]
fn seeded_demo_produces_seven_vouchers() {
    let f = fixture();
    seed_demo(&f);
    let all = voucher::list(&f.conn, f.company.id, &VoucherFilter::default()).unwrap();
    assert_eq!(all.len(), 7);
}

#[test]
fn entries_helper_reads_back_what_was_written() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();
    let rows = entries(&posted.voucher);
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows.iter()
            .map(|(_, side, _)| match side {
                Side::Debit => 1,
                Side::Credit => 0,
            })
            .sum::<i32>(),
        1
    );
}
