//! The two sheets that read the goods, not the shelf: what they earned, and what went out
//! before it was billed.
//!
//! What must hold:
//!
//! 1. The cost of a sale is what the goods cost the shop when they left the shelf -- the
//!    moving average the books are kept at -- and not the price they sold for.
//! 2. A credit note takes the sale and the margin back with the goods.
//! 3. The cost column here and the out value on the movement sheet are the same figure.
//! 4. A challan nobody has billed is goods out with no bill against it; a challan a bill has
//!    taken over is on both sides and leaves no difference.
//! 5. A cancelled paper sent nothing and billed nothing.

mod common;

use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::items::{self, NewItem};
use bookself_core::models::{Item, VoucherType};
use bookself_core::reports;
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, DocumentInput, Posted, PurchaseInput, SaleInput};
use common::{fixture, Fixture, FY_START, LATER};

const HUNDRED: i64 = 10_000;
const EIGHTY: i64 = 8_000;
const ONE_TWENTY_FIVE: i64 = 12_500;
const TWO_HUNDRED: i64 = 20_000;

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

/// Goods arriving on a day, at a rate.
fn buy(f: &Fixture, date: &str, item: &str, quantity: i64, rate: i64) -> Posted {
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
}

/// Goods sold on a day, at a rate.
fn sell(f: &Fixture, date: &str, item: &str, quantity: i64, rate: i64) -> Posted {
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
}

/// Goods coming back on a credit note.
fn note(f: &Fixture, date: &str, item: &str, quantity: i64, rate: i64) -> Posted {
    let taxable = items::value_of(quantity, rate);
    voucher::credit_note_with_items(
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
    .expect("credit note")
}

/// Goods leaving on a delivery challan, before any bill.
fn challan(f: &Fixture, date: &str, item: &str, quantity: i64, rate: i64) -> Posted {
    voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(date),
            ..DocumentInput::default()
        },
        &[NewLine::new(item, quantity, rate)],
    )
    .expect("challan")
}

fn profit(f: &Fixture, from: &str, to: &str) -> reports::ItemProfitability {
    reports::item_profitability(&f.conn, f.company.id, Some(from), Some(to)).expect("profit")
}

fn billed(f: &Fixture, from: &str, to: &str) -> reports::ActualVsBilled {
    reports::actual_vs_billed(&f.conn, f.company.id, Some(from), Some(to)).expect("billed")
}

// ---------------------------------------------------------------------------
// item profitability
// ---------------------------------------------------------------------------

#[test]
fn a_sale_at_a_profit_shows_the_margin() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-11-01", "Rice", 4_000, ONE_TWENTY_FIVE);

    let sheet = profit(&f, FY_START, LATER);
    assert_eq!(sheet.rows.len(), 1);
    let rice = &sheet.rows[0];
    assert_eq!(rice.item, "Rice");
    assert_eq!(rice.unit, "pcs");
    assert_eq!(rice.qty, 4_000);
    assert_eq!(rice.sale_value, 50_000, "four at a hundred and twenty five");
    assert_eq!(rice.cost_value, 40_000, "four at the hundred they cost");
    assert_eq!(rice.margin, 10_000);
    assert_eq!(rice.margin_bp, 2_000, "a fifth of the price");
    assert!(!rice.is_loss());

    assert_eq!(sheet.total_sale_value, 50_000);
    assert_eq!(sheet.total_cost_value, 40_000);
    assert_eq!(sheet.total_margin, 10_000);
    assert_eq!(sheet.total_margin_bp, 2_000);
    assert_eq!(sheet.below_cost, 0);
}

#[test]
fn a_sale_below_cost_is_counted_and_says_so() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-11-01", "Rice", 5_000, EIGHTY);

    let sheet = profit(&f, FY_START, LATER);
    let rice = &sheet.rows[0];
    assert_eq!(rice.sale_value, 40_000);
    assert_eq!(rice.cost_value, 50_000);
    assert_eq!(rice.margin, -10_000, "a loss, and it says so");
    assert_eq!(rice.margin_bp, -2_500);
    assert!(rice.is_loss());
    assert_eq!(sheet.below_cost, 1);
    assert_eq!(sheet.total_margin, -10_000);
    assert_eq!(sheet.total_margin_bp, -2_500);
}

#[test]
fn the_cost_is_the_average_of_the_shelf() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);
    buy(&f, "2026-10-05", "Rice", 10_000, TWO_HUNDRED);
    sell(&f, "2026-11-01", "Rice", 4_000, TWO_HUNDRED);

    let sheet = profit(&f, FY_START, LATER);
    let rice = &sheet.rows[0];
    assert_eq!(rice.sale_value, 80_000, "four at two hundred");
    assert_eq!(
        rice.cost_value, 60_000,
        "twenty at an average of a hundred and fifty, not the last bill's two hundred"
    );
    assert_eq!(rice.margin, 20_000);
    assert_eq!(rice.margin_bp, 2_500);
}

#[test]
fn a_credit_note_takes_the_sale_and_the_margin_back() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-11-01", "Rice", 6_000, ONE_TWENTY_FIVE);
    note(&f, "2026-11-05", "Rice", 2_000, ONE_TWENTY_FIVE);

    let sheet = profit(&f, FY_START, LATER);
    let rice = &sheet.rows[0];
    assert_eq!(rice.qty, 4_000, "six out, two back");
    assert_eq!(rice.sale_value, 50_000, "the returned two are off the sale");
    assert_eq!(rice.cost_value, 40_000, "and their cost is off the cost");
    assert_eq!(rice.margin, 10_000);
}

#[test]
fn the_window_leaves_last_month_out() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-10-05", "Rice", 2_000, ONE_TWENTY_FIVE);
    sell(&f, "2026-11-01", "Rice", 3_000, ONE_TWENTY_FIVE);

    let sheet = profit(&f, "2026-11-01", LATER);
    let rice = &sheet.rows[0];
    assert_eq!(rice.qty, 3_000, "only the November sale");
    assert_eq!(rice.sale_value, 37_500);
    assert_eq!(
        rice.cost_value, 30_000,
        "three at the hundred they cost, not the hundred and twenty five they sold for"
    );
    assert_eq!(rice.margin, 7_500);
}

#[test]
fn the_cost_here_is_the_out_value_on_the_movement_sheet() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-11-01", "Rice", 4_000, ONE_TWENTY_FIVE);

    let sheet = profit(&f, FY_START, LATER);
    let movement = reports::movement_analysis(&f.conn, f.company.id, Some(FY_START), Some(LATER))
        .expect("movement");
    assert_eq!(
        sheet.rows[0].cost_value, movement.rows[0].out_value,
        "two sheets, one figure for what the goods cost"
    );
}

#[test]
fn an_item_nobody_bought_has_no_row() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    an_item(&f, "apple", 0, 0);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-11-01", "Rice", 1_000, ONE_TWENTY_FIVE);

    let sheet = profit(&f, FY_START, LATER);
    assert_eq!(
        sheet.rows.len(),
        1,
        "the apple did not sell and has no margin"
    );
    assert_eq!(sheet.rows[0].item, "Rice");

    // An empty shop sells nothing at all.
    let empty = fixture();
    assert!(profit(&empty, FY_START, LATER).is_empty());
    assert_eq!(profit(&empty, FY_START, LATER).total_margin_bp, 0);
}

#[test]
fn the_profit_sheet_is_a_report_like_any_other() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);
    sell(&f, "2026-11-01", "Rice", 4_000, ONE_TWENTY_FIVE);

    let request = ReportRequest {
        kind: ReportKind::ItemProfitability,
        date_from: Some(FY_START),
        date_to: Some(LATER),
        ..Default::default()
    };
    let report: Report = export::build(&f.conn, &f.company, &request).expect("the report");
    assert_eq!(report.kind(), "item_profitability");

    let csv = report.to_csv();
    assert!(
        csv.starts_with("Item,Unit,Qty,Sale value,Cost,Margin,Margin %"),
        "got: {csv}"
    );
    assert!(
        csv.contains("Rice,pcs,4,500.00,400.00,100.00,20"),
        "got: {csv}"
    );
    assert!(
        csv.contains("Total,,,500.00,400.00,100.00,20"),
        "got: {csv}"
    );

    let json = report.to_json().expect("the json");
    assert!(
        json.contains("\"kind\": \"item_profitability\""),
        "got: {json}"
    );
    assert!(json.contains("\"margin_bp\": 2000"), "got: {json}");
    assert!(json.contains("40000"), "paise, not rupees: {json}");
}

// ---------------------------------------------------------------------------
// actual vs billed
// ---------------------------------------------------------------------------

#[test]
fn a_challan_nobody_billed_is_waiting() {
    let f = fixture();
    an_item(&f, "Rice", 10_000, HUNDRED);
    challan(&f, "2026-10-01", "Rice", 5_000, HUNDRED);

    let sheet = billed(&f, FY_START, LATER);
    assert_eq!(sheet.rows.len(), 1);
    let rice = &sheet.rows[0];
    assert_eq!(rice.sent_qty, 5_000, "five went out of the godown");
    assert_eq!(rice.billed_qty, 0, "and no bill was written for them");
    assert_eq!(rice.difference, 5_000);
    assert_eq!(rice.waiting_qty, 5_000, "the challan is still open");
    assert!(rice.is_waiting());
    assert_eq!(sheet.open_items, 1);
    assert_eq!(sheet.total_sent_qty, 5_000);
    assert_eq!(sheet.total_waiting_qty, 5_000);
}

#[test]
fn a_billed_challan_stands_on_both_sides_and_leaves_no_difference() {
    let f = fixture();
    an_item(&f, "Rice", 10_000, HUNDRED);
    let sent = challan(&f, "2026-10-01", "Rice", 5_000, HUNDRED);
    let bill = sell(&f, "2026-10-10", "Rice", 5_000, HUNDRED);
    voucher::mark_billed(&f.conn, f.company.id, sent.voucher.id, &bill.voucher.number)
        .expect("billed");

    let sheet = billed(&f, FY_START, LATER);
    let rice = &sheet.rows[0];
    assert_eq!(rice.sent_qty, 5_000);
    assert_eq!(rice.billed_qty, 5_000);
    assert_eq!(rice.difference, 0);
    assert_eq!(rice.waiting_qty, 0, "the bill took the challan over");
    assert!(!rice.is_waiting());
    assert_eq!(sheet.open_items, 0);
}

#[test]
fn a_cancelled_challan_sent_nothing() {
    let f = fixture();
    an_item(&f, "Rice", 10_000, HUNDRED);
    let sent = challan(&f, "2026-10-01", "Rice", 5_000, HUNDRED);
    voucher::cancel(&f.conn, sent.voucher.id, "sent to the wrong shop").expect("cancel");

    let sheet = billed(&f, FY_START, LATER);
    assert!(sheet.is_empty(), "a cancelled challan sent nothing");
    assert_eq!(sheet.open_items, 0);
    assert_eq!(sheet.total_sent_qty, 0);
}

#[test]
fn the_billed_sheet_is_a_report_like_any_other() {
    let f = fixture();
    an_item(&f, "Rice", 10_000, HUNDRED);
    challan(&f, "2026-10-01", "Rice", 5_000, HUNDRED);

    let request = ReportRequest {
        kind: ReportKind::ActualVsBilled,
        date_from: Some(FY_START),
        date_to: Some(LATER),
        ..Default::default()
    };
    let report: Report = export::build(&f.conn, &f.company, &request).expect("the report");
    assert_eq!(report.kind(), "actual_vs_billed");

    let csv = report.to_csv();
    assert!(
        csv.starts_with("Item,Unit,Sent,Billed,Difference,Waiting"),
        "got: {csv}"
    );
    assert!(csv.contains("Rice,pcs,5,0,5,5"), "got: {csv}");
    assert!(csv.contains("Total,,5,0,5,5"), "got: {csv}");

    let json = report.to_json().expect("the json");
    assert!(
        json.contains("\"kind\": \"actual_vs_billed\""),
        "got: {json}"
    );
    assert!(json.contains("\"waiting_qty\": 5000"), "got: {json}");
}

#[test]
fn an_empty_shop_draws_both_sheets() {
    let f = fixture();

    let sheet = billed(&f, FY_START, LATER);
    assert!(sheet.is_empty());
    assert_eq!(sheet.total_sent_qty, 0);
    assert_eq!(sheet.total_difference, 0);
    assert_eq!(export::actual_vs_billed_csv(&sheet).lines().count(), 2);

    let profit = profit(&f, FY_START, LATER);
    assert!(profit.is_empty());
    assert_eq!(profit.total_sale_value, 0);
    assert_eq!(
        export::item_profitability_csv(&profit).lines().count(),
        2,
        "a header and a total, nothing else"
    );
}
