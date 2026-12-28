//! GST behaviour: rates, place of supply, warnings when state codes are missing.

mod common;

use bookself_core::models::Side;
use bookself_core::voucher::{self, SaleInput};
use common::{fixture, fixture_without_state, FY_START};

fn credit_for(v: &bookself_core::models::Voucher, ledger: &str) -> i64 {
    v.entries
        .iter()
        .find(|e| e.ledger_name == ledger && e.side == Side::Credit)
        .map(|e| e.amount)
        .unwrap_or(0)
}

fn debit_for(v: &bookself_core::models::Voucher, ledger: &str) -> i64 {
    v.entries
        .iter()
        .find(|e| e.ledger_name == ledger && e.side == Side::Debit)
        .map(|e| e.amount)
        .unwrap_or(0)
}

#[test]
fn a_rate_this_app_does_not_post_at_is_refused() {
    let f = fixture();

    // A rate the item master would refuse is refused here too: 17% posts fine and files
    // as a return the portal will not take.
    let odd = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1700,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect_err("17% is not a slab");
    assert!(odd.to_string().contains("not a GST rate"), "{odd}");

    // A negative rate is the quiet one: `tax_for` reads it as "no tax", so before this
    // check a typo posted a bill with no GST lines at all.
    let negative = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: -1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect_err("-18% is not a slab");
    assert!(
        negative.to_string().contains("not a GST rate"),
        "{negative}"
    );

    // Nothing was written by either refusal, and the two slabs the bill form could not
    // say before -- 0.25% and 3% -- still post.
    assert_eq!(voucher::count(&f.conn, f.company.id).unwrap(), 0);
    for slab in [25_i64, 300] {
        let posted = voucher::sale(
            &f.conn,
            &f.company,
            &SaleInput {
                party: "Ram Traders",
                taxable: 100_000,
                gst_rate_bp: slab,
                date: Some(FY_START),
                ..Default::default()
            },
        )
        .unwrap_or_else(|error| panic!("{slab} bp should post: {error}"));
        let tax = voucher::tax_for(100_000, slab);
        assert!(tax > 0, "{slab} bp must charge something");
        assert_eq!(debit_for(&posted.voucher, "Ram Traders"), 100_000 + tax);
    }
}

#[test]
fn five_percent_rate_is_supported() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 500,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    // 5% of ₹1,000 = ₹50 => 2,500 + 2,500 paise
    assert_eq!(credit_for(&posted.voucher, "CGST Output"), 2_500);
    assert_eq!(credit_for(&posted.voucher, "SGST Output"), 2_500);
    assert_eq!(debit_for(&posted.voucher, "Ram Traders"), 105_000);
}

#[test]
fn twenty_eight_percent_rate_is_supported() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 1_000_000,
            gst_rate_bp: 2800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    // 28% of ₹10,000 = ₹2,800 => 1,400 CGST + 1,400 SGST
    assert_eq!(credit_for(&posted.voucher, "CGST Output"), 140_000);
    assert_eq!(credit_for(&posted.voucher, "SGST Output"), 140_000);
}

#[test]
fn odd_paisa_lands_in_sgst_not_lost() {
    let f = fixture();
    // ₹3,333 @ 18% = ₹599.94 = 59,994 paise total tax
    let posted = voucher::sale(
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
    .unwrap();

    let cgst = credit_for(&posted.voucher, "CGST Output");
    let sgst = credit_for(&posted.voucher, "SGST Output");
    assert_eq!(cgst + sgst, 59_994, "total tax must be exactly preserved");
    assert_eq!(cgst, 29_997);
    assert_eq!(sgst, 29_997);
    assert_eq!(posted.voucher.total(), 333_300 + 59_994);
}

#[test]
fn inter_state_uses_igst_when_place_of_supply_differs() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Mumbai Buyer",
            taxable: 500_000,
            gst_rate_bp: 1800,
            place_of_supply: Some("27"), // Maharashtra
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    assert_eq!(credit_for(&posted.voucher, "IGST Output"), 90_000);
    assert_eq!(credit_for(&posted.voucher, "CGST Output"), 0);
    assert!(posted.notes.iter().all(|n| !n.contains("assuming")));
}

#[test]
fn missing_state_code_emits_a_note_and_assumes_intra_state() {
    let f = fixture_without_state();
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
    .unwrap();

    assert!(
        posted
            .notes
            .iter()
            .any(|n| n.contains("assuming an intra-state")),
        "notes: {:?}",
        posted.notes
    );
    assert_eq!(credit_for(&posted.voucher, "CGST Output"), 9_000);
}

#[test]
fn gst_rate_zero_means_no_tax_lines_at_all() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 0,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    let tax_ledgers = posted
        .voucher
        .entries
        .iter()
        .filter(|e| e.ledger_name.contains("Input") || e.ledger_name.contains("Output"))
        .count();
    assert_eq!(tax_ledgers, 0);
}
