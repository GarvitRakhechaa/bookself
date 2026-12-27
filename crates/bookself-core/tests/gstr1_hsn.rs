//! Table 12 of GSTR-1: what left the shop, code by code.
//!
//! The table is built from the item lines, so a month where nothing was itemised has no
//! table at all -- and a month where *some* bills were itemised says so, with the figure
//! it could not cover. Every test here checks one of those two sentences.

mod common;

use bookself_core::gstr1::{self, Period};
use bookself_core::hsn;
use bookself_core::items::{self, NewItem};
use bookself_core::models::Item;
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, PurchaseInput, SaleInput};
use common::{fixture, Fixture, FY_START};

const APRIL: &str = "2026-04-10";
const LATER_IN_APRIL: &str = "2026-04-20";

fn an_item(f: &Fixture, name: &str, code: Option<&str>, unit: &str, rate_bp: i64) -> Item {
    items::create(
        &f.conn,
        f.company.id,
        &NewItem {
            unit,
            hsn: code,
            gst_rate_bp: rate_bp,
            ..NewItem::new(name)
        },
    )
    .expect("item")
}

fn sale(f: &Fixture, date: &str, taxable: i64, rate_bp: i64, line: NewLine<'_>) {
    voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable,
            gst_rate_bp: rate_bp,
            date: Some(date),
            ..SaleInput::default()
        },
        &[line],
    )
    .expect("sale");
}

fn a_bill_nobody_itemised(f: &Fixture, date: &str, taxable: i64) {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable,
            date: Some(date),
            ..SaleInput::default()
        },
    )
    .expect("lump-sum sale");
}

fn april() -> Period {
    Period::new(2026, 4).expect("month")
}

#[test]
fn a_month_of_itemised_sales_fills_table_12() {
    let f = fixture();
    an_item(&f, "Basmati Rice", Some("10063010"), "kg", 1800);
    // 2.5 kg at 60 rupees is 150 rupees taxable, 18% on top: 13.50 CGST and 13.50 SGST.
    sale(
        &f,
        APRIL,
        15_000,
        1800,
        NewLine::new("Basmati Rice", 2_500, 6_000),
    );

    let table = hsn::summary(&f.conn, &f.company, &april()).expect("table 12");
    assert_eq!(table.rows.len(), 1);
    let row = &table.rows[0];
    assert_eq!(row.hsn, "10063010");
    assert_eq!(row.uqc, "KGS");
    assert_eq!(row.quantity, 2_500);
    assert_eq!(row.rate_bp, 1800);
    assert_eq!(row.taxable, 15_000);
    assert_eq!(row.cgst, 1_350);
    assert_eq!(row.sgst, 1_350);
    assert_eq!(row.igst, 0);
    assert!(!row.is_unfiled());
    assert!(table.notes.is_empty(), "{:?}", table.notes);
}

#[test]
fn the_same_code_in_a_second_bill_joins_the_first_row() {
    let f = fixture();
    an_item(&f, "Basmati Rice", Some("10063010"), "kg", 1800);
    sale(
        &f,
        APRIL,
        15_000,
        1800,
        NewLine::new("Basmati Rice", 2_500, 6_000),
    );
    sale(
        &f,
        LATER_IN_APRIL,
        9_000,
        1800,
        NewLine::new("Basmati Rice", 1_500, 6_000),
    );

    let table = hsn::summary(&f.conn, &f.company, &april()).expect("table 12");
    assert_eq!(table.rows.len(), 1);
    assert_eq!(table.rows[0].quantity, 4_000);
    assert_eq!(table.rows[0].taxable, 24_000);
    assert_eq!(table.taxable(), 24_000);
    assert_eq!(table.tax(), 4_320);
}

#[test]
fn the_same_code_at_a_second_rate_is_a_second_row() {
    let f = fixture();
    an_item(&f, "Basmati Rice", Some("10063010"), "kg", 1800);
    sale(
        &f,
        APRIL,
        15_000,
        1800,
        NewLine::new("Basmati Rice", 2_500, 6_000),
    );
    // The invoice, not the master, decides the rate a row is filed under: 5% here.
    sale(
        &f,
        LATER_IN_APRIL,
        6_000,
        500,
        NewLine::new("Basmati Rice", 1_000, 6_000),
    );

    let table = hsn::summary(&f.conn, &f.company, &april()).expect("table 12");
    assert_eq!(table.rows.len(), 2);
    let rates: Vec<i64> = table.rows.iter().map(|row| row.rate_bp).collect();
    assert_eq!(rates, vec![500, 1800]);
    // 30 rupees at 5% is 1.50: the paisa split keeps them together.
    let five = table
        .rows
        .iter()
        .find(|row| row.rate_bp == 500)
        .expect("5% row");
    assert_eq!(five.taxable, 6_000);
    assert_eq!(five.cgst + five.sgst, 300);
}

#[test]
fn a_credit_note_takes_the_goods_back_out_of_the_table() {
    let f = fixture();
    an_item(&f, "Basmati Rice", Some("10063010"), "kg", 1800);
    sale(
        &f,
        APRIL,
        15_000,
        1800,
        NewLine::new("Basmati Rice", 2_500, 6_000),
    );
    voucher::credit_note_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 6_000,
            date: Some(LATER_IN_APRIL),
            ..SaleInput::default()
        },
        &[NewLine::new("Basmati Rice", 1_000, 6_000)],
    )
    .expect("credit note");

    let table = hsn::summary(&f.conn, &f.company, &april()).expect("table 12");
    assert_eq!(table.rows.len(), 1);
    assert_eq!(table.rows[0].quantity, 1_500);
    assert_eq!(table.rows[0].taxable, 9_000);
    assert_eq!(table.taxable(), 9_000);
    assert_eq!(table.tax(), 1_620);
}

#[test]
fn a_purchase_never_reaches_table_12() {
    let f = fixture();
    an_item(&f, "Basmati Rice", Some("10063010"), "kg", 1800);
    voucher::purchase_with_items(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable: 15_000,
            date: Some(APRIL),
            ..PurchaseInput::default()
        },
        &[NewLine::new("Basmati Rice", 2_500, 6_000)],
    )
    .expect("purchase");

    let table = hsn::summary(&f.conn, &f.company, &april()).expect("table 12");
    assert!(table.is_empty(), "Table 12 is outward only");
}

#[test]
fn a_unit_reads_the_way_the_portal_reads_it() {
    assert_eq!(hsn::uqc_for("kg"), "KGS");
    assert_eq!(hsn::uqc_for(" Kg "), "KGS");
    assert_eq!(hsn::uqc_for("pcs"), "PCS");
    assert_eq!(hsn::uqc_for("Box"), "BOX");
    assert_eq!(hsn::uqc_for("dozen"), "DOZ");
    assert_eq!(hsn::uqc_for("bora"), "BAG");
    assert_eq!(hsn::uqc_for("litre"), "LTR");
    // A unit the list has never seen is "other", never a plausible wrong code.
    assert_eq!(hsn::uqc_for("widgets"), "OTH");
    assert_eq!(hsn::uqc_for(""), "OTH");
}

#[test]
fn a_bill_with_no_item_lines_is_named_in_the_note() {
    let f = fixture();
    an_item(&f, "Basmati Rice", Some("10063010"), "kg", 1800);
    sale(
        &f,
        APRIL,
        15_000,
        1800,
        NewLine::new("Basmati Rice", 2_500, 6_000),
    );
    a_bill_nobody_itemised(&f, LATER_IN_APRIL, 50_000);

    let table = hsn::summary(&f.conn, &f.company, &april()).expect("table 12");
    assert_eq!(table.taxable(), 15_000);
    assert_eq!(table.notes.len(), 1);
    assert!(
        table.notes[0].contains("carry no item lines"),
        "{:?}",
        table.notes
    );
    // 50,000 paise is 500 rupees, and the note names the figure it could not cover.
    assert!(table.notes[0].contains("500.00"), "{:?}", table.notes);
}

#[test]
fn an_item_with_no_code_still_shows_up_and_is_flagged() {
    let f = fixture();
    an_item(&f, "Loose Urad Dal", None, "kg", 500);
    sale(
        &f,
        APRIL,
        6_000,
        500,
        NewLine::new("Loose Urad Dal", 1_000, 6_000),
    );

    let table = hsn::summary(&f.conn, &f.company, &april()).expect("table 12");
    assert_eq!(table.rows.len(), 1);
    assert!(table.rows[0].is_unfiled());
    assert_eq!(table.rows[0].quantity, 1_000);
    assert_eq!(table.notes.len(), 1);
    assert!(
        table.notes[0].contains("Loose Urad Dal"),
        "{:?}",
        table.notes
    );
}

#[test]
fn the_return_carries_table_12_in_the_file() {
    let f = fixture();
    an_item(&f, "Basmati Rice", Some("10063010"), "kg", 1800);
    sale(
        &f,
        APRIL,
        15_000,
        1800,
        NewLine::new("Basmati Rice", 2_500, 6_000),
    );

    let return_ = gstr1::build(&f.conn, &f.company, &april()).expect("gstr1");
    let json = return_.to_json();
    assert!(json.contains("\"hsn\": {\"data\": ["), "{json}");
    assert!(json.contains("\"hsn_sc\": \"10063010\""), "{json}");
    assert!(json.contains("\"uqc\": \"KGS\""), "{json}");
    assert!(json.contains("\"qty\": 2.500"), "{json}");
    // Every bill was itemised, so Table 12 covers the month and no gap note is written.
    assert!(
        !return_.notes.iter().any(|note| note.contains("Table 12")),
        "{:?}",
        return_.notes
    );
    let csv = return_.to_csv();
    assert!(
        csv.contains("12,10063010,Basmati Rice,KGS,18,150.00"),
        "{csv}"
    );
}

#[test]
fn a_month_nobody_itemised_has_no_table_12() {
    let f = fixture();
    a_bill_nobody_itemised(&f, FY_START, 50_000);

    let table = hsn::summary(&f.conn, &f.company, &april()).expect("table 12");
    assert!(table.is_empty());
    assert_eq!(table.to_json(), "{}");

    let return_ = gstr1::build(&f.conn, &f.company, &april()).expect("gstr1");
    assert!(
        return_.to_json().contains("\"hsn\": {},"),
        "{}",
        return_.to_json()
    );
    assert!(!return_.to_csv().contains("\n12,"));
    assert!(
        return_
            .notes
            .iter()
            .any(|note| note.contains("no item lines")),
        "{:?}",
        return_.notes
    );
}
