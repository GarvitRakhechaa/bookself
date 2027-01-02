//! The portal file against the purchase register: matched to the paisa, apart in
//! figures, or seen from one side only.

mod common;

use bookself_core::gst_recon::{parse_gstr2b, reconcile, ReconStatus};
use bookself_core::voucher::{purchase, PurchaseInput};
use common::fixture;

const SUPPLIER: &str = "08AAACS1234F1Z1";

/// April 2026 as the portal's file tells it: one invoice the books agree with to the
/// paisa, one whose figures have moved, one the books never saw, and a credit-note
/// section this sheet does not read yet.
const PORTAL_FILE: &str = r#"{
  "gstin": "08ABCDE1234F1Z5",
  "fp": "042026",
  "b2b": [
    {
      "ctin": "08AAACS1234F1Z1",
      "inv": [
        {
          "inum": "INV-1",
          "idt": "05-04-2026",
          "val": 1180.00,
          "itms": [
            {"itm_det": {"rt": 18, "txval": 1000.00, "igst": 0, "cgst": 90.00, "sgst": 90.00}}
          ]
        },
        {
          "inum": "INV-2",
          "idt": "10-04-2026",
          "val": 944.00,
          "itms": [
            {"itm_det": {"rt": 18, "txval": 800.00, "igst": 0, "cgst": 72.00, "sgst": 72.00}}
          ]
        },
        {
          "inum": "INV-9",
          "idt": "12-04-2026",
          "val": 590.00,
          "itms": [
            {"itm_det": {"rt": 18, "txval": 500.00, "igst": 90.00, "cgst": 0, "sgst": 0}}
          ]
        }
      ]
    }
  ],
  "cdn": [{"ctin": "08AAACS1234F1Z1", "inv": []}]
}"#;

fn buy(f: &common::Fixture, date: &str, taxable: i64) {
    purchase(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            supplier_gstin: Some(SUPPLIER),
            place_of_supply: Some("08"),
            taxable,
            gst_rate_bp: 1800,
            date: Some(date),
            ..PurchaseInput::default()
        },
    )
    .expect("purchase");
}

#[test]
fn the_month_reconciles_row_by_row() {
    let f = fixture();
    buy(&f, "2026-04-05", 100_000);
    buy(&f, "2026-04-10", 75_000);
    buy(&f, "2026-04-20", 20_000);

    let report = reconcile(&f.conn, &f.company, PORTAL_FILE).expect("reconciled");
    assert_eq!(report.period, "2026-04");
    assert_eq!(report.gstin, "08ABCDE1234F1Z5");
    assert_eq!(report.rows.len(), 4);

    let by_invoice = |number: &str| {
        report
            .rows
            .iter()
            .find(|row| row.portal_invoice.as_deref() == Some(number))
            .unwrap_or_else(|| panic!("a row for {number}"))
    };

    let matched = by_invoice("INV-1");
    assert_eq!(matched.status, ReconStatus::Matched);
    assert_eq!(matched.portal_taxable, 100_000);
    assert_eq!(matched.books_taxable, 100_000);
    assert_eq!(matched.diff_tax(), 0);

    let moved = by_invoice("INV-2");
    assert_eq!(moved.status, ReconStatus::AmountMismatch);
    assert_eq!(moved.portal_taxable, 80_000);
    assert_eq!(moved.books_taxable, 75_000);
    assert_eq!(moved.diff_taxable(), 5_000);
    assert_eq!(moved.diff_tax(), 900);

    assert_eq!(by_invoice("INV-9").status, ReconStatus::OnlyInPortal);

    let books_only = report
        .rows
        .iter()
        .find(|row| row.status == ReconStatus::OnlyInBooks)
        .expect("a books-only row");
    assert_eq!(books_only.books_taxable, 20_000);

    let summary = &report.summary;
    assert_eq!(summary.matched, 1);
    assert_eq!(summary.amount_mismatches, 1);
    assert_eq!(summary.only_in_portal, 1);
    assert_eq!(summary.only_in_books, 1);
    assert_eq!(summary.matched_books_tax, 18_000);
    // 20,000 taxable at 18% claimed in the books with no portal invoice behind it.
    assert_eq!(summary.at_risk_tax, 3_600);
    assert_eq!(summary.books_tax, 18_000 + 13_500 + 3_600);
    assert_eq!(summary.portal_tax, 18_000 + 14_400 + 9_000);

    assert!(
        report.notes.iter().any(|note| note.contains("cdn")),
        "the unread section is named: {:?}",
        report.notes
    );
}

#[test]
fn a_file_for_another_shop_and_other_junk_are_refused() {
    let f = fixture();
    let wrong_shop = PORTAL_FILE.replace("08ABCDE1234F1Z5", "29ABCDE1234F1Z5");
    assert!(reconcile(&f.conn, &f.company, &wrong_shop).is_err());
    assert!(reconcile(&f.conn, &f.company, "not json at all").is_err());
    assert!(reconcile(&f.conn, &f.company, r#"{"gstin": "08ABCDE1234F1Z5"}"#).is_err());
}

#[test]
fn the_file_reads_its_month_however_it_is_written() {
    let as_slashes = PORTAL_FILE.replace("\"042026\"", "\"04/2026\"");
    let file = parse_gstr2b(&as_slashes, None).expect("read");
    assert_eq!(file.period.month, 4);
    assert_eq!(file.period.year, 2026);
    assert_eq!(file.invoices.len(), 3);
    assert_eq!(file.invoices[0].date, "2026-04-05");
    assert_eq!(file.invoices[0].tax(), 18_000);
    assert_eq!(file.skipped_sections, ["cdn"]);
}
