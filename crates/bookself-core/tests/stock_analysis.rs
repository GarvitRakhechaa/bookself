//! The two stock sheets that read the shelf over time: how old it is, and what moved.
//!
//! What must hold:
//!
//! 1. Age is counted first in, first out: the goods that went out are the oldest ones, so
//!    what is left is as old as the latest arrivals that are still there.
//! 2. Nothing on the shelf is older than the day the books open -- the opening stock is the
//!    one part of it with no purchase date of its own.
//! 3. The bands hold quantities and add up to the shelf; the money on the row is the shelf's
//!    own moving-average value, the same figure the stock summary carries.
//! 4. Opening + in - out = closing, to the paisa, on every row of the movement sheet.
//! 5. A cancelled voucher is not a move: it is out of both sheets, as it is out of the books.

mod common;

use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::items::{self, NewItem};
use bookself_core::models::Item;
use bookself_core::reports;
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, PurchaseInput, SaleInput};
use common::{fixture, Fixture, FY_START, LATER};

const HUNDRED: i64 = 10_000;
const TWO_HUNDRED: i64 = 20_000;
const ONE_TWENTY: i64 = 12_000;
const ONE_TWENTY_FIVE: i64 = 12_500;

/// An item with an opening stock, so a test can start from a shelf that is not empty.
fn an_item(f: &Fixture, name: &str, opening_qty: i64, opening_rate: i64) -> Item {
    items::create(
        &f.conn,
        f.company.id,
        &NewItem {
            opening_qty,
            opening_rate,
            ..NewItem::new(name)
        },
    )
    .expect("item")
}

/// Goods arriving on a day, at a rate, in the shop's own unit.
fn buy(f: &Fixture, date: &str, item: &str, quantity: i64, rate: i64) -> i64 {
    let taxable = items::value_of(quantity, rate);
    voucher::purchase_with_items(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable,
            date: Some(date),
            ..PurchaseInput::default()
        },
        &[NewLine::new(item, quantity, rate)],
    )
    .expect("purchase")
    .voucher
    .id
}

/// Goods leaving on a day, at a rate.
fn sell(f: &Fixture, date: &str, item: &str, quantity: i64, rate: i64) -> i64 {
    let taxable = items::value_of(quantity, rate);
    voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable,
            date: Some(date),
            ..SaleInput::default()
        },
        &[NewLine::new(item, quantity, rate)],
    )
    .expect("sale")
    .voucher
    .id
}

fn ageing(f: &Fixture, as_on: &str) -> reports::StockAgeing {
    reports::stock_ageing(&f.conn, &f.company, Some(as_on)).expect("stock ageing")
}

fn movement(f: &Fixture, from: &str, to: &str) -> reports::MovementAnalysis {
    reports::movement_analysis(&f.conn, f.company.id, Some(from), Some(to)).expect("movement")
}

// ---------------------------------------------------------------------------
// stock ageing
// ---------------------------------------------------------------------------

#[test]
fn goods_bought_last_week_are_the_youngest_band() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-12-01", "Rice", 10_000, HUNDRED);

    let report = ageing(&f, LATER);
    let bands: Vec<&str> = report.buckets.iter().map(String::as_str).collect();
    assert_eq!(bands, vec!["0-30", "31-60", "61-90", "91-180", "180+"]);
    assert_eq!(report.rows.len(), 1);

    let rice = &report.rows[0];
    assert_eq!(rice.item, "Rice");
    assert_eq!(rice.unit, "pcs");
    assert_eq!(rice.qty, 10_000);
    assert_eq!(rice.value, 100_000, "ten at a hundred rupees");
    assert_eq!(rice.buckets, vec![10_000, 0, 0, 0, 0]);
    assert_eq!(rice.oldest_days, 14, "December 1 to December 15");
    assert_eq!(report.total_qty, 10_000);
    assert_eq!(report.total_value, 100_000);
    assert_eq!(report.short_items, 0);
}

#[test]
fn the_shelf_is_aged_first_in_first_out() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-05-01", "Rice", 10_000, HUNDRED);
    buy(&f, "2026-10-01", "Rice", 10_000, TWO_HUNDRED);
    // Ten of the twenty leave: they are the May ones, because goods go out in.
    sell(&f, "2026-11-01", "Rice", 10_000, ONE_TWENTY_FIVE);

    let report = ageing(&f, LATER);
    let rice = &report.rows[0];
    assert_eq!(rice.qty, 10_000);
    assert_eq!(
        rice.buckets,
        vec![0, 0, 10_000, 0, 0],
        "what is left is the October buy, 75 days old"
    );
    assert_eq!(rice.oldest_days, 75);
    // The quantity has an age; the money is the shelf's own moving average, which is the
    // figure the stock summary carries and the one the books are kept in.
    assert_eq!(
        rice.value, 150_000,
        "twenty at an average, ten taken back out"
    );
}

#[test]
fn a_part_sale_leaves_the_age_of_what_stayed() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-05-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-06-01", "Rice", 4_000, ONE_TWENTY);

    let report = ageing(&f, LATER);
    let rice = &report.rows[0];
    assert_eq!(rice.qty, 6_000);
    assert_eq!(
        rice.buckets,
        vec![0, 0, 0, 0, 6_000],
        "all of it is from May"
    );
    assert_eq!(rice.oldest_days, 228, "May 1 to December 15");
    assert_eq!(rice.value, 60_000, "six of the ten left at the average");
}

#[test]
fn the_opening_stock_is_as_old_as_the_books() {
    let f = fixture();
    an_item(&f, "Rice", 5_000, HUNDRED);

    let report = ageing(&f, LATER);
    assert_eq!(report.books_open, FY_START);
    let rice = &report.rows[0];
    assert_eq!(rice.qty, 5_000);
    assert_eq!(
        rice.buckets,
        vec![0, 0, 0, 0, 5_000],
        "opening stock carries no purchase date: it is as old as the books"
    );
    assert_eq!(rice.oldest_days, 258);
}

#[test]
fn a_short_item_is_counted_and_not_aged() {
    let f = fixture();
    an_item(&f, "Rice", 2_000, HUNDRED);
    sell(&f, FY_START, "Rice", 5_000, ONE_TWENTY);

    let report = ageing(&f, LATER);
    assert!(report.is_empty(), "nothing is on the shelf to age");
    assert_eq!(report.short_items, 1);
    assert_eq!(report.total_qty, 0);
    assert_eq!(report.total_value, 0);

    // And the sheet still draws, with its header and its total.
    let csv = export::stock_ageing_csv(&report);
    assert_eq!(csv.lines().count(), 2);
    assert!(
        csv.starts_with("Item,Unit,Qty,Value,Oldest days,0-30,31-60"),
        "{csv}"
    );
}

#[test]
fn the_bands_add_up_to_the_shelf_and_the_value_is_the_summarys() {
    let f = fixture();
    an_item(&f, "Rice", 3_000, HUNDRED);
    an_item(&f, "Sugar", 0, 0);
    buy(&f, "2026-05-02", "Sugar", 8_000, TWO_HUNDRED);
    buy(&f, "2026-11-20", "Sugar", 2_000, TWO_HUNDRED);
    sell(&f, "2026-12-01", "Sugar", 3_000, ONE_TWENTY_FIVE);
    sell(&f, "2026-12-02", "Rice", 1_000, ONE_TWENTY);

    let report = ageing(&f, LATER);
    assert_eq!(report.rows.len(), 2);

    let mut shelf = 0;
    for row in &report.rows {
        let bands: i64 = row.buckets.iter().sum();
        assert_eq!(bands, row.qty, "{} does not add up", row.item);
        shelf += row.qty;
    }
    assert_eq!(report.total_qty, shelf);
    assert_eq!(report.total_qty, report.totals.iter().sum::<i64>());

    // The money on this sheet is the money on the stock summary: one valuation rule, not two.
    let summary = reports::stock_summary(&f.conn, f.company.id, true).expect("summary");
    assert_eq!(report.total_value, summary.total_value);
    // Rice: three at a hundred, one sold, two left at the average = 200.00.
    // Sugar: eight and two at two hundred, three sold at the average, seven left = 1400.00.
    assert_eq!(report.total_value, 20_000 + 140_000);
}

#[test]
fn a_cancelled_bill_is_not_on_the_shelf() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-05-01", "Rice", 10_000, HUNDRED);
    let sold = sell(&f, "2026-11-01", "Rice", 4_000, ONE_TWENTY);
    voucher::cancel(&f.conn, sold, "wrong rate").expect("cancel");

    let report = ageing(&f, LATER);
    let rice = &report.rows[0];
    assert_eq!(rice.qty, 10_000, "the sale was taken back");
    assert_eq!(rice.value, 100_000);
    assert_eq!(rice.buckets, vec![0, 0, 0, 0, 10_000]);

    let sheet = movement(&f, FY_START, LATER);
    assert_eq!(sheet.rows[0].out_qty, 0, "a cancelled bill moved nothing");
    assert_eq!(sheet.rows[0].in_qty, 10_000);
}

#[test]
fn the_ageing_sheet_is_a_report_like_any_other() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-05-01", "Rice", 10_000, HUNDRED);

    let request = ReportRequest {
        kind: ReportKind::StockAgeing,
        date_to: Some(LATER),
        ..Default::default()
    };
    let report: Report = export::build(&f.conn, &f.company, &request).expect("the report");
    assert_eq!(report.kind(), "stock_ageing");

    let csv = report.to_csv();
    assert!(
        csv.starts_with("Item,Unit,Qty,Value,Oldest days,0-30,31-60,61-90,91-180,180+"),
        "got: {csv}"
    );
    assert!(
        csv.contains("Rice,pcs,10,1000.00,228,0,0,0,0,10"),
        "got: {csv}"
    );
    assert!(csv.contains("Total,,10,1000.00,,0,0,0,0,10"), "got: {csv}");

    let json = report.to_json().expect("the json");
    assert!(json.contains("\"kind\": \"stock_ageing\""), "got: {json}");
    assert!(json.contains("\"oldest_days\": 228"), "got: {json}");
    assert!(json.contains("100000"), "paise, not rupees: {json}");

    // Reading a sheet writes nothing: the stock is where it was.
    let after = ageing(&f, LATER);
    assert_eq!(after.total_qty, 10_000);
}

// ---------------------------------------------------------------------------
// movement analysis
// ---------------------------------------------------------------------------

#[test]
fn opening_and_the_moves_add_up_to_the_closing() {
    let f = fixture();
    an_item(&f, "Rice", 5_000, HUNDRED);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-11-01", "Rice", 4_000, ONE_TWENTY);

    let sheet = movement(&f, FY_START, LATER);
    assert_eq!(sheet.rows.len(), 1);
    let rice = &sheet.rows[0];
    assert_eq!(rice.opening_qty, 5_000);
    assert_eq!(rice.opening_value, 50_000);
    assert_eq!(rice.in_qty, 10_000);
    assert_eq!(rice.in_value, 100_000);
    assert_eq!(rice.out_qty, 4_000);
    assert_eq!(
        rice.out_value, 40_000,
        "four of the fifteen, at the average"
    );
    assert_eq!(rice.closing_qty, 11_000);
    assert_eq!(rice.closing_value, 110_000);

    assert_eq!(
        rice.opening_value + rice.in_value - rice.out_value,
        rice.closing_value,
        "the sheet adds up by hand"
    );
    assert_eq!(
        rice.opening_qty + rice.in_qty - rice.out_qty,
        rice.closing_qty
    );
    // Four of the fifteen the shop had went out: 2666.67 basis points, rounded half up.
    assert_eq!(rice.moved_bp, 2_667);
    assert_eq!(sheet.total_closing_value, 110_000);
    assert_eq!(sheet.total_in_value, 100_000);
    assert_eq!(sheet.total_out_value, 40_000);
}

#[test]
fn the_window_leaves_the_moves_before_it_in_the_opening() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-05-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-11-01", "Rice", 2_000, ONE_TWENTY);

    let sheet = movement(&f, "2026-10-01", LATER);
    let rice = &sheet.rows[0];
    assert_eq!(rice.opening_qty, 10_000, "the May buy is the opening line");
    assert_eq!(rice.opening_value, 100_000);
    assert_eq!(rice.in_qty, 0);
    assert_eq!(rice.out_qty, 2_000);
    assert_eq!(rice.out_value, 20_000);
    assert_eq!(rice.closing_qty, 8_000);
    assert_eq!(rice.closing_value, 80_000);
    assert_eq!(rice.moved_bp, 2_000, "two of the ten");
}

#[test]
fn what_did_not_move_is_counted() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    an_item(&f, "apple", 0, 0);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);

    let sheet = movement(&f, FY_START, LATER);
    assert_eq!(sheet.rows.len(), 2, "every item is on the sheet");
    assert_eq!(sheet.idle_items, 1, "the apple did not move");

    let apple = sheet
        .rows
        .iter()
        .find(|row| row.item == "apple")
        .expect("apple");
    assert!(apple.is_idle());
    assert_eq!(apple.moved_bp, 0, "nothing was there to move");
    assert_eq!(apple.closing_qty, 0);
}

#[test]
fn a_shelf_that_was_never_there_moved_nothing() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    // Sold before it was bought: the shelf is short, and a share of nothing is not a figure.
    sell(&f, "2026-10-01", "Rice", 5_000, ONE_TWENTY);

    let sheet = movement(&f, FY_START, LATER);
    let rice = &sheet.rows[0];
    assert_eq!(rice.out_qty, 5_000);
    assert_eq!(rice.out_value, 0, "nothing was on the shelf to take off");
    assert_eq!(rice.closing_qty, -5_000);
    assert_eq!(rice.moved_bp, 0);
}

#[test]
fn the_movement_sheet_is_a_report_like_any_other() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-11-01", "Rice", 5_000, ONE_TWENTY);

    let request = ReportRequest {
        kind: ReportKind::MovementAnalysis,
        date_from: Some(FY_START),
        date_to: Some(LATER),
        ..Default::default()
    };
    let report: Report = export::build(&f.conn, &f.company, &request).expect("the report");
    assert_eq!(report.kind(), "movement_analysis");

    let csv = report.to_csv();
    assert!(
        csv.starts_with(
            "Item,Unit,Opening qty,Opening value,In qty,In value,Out qty,Out value,Closing qty,Closing value,Moved %"
        ),
        "got: {csv}"
    );
    assert!(
        csv.contains("Rice,pcs,0,0.00,10,1000.00,5,500.00,5,500.00,50"),
        "got: {csv}"
    );
    assert!(
        csv.contains("Total,,,0.00,,1000.00,,500.00,,500.00,"),
        "got: {csv}"
    );

    let json = report.to_json().expect("the json");
    assert!(
        json.contains("\"kind\": \"movement_analysis\""),
        "got: {json}"
    );
    assert!(json.contains("\"moved_bp\": 5000"), "got: {json}");
    assert!(
        json.contains("\"period_end\": \"2026-12-15\""),
        "got: {json}"
    );
}

#[test]
fn an_empty_shop_still_draws_both_sheets() {
    let f = fixture();

    let age = ageing(&f, LATER);
    assert!(age.is_empty());
    assert_eq!(age.total_value, 0);

    let sheet = movement(&f, FY_START, LATER);
    assert!(sheet.is_empty());
    assert_eq!(sheet.idle_items, 0);
    assert_eq!(sheet.total_closing_value, 0);

    // And a voucher of another kind is not an item line anywhere.
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            date: Some(FY_START),
            ..SaleInput::default()
        },
    )
    .expect("sale");
    assert!(
        ageing(&f, LATER).is_empty(),
        "a lump-sum bill has no goods on it"
    );
    assert!(movement(&f, FY_START, LATER).is_empty());
}
