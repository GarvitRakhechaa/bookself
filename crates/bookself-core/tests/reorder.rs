//! The reorder level: the figure a shop sets so it is told before the shelf is empty.
//!
//! What must hold:
//!
//! 1. Zero is **no level**, not a level of zero: an item nobody levelled is never on the list,
//!    however little is left. Being short is the stock summary's other question.
//! 2. At the level or below it is time to order; one above it is not.
//! 3. A level cannot be negative, and it can be cleared by setting it back to zero.
//! 4. The level travels: it is in the masters file, it comes back through an import, and an
//!    older file without it still reads.
//! 5. A books file from before the level existed opens with none, and gains the column.

mod common;

use bookself_core::company;
use bookself_core::db;
use bookself_core::export;
use bookself_core::items::{self, NewItem};
use bookself_core::masters::Masters;
use bookself_core::models::Item;
use bookself_core::reports;
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, PurchaseInput, SaleInput};
use bookself_core::CompanyOptions;
use common::{fixture, Fixture};

const HUNDRED: i64 = 10_000;

/// An item with a reorder level, in milli-units.
fn levelled(f: &Fixture, name: &str, level: i64) -> Item {
    let item = items::create(&f.conn, f.company.id, &NewItem::new(name)).expect("item");
    items::set_reorder_level(&f.conn, item.id, level).expect("level")
}

fn buy(f: &Fixture, date: &str, item: &str, quantity: i64, rate: i64) {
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
    .expect("purchase");
}

fn sell(f: &Fixture, date: &str, item: &str, quantity: i64, rate: i64) {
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
    .expect("sale");
}

fn summary(f: &Fixture) -> reports::StockSummary {
    reports::stock_summary(&f.conn, f.company.id, false).expect("summary")
}

fn row<'a>(sheet: &'a reports::StockSummary, item: &str) -> &'a reports::StockRow {
    sheet
        .rows
        .iter()
        .find(|row| row.item == item)
        .expect("the item has a row")
}

// ---------------------------------------------------------------------------
// the level on the item
// ---------------------------------------------------------------------------

#[test]
fn an_item_that_was_never_levelled_says_none() {
    let f = fixture();
    let soap =
        items::create(&f.conn, f.company.id, &NewItem::new("Soap")).expect("nothing to level yet");

    assert_eq!(
        soap.reorder_qty, 0,
        "a new item has no level, not a level of zero"
    );
    assert!(!row(&summary(&f), "Soap").is_below_reorder());
}

#[test]
fn the_level_is_kept_the_way_it_was_set() {
    let f = fixture();
    let rice = levelled(&f, "Rice", 10_000);

    assert_eq!(rice.reorder_qty, 10_000, "ten of them");
    assert_eq!(
        items::get(&f.conn, f.company.id, "Rice")
            .expect("item")
            .reorder_qty,
        10_000,
        "and it is read back from the books"
    );
}

#[test]
fn a_negative_level_is_refused_and_nothing_is_written() {
    let f = fixture();
    let rice = items::create(&f.conn, f.company.id, &NewItem::new("Rice")).expect("item");

    let refused = items::set_reorder_level(&f.conn, rice.id, -1);
    assert!(refused.is_err(), "a level of minus one is nobody's level");
    assert_eq!(
        items::get_by_id(&f.conn, rice.id)
            .expect("item")
            .reorder_qty,
        0,
        "the books are where they were"
    );
}

#[test]
fn the_level_can_be_raised_and_cleared() {
    let f = fixture();
    let rice = levelled(&f, "Rice", 10_000);
    buy(&f, "2026-10-01", "Rice", 4_000, HUNDRED);

    assert!(
        row(&summary(&f), "Rice").is_below_reorder(),
        "four left against ten wanted"
    );

    let cleared = items::set_reorder_level(&f.conn, rice.id, 0).expect("cleared");
    assert_eq!(cleared.reorder_qty, 0);
    assert!(
        !row(&summary(&f), "Rice").is_below_reorder(),
        "no level is not a level"
    );

    items::set_reorder_level(&f.conn, rice.id, 2_000).expect("lowered");
    assert!(
        !row(&summary(&f), "Rice").is_below_reorder(),
        "four left against two wanted is still enough"
    );
}

#[test]
fn the_edit_log_says_when_the_level_moved() {
    let f = fixture();
    let rice = items::create(&f.conn, f.company.id, &NewItem::new("Rice")).expect("item");
    items::set_reorder_level(&f.conn, rice.id, 10_000).expect("level");

    let lines = bookself_core::editlog::list(&f.conn, f.company.id, None, None, 10).expect("log");
    assert!(
        lines
            .iter()
            .any(|line| line.detail.contains("reorder level 0 -> 10")),
        "the log says what moved: {:?}",
        lines.iter().map(|line| &line.detail).collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------
// the status on the shelf
// ---------------------------------------------------------------------------

#[test]
fn an_item_at_its_level_is_time_to_order() {
    let f = fixture();
    levelled(&f, "Rice", 10_000);
    buy(&f, "2026-10-01", "Rice", 10_000, HUNDRED);

    let sheet = summary(&f);
    let rice = row(&sheet, "Rice");
    assert_eq!(rice.closing_qty, 10_000);
    assert!(
        rice.is_below_reorder(),
        "ten left and ten wanted is the moment to order"
    );
    assert_eq!(sheet.below_reorder, 1);
}

#[test]
fn one_above_the_level_is_not_yet() {
    let f = fixture();
    levelled(&f, "Rice", 10_000);
    buy(&f, "2026-10-01", "Rice", 11_000, HUNDRED);

    let sheet = summary(&f);
    assert!(!row(&sheet, "Rice").is_below_reorder(), "eleven is plenty");
    assert_eq!(sheet.below_reorder, 0);
}

#[test]
fn only_the_items_with_a_level_are_on_the_list() {
    let f = fixture();
    levelled(&f, "Rice", 10_000);
    items::create(&f.conn, f.company.id, &NewItem::new("apple")).expect("apple");
    buy(&f, "2026-10-01", "Rice", 4_000, HUNDRED);
    buy(&f, "2026-10-01", "apple", 4_000, HUNDRED);

    let sheet = summary(&f);
    assert_eq!(sheet.rows.len(), 2);
    assert!(row(&sheet, "Rice").is_below_reorder());
    assert!(
        !row(&sheet, "apple").is_below_reorder(),
        "the apple was never levelled"
    );
    assert_eq!(sheet.below_reorder, 1);
}

#[test]
fn an_item_nobody_levelled_that_is_short_is_short_and_nothing_else() {
    let f = fixture();
    items::create(&f.conn, f.company.id, &NewItem::new("Rice")).expect("item");
    sell(&f, "2026-10-01", "Rice", 5_000, HUNDRED);

    let sheet = summary(&f);
    let rice = row(&sheet, "Rice");
    assert_eq!(rice.closing_qty, -5_000, "more went out than came in");
    assert!(!rice.is_below_reorder(), "no level, no reorder status");
    assert_eq!(sheet.short_items, 1, "short is the other question");
    assert_eq!(sheet.below_reorder, 0);
}

#[test]
fn the_summary_carries_the_level_on_the_row_the_csv_and_the_json() {
    let f = fixture();
    levelled(&f, "Rice", 10_000);
    buy(&f, "2026-10-01", "Rice", 4_000, HUNDRED);

    let sheet = summary(&f);
    let csv = export::stock_summary_csv(&sheet);
    assert!(
        csv.starts_with("Item,Unit,HSN,GST %,Opening,In,Out,Closing,Reorder,Rate,Value"),
        "got: {csv}"
    );
    assert!(
        csv.contains("Rice,pcs,,0,0,4,0,4,10,100.00,400.00"),
        "got: {csv}"
    );

    let json = export::stock_summary_json(&sheet).expect("json");
    assert!(json.contains("\"reorder_qty\": 10000"), "got: {json}");
    assert!(json.contains("\"below_reorder\": 1"), "got: {json}");
}

// ---------------------------------------------------------------------------
// the level through the file and through the years
// ---------------------------------------------------------------------------

#[test]
fn the_masters_file_carries_the_level() {
    let f = fixture();
    let rice = levelled(&f, "Rice", 10_000);
    let document = Masters::read(&f.conn, &f.company).expect("masters");

    let json = document.to_json().expect("json");
    assert!(json.contains("\"reorder_qty\": 10000"), "got: {json}");

    let back = Masters::from_json(&json).expect("read back");
    assert_eq!(back.items[0].reorder_qty, 10_000, "it came back");

    // And an import puts it on the item it creates.
    items::delete(&f.conn, rice.id).expect("nothing has used it");
    bookself_core::masters::import(&f.conn, &f.company, &back).expect("import");
    assert_eq!(
        items::get(&f.conn, f.company.id, "Rice")
            .expect("the item the import made")
            .reorder_qty,
        10_000
    );
}

#[test]
fn a_masters_file_written_before_the_level_still_reads_and_has_none() {
    let f = fixture();
    levelled(&f, "Rice", 10_000);
    let json = Masters::read(&f.conn, &f.company)
        .expect("masters")
        .to_json()
        .expect("json");
    // The key goes a line at a time, the way an older build wrote the file: serde keeps every
    // field on its own line, so dropping the line leaves valid JSON behind.
    let older: String = json
        .lines()
        .filter(|line| !line.contains("\"reorder_qty\""))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        json.contains("\"reorder_qty\""),
        "the key was there to remove"
    );
    assert_ne!(older, json);

    let back = Masters::from_json(&older).expect("an older file still reads");
    assert_eq!(back.items[0].reorder_qty, 0, "and has no level");
}

#[test]
fn a_books_file_from_before_the_level_opens_with_none() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("books.db");
    let conn = db::init(&path).expect("books");
    let shop = company::create(&conn, "Old Shop", &CompanyOptions::default()).expect("company");
    let soap = items::create(&conn, shop.id, &NewItem::new("Soap")).expect("item");
    // Wind the file back to a v18 books file: no column, and the version that says so.
    conn.execute_batch("ALTER TABLE item DROP COLUMN reorder_qty; PRAGMA user_version = 18;")
        .expect("wind back");
    drop(conn);

    let conn = db::init(&path).expect("reopen");
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("version");
    assert_eq!(version, db::SCHEMA_VERSION);
    assert_eq!(
        items::get_by_id(&conn, soap.id)
            .expect("the item is still there")
            .reorder_qty,
        0,
        "an item carried forward has no level"
    );
    let levelled_now = items::set_reorder_level(&conn, soap.id, 5_000).expect("level");
    assert_eq!(levelled_now.reorder_qty, 5_000, "and can be given one");
}
