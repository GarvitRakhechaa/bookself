//! The stock reports: what is on the shelf, and how it got there.
//!
//! Both reports read the same replay (`stock::positions` / `stock::movements`), so the
//! summary and an item's statement cannot disagree about a closing figure -- and neither
//! can disagree with the vouchers, because the vouchers are all they read.

mod common;

use bookself_core::export;
use bookself_core::items::{self, ItemUpdate, NewItem};
use bookself_core::models::{Item, VoucherType};
use bookself_core::reports;
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, PurchaseInput, SaleInput};
use common::{fixture, Fixture, FY_START, LATER};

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

fn sale(f: &Fixture, date: &str, taxable: i64, line: NewLine<'_>) {
    voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable,
            date: Some(date),
            ..SaleInput::default()
        },
        &[line],
    )
    .expect("sale");
}

fn purchase(f: &Fixture, date: &str, taxable: i64, line: NewLine<'_>) {
    voucher::purchase_with_items(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable,
            date: Some(date),
            ..PurchaseInput::default()
        },
        &[line],
    )
    .expect("purchase");
}

fn summary(f: &Fixture) -> reports::StockSummary {
    reports::stock_summary(&f.conn, f.company.id, true).expect("stock summary")
}

fn item_ledger(f: &Fixture, item: &str) -> reports::ItemLedger {
    reports::item_ledger(&f.conn, f.company.id, item, None, None).expect("item ledger")
}

#[test]
fn an_empty_shop_has_an_empty_summary() {
    let f = fixture();
    let summary = summary(&f);

    assert!(summary.is_empty());
    assert_eq!(summary.total_value, 0);
    assert_eq!(summary.short_items, 0);

    let csv = export::stock_summary_csv(&summary);
    assert_eq!(csv.lines().count(), 2, "a header and a total, nothing else");
    assert!(csv.starts_with("Item,Unit,HSN,GST %"), "{csv}");
}

#[test]
fn the_summary_lists_every_item_in_name_order_with_its_own_figures() {
    let f = fixture();
    an_item(&f, "Rice", 5_000, 10_000);
    an_item(&f, "apple", 0, 0);

    let summary = summary(&f);
    let names: Vec<&str> = summary.rows.iter().map(|row| row.item.as_str()).collect();
    assert_eq!(names, vec!["apple", "Rice"]);

    let rice = &summary.rows[1];
    assert_eq!(rice.unit, "pcs");
    assert_eq!(rice.opening_qty, 5_000);
    assert_eq!(rice.in_qty, 0);
    assert_eq!(rice.out_qty, 0);
    assert_eq!(rice.closing_qty, 5_000);
    assert_eq!(rice.value, 50_000, "5 units at a hundred rupees");
    assert_eq!(rice.average_rate, 10_000);
    assert!(!rice.is_short());

    let apple = &summary.rows[0];
    assert_eq!(apple.closing_qty, 0);
    assert_eq!(apple.value, 0);
}

#[test]
fn a_purchase_and_a_sale_show_up_on_the_summary() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    purchase(&f, FY_START, 100_000, NewLine::new("Rice", 10_000, 10_000));
    sale(&f, LATER, 48_000, NewLine::new("Rice", 4_000, 12_000));

    let summary = summary(&f);
    let rice = &summary.rows[0];
    assert_eq!(rice.in_qty, 10_000);
    assert_eq!(rice.out_qty, 4_000);
    assert_eq!(rice.closing_qty, 6_000);
    assert_eq!(rice.value, 60_000, "four of the ten left at the average");
    assert_eq!(rice.average_rate, 10_000, "selling dearer does not move it");
    assert_eq!(summary.total_value, 60_000);
}

#[test]
fn a_short_item_is_counted_and_reads_negative() {
    let f = fixture();
    an_item(&f, "Rice", 2_000, 10_000);
    sale(&f, FY_START, 50_000, NewLine::new("Rice", 5_000, 10_000));

    let summary = summary(&f);
    let rice = &summary.rows[0];
    assert_eq!(rice.closing_qty, -3_000);
    assert!(rice.is_short());
    assert_eq!(rice.value, 0, "there is nothing there to value");
    assert_eq!(rice.average_rate, 0);
    assert_eq!(summary.short_items, 1);
    assert_eq!(summary.total_value, 0);
}

#[test]
fn a_retired_item_stays_out_of_the_summary_unless_it_is_asked_for() {
    let f = fixture();
    an_item(&f, "Rice", 1_000, 10_000);
    let soap = an_item(&f, "Soap", 2_000, 5_000);
    items::update(
        &f.conn,
        soap.id,
        &ItemUpdate {
            is_active: Some(false),
            ..ItemUpdate::default()
        },
    )
    .expect("retire");

    let active = summary(&f);
    assert_eq!(active.rows.len(), 1);
    assert_eq!(active.rows[0].item, "Rice");

    let everything = reports::stock_summary(&f.conn, f.company.id, false).expect("summary");
    assert_eq!(everything.rows.len(), 2, "its history is still there");
}

#[test]
fn the_total_is_the_sum_of_what_the_items_are_worth() {
    let f = fixture();
    an_item(&f, "Rice", 5_000, 10_000);
    an_item(&f, "Soap", 2_000, 5_000);

    let summary = summary(&f);
    assert_eq!(summary.total_value, 50_000 + 10_000);
    let added_up: i64 = summary.rows.iter().map(|row| row.value).sum();
    assert_eq!(summary.total_value, added_up);
}

#[test]
fn the_stock_summary_csv_has_a_row_per_item_and_a_total() {
    let f = fixture();
    an_item(&f, "Rice", 5_000, 10_000);
    an_item(&f, "Soap", 2_000, 5_000);

    let csv = export::stock_summary_csv(&summary(&f));
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 4, "a header, two items and the total");
    assert!(lines[0].starts_with("Item,Unit,HSN,GST %"), "{csv}");
    assert!(lines[3].starts_with("Total,"), "{csv}");
    assert!(
        lines[3].ends_with("600.00"),
        "the total is plain decimal rupees: {csv}"
    );
    assert!(csv.contains("500.00"), "Rice is worth five hundred: {csv}");
}

#[test]
fn the_stock_summary_json_keeps_paise_and_names_itself() {
    let f = fixture();
    an_item(&f, "Rice", 5_000, 10_000);

    let json = export::stock_summary_json(&summary(&f)).expect("json");
    assert!(json.contains("\"kind\": \"stock_summary\""), "{json}");
    assert!(
        json.contains("\"value\": 50000"),
        "paise, not rupees: {json}"
    );
}

#[test]
fn the_item_ledger_reads_its_moves_in_date_order() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    purchase(&f, FY_START, 100_000, NewLine::new("Rice", 10_000, 10_000));
    sale(&f, LATER, 48_000, NewLine::new("Rice", 4_000, 12_000));

    let ledger = item_ledger(&f, "Rice");
    assert_eq!(ledger.rows.len(), 2);
    assert_eq!(ledger.opening_qty, 0, "the item started empty");
    assert_eq!(ledger.rows[0].date, FY_START);
    assert_eq!(ledger.rows[0].voucher_type, VoucherType::Purchase.as_str());
    assert_eq!(ledger.rows[0].number, "PUR-0001");
    assert_eq!(ledger.rows[0].quantity, 10_000);
    assert_eq!(ledger.rows[0].balance_qty, 10_000);
    assert_eq!(ledger.rows[0].balance_value, 100_000);

    assert_eq!(ledger.rows[1].date, LATER);
    assert_eq!(ledger.rows[1].voucher_type, VoucherType::Sale.as_str());
    assert_eq!(ledger.rows[1].quantity, -4_000, "a sale goes out");
    assert_eq!(ledger.rows[1].balance_qty, 6_000);
    assert_eq!(ledger.rows[1].balance_value, 60_000);

    assert_eq!(ledger.closing_qty, 6_000);
    assert_eq!(ledger.closing_value, 60_000);
}

#[test]
fn the_item_ledger_adds_up_by_hand() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    purchase(&f, FY_START, 100_000, NewLine::new("Rice", 10_000, 10_000));
    purchase(&f, LATER, 100_000, NewLine::new("Rice", 5_000, 20_000));
    sale(&f, LATER, 60_000, NewLine::new("Rice", 3_000, 20_000));

    let ledger = item_ledger(&f, "Rice");
    let moved_in: i64 = ledger
        .rows
        .iter()
        .filter(|row| row.quantity > 0)
        .map(|row| row.quantity)
        .sum();
    let moved_out: i64 = ledger
        .rows
        .iter()
        .filter(|row| row.quantity < 0)
        .map(|row| -row.quantity)
        .sum();

    assert_eq!(
        ledger.closing_qty,
        ledger.opening_qty + moved_in - moved_out,
        "opening + in - out = closing"
    );
    assert_eq!(ledger.closing_qty, 12_000);
    // Two bills in (200,000 paise) and a fifth of the shelf out: 160,000 paise left.
    assert_eq!(ledger.closing_value, 160_000);
}

#[test]
fn the_date_window_moves_the_opening_line() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    purchase(&f, FY_START, 100_000, NewLine::new("Rice", 10_000, 10_000));
    sale(&f, LATER, 48_000, NewLine::new("Rice", 4_000, 12_000));

    let windowed = reports::item_ledger(&f.conn, f.company.id, "Rice", Some(LATER), None)
        .expect("item ledger");

    assert_eq!(windowed.period_start.as_deref(), Some(LATER));
    assert_eq!(windowed.opening_qty, 10_000, "the purchase came before");
    assert_eq!(windowed.opening_value, 100_000);
    assert_eq!(windowed.rows.len(), 1, "only the sale is inside");
    assert_eq!(windowed.closing_qty, 6_000);
    assert_eq!(windowed.closing_value, 60_000);

    // And a window that ends before anything happened is the opening stock itself.
    let early = reports::item_ledger(&f.conn, f.company.id, "Rice", None, Some("2026-03-31"))
        .expect("item ledger");
    assert!(early.rows.is_empty());
    assert_eq!(early.closing_qty, 0);
}

#[test]
fn a_cancelled_voucher_leaves_the_item_ledger() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    purchase(&f, FY_START, 100_000, NewLine::new("Rice", 10_000, 10_000));
    let posted = voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 48_000,
            date: Some(LATER),
            ..SaleInput::default()
        },
        &[NewLine::new("Rice", 4_000, 12_000)],
    )
    .expect("sale");
    voucher::cancel(&f.conn, posted.voucher.id, "billed the wrong shop").expect("cancel");

    let ledger = item_ledger(&f, "Rice");
    assert_eq!(ledger.rows.len(), 1, "the sale is not a move any more");
    assert_eq!(ledger.closing_qty, 10_000);
    assert_eq!(ledger.closing_value, 100_000);
    assert_eq!(summary(&f).rows[0].closing_qty, 10_000);
}

#[test]
fn an_item_nobody_has_is_not_found() {
    let f = fixture();
    let error =
        reports::item_ledger(&f.conn, f.company.id, "Ghost", None, None).expect_err("no such item");
    assert!(error.to_string().contains("not found"), "{error}");
}

#[test]
fn the_item_ledger_csv_frames_the_opening_and_the_closing() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    purchase(&f, FY_START, 100_000, NewLine::new("Rice", 10_000, 10_000));

    let csv = export::item_ledger_csv(&item_ledger(&f, "Rice"));
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 4, "header, opening, one move, closing");
    assert!(lines[0].starts_with("Date,Voucher,Type"), "{csv}");
    assert!(lines[1].contains("Opening"), "{csv}");
    assert!(lines[3].contains("Closing"), "{csv}");
    assert!(
        lines[3].ends_with("1000.00"),
        "closing value in rupees: {csv}"
    );
}

#[test]
fn the_item_ledger_json_keeps_paise_and_names_itself() {
    let f = fixture();
    an_item(&f, "Rice", 0, 0);
    purchase(&f, FY_START, 100_000, NewLine::new("Rice", 10_000, 10_000));

    let json = export::item_ledger_json(&item_ledger(&f, "Rice")).expect("json");
    assert!(json.contains("\"kind\": \"item_ledger\""), "{json}");
    assert!(json.contains("\"closing_value\": 100000"), "{json}");
    assert!(json.contains("\"balance_qty\": 10000"), "{json}");
}
