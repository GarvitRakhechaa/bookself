//! Ratios: six numbers read off the profit and loss account and the balance sheet.
//!
//! The point of a ratio is that somebody can check it by hand, so every test here
//! recomputes the number from the vouchers it came from instead of trusting the engine.

mod common;

use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::reports::{self, RatioKey, RatioUnit};
use bookself_core::voucher::{self, PurchaseInput, SaleInput};
use common::{fixture, FY_START};

/// One sale of 1,000 + 18% and one purchase of 400 + 18%, both inside Rajasthan.
fn traded() -> common::Fixture {
    let f = fixture();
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
    voucher::purchase(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable: 40_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("purchase");
    f
}

fn value_of(ratios: &reports::Ratios, key: RatioKey) -> Option<i64> {
    ratios
        .items
        .iter()
        .find(|item| item.key == key)
        .and_then(|item| item.value)
}

#[test]
fn a_simple_trade_has_six_ratios_that_add_up_by_hand() {
    let f = traded();
    let ratios =
        reports::ratios(&f.conn, &f.company, Some(FY_START), Some(FY_START)).expect("ratios");

    assert_eq!(ratios.period_start, FY_START);
    assert_eq!(ratios.period_end, FY_START);
    assert_eq!(ratios.items.len(), 6);

    // (1,000 - 400) / 1,000 = 60.00%
    assert_eq!(value_of(&ratios, RatioKey::GrossMargin), Some(6_000));
    // 600 profit on 1,000 of sales = 60.00%
    assert_eq!(value_of(&ratios, RatioKey::NetMargin), Some(6_000));
    // 1,180 of debtors and 10,800 of GST less 720 of input credit = 580 of current
    // liabilities, so 1,180 / 580 = 2.03
    assert_eq!(value_of(&ratios, RatioKey::CurrentRatio), Some(203));
    // Nothing in stock, so the quick ratio is the current ratio.
    assert_eq!(value_of(&ratios, RatioKey::QuickRatio), Some(203));
    // 1,180 / 1,000 * 365 = 430.7 days
    assert_eq!(value_of(&ratios, RatioKey::DebtorDays), Some(431));
    // 472 / 400 * 365 = 430.7 days
    assert_eq!(value_of(&ratios, RatioKey::CreditorDays), Some(431));

    for item in &ratios.items {
        assert_eq!(item.unit, item.key.unit());
    }
}

#[test]
fn a_ratio_with_no_divisor_is_blank_not_zero() {
    let f = fixture();
    let ratios =
        reports::ratios(&f.conn, &f.company, Some(FY_START), Some(FY_START)).expect("ratios");

    // Nothing has been posted: no sales, no purchases, no working capital.
    for item in &ratios.items {
        assert_eq!(item.value, None, "{} should have no value", item.key.name());
    }
}

#[test]
fn a_purchase_on_its_own_leaves_the_margins_blank() {
    let f = fixture();
    voucher::purchase(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable: 40_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("purchase");

    let ratios =
        reports::ratios(&f.conn, &f.company, Some(FY_START), Some(FY_START)).expect("ratios");
    // No sales means no margin and no debtor days, but the supplier still has 431 days.
    assert_eq!(value_of(&ratios, RatioKey::GrossMargin), None);
    assert_eq!(value_of(&ratios, RatioKey::NetMargin), None);
    assert_eq!(value_of(&ratios, RatioKey::DebtorDays), None);
    assert_eq!(value_of(&ratios, RatioKey::CreditorDays), Some(431));
}

#[test]
fn every_ratio_key_has_a_name_a_label_and_a_unit() {
    let mut names = Vec::new();
    for key in RatioKey::ALL {
        assert!(!key.name().is_empty());
        assert!(!key.label().is_empty());
        assert!(!names.contains(&key.name()), "two ratios share a name");
        names.push(key.name());
        assert!(matches!(
            key.unit(),
            RatioUnit::Percent | RatioUnit::Times | RatioUnit::Days
        ));
    }
    assert_eq!(names.len(), RatioKey::ALL.len());
}

#[test]
fn the_ratios_export_like_every_other_report() {
    let f = traded();
    let request = ReportRequest {
        kind: ReportKind::Ratios,
        date_from: Some(FY_START),
        date_to: Some(FY_START),
        ledger: None,
        item: None,
        group: None,
        portal_json: None,
    };
    let report = export::build(&f.conn, &f.company, &request).expect("build");
    match &report {
        Report::Ratios(ratios) => assert_eq!(ratios.items.len(), 6),
        other => panic!("expected ratios, got {}", other.kind()),
    }
    assert_eq!(report.kind(), "ratios");

    let csv = report.to_csv();
    assert!(csv.starts_with("Ratio,Value,Unit,Numerator,Denominator\r\n"));
    assert!(csv.contains("Gross margin,60.00,%"));
    assert!(csv.contains("Current ratio,2.03,x"));
    assert!(csv.contains("Debtor days,431,days"));

    let json = report.to_json().expect("json");
    assert!(json.contains("\"kind\": \"ratios\""));
    assert!(json.contains("\"gross_margin\""));
}
