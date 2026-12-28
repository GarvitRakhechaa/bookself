//! The stock master travels with the masters.
//!
//! A bill's lines name items, so a masters file that left them behind would describe a shop
//! that cannot post the vouchers it is about to receive. These tests are about the file being
//! complete, and about the import being as strict with items as it already is with ledgers.

mod common;

use bookself_core::items::{self, ItemUpdate, NewItem};
use bookself_core::ledger;
use bookself_core::masters::{self, Masters};
use bookself_core::models::Company;
use common::fixture;
use rusqlite::Connection;

fn item(
    conn: &Connection,
    company_id: i64,
    name: &str,
    unit: &str,
    rate_bp: i64,
    opening_qty: i64,
    opening_rate: i64,
) {
    items::create(
        conn,
        company_id,
        &NewItem {
            name,
            unit,
            hsn: Some("1701"),
            gst_rate_bp: rate_bp,
            opening_qty,
            opening_rate,
        },
    )
    .expect("item");
}

fn item_count(conn: &Connection, company: &Company) -> usize {
    items::list(conn, company.id, false).expect("items").len()
}

fn ledger_count(conn: &Connection, company: &Company) -> usize {
    ledger::list(conn, company.id, None).expect("ledgers").len()
}

#[test]
fn the_stock_master_travels_with_the_chart_and_carries_no_ids() {
    let f = fixture();
    item(&f.conn, f.company.id, "Sugar", "kg", 500, 2500, 4000);
    item(&f.conn, f.company.id, "Old Scale", "pcs", 1800, 0, 0);
    // A retired item travels retired: its history is in the books, the picker does not offer it.
    let old = items::find(&f.conn, f.company.id, "Old Scale")
        .expect("find")
        .expect("item");
    items::update(
        &f.conn,
        old.id,
        &ItemUpdate {
            is_active: Some(false),
            ..Default::default()
        },
    )
    .expect("retire");

    let document = Masters::read(&f.conn, &f.company).expect("masters");
    assert_eq!(document.items.len(), 2);

    // Sorted by name, so two exports of the same books are the same bytes.
    assert_eq!(document.items[0].name, "Old Scale");
    assert!(!document.items[0].is_active);
    let sugar = &document.items[1];
    assert_eq!(sugar.name, "Sugar");
    assert_eq!(sugar.unit, "kg");
    assert_eq!(sugar.hsn.as_deref(), Some("1701"));
    // Milli-units and paise: 2.5 kg opens at 40.00 a kilo.
    assert_eq!(sugar.gst_rate_bp, 500);
    assert_eq!(sugar.opening_qty, 2500);
    assert_eq!(sugar.opening_rate, 4000);

    let json = document.to_json().expect("json");
    assert!(json.contains("\"items\""));
    assert!(!json.contains("\"id\""), "names, never ids: {json}");
}

#[test]
fn a_round_trip_brings_the_items_back_and_a_second_one_changes_nothing() {
    let f = fixture();
    item(&f.conn, f.company.id, "Sugar", "kg", 500, 2500, 4000);
    item(&f.conn, f.company.id, "Tea", "g", 500, 1000, 300);
    let document = Masters::read(&f.conn, &f.company).expect("masters");
    let json = document.to_json().expect("json");

    // A second install: same shop, its own empty books.
    let other = fixture();
    let parsed = Masters::from_json(&json).expect("parse");
    let outcome = masters::import(&other.conn, &other.company, &parsed).expect("import");
    assert_eq!(outcome.items_added, 2);
    assert_eq!(outcome.items_unchanged, 0);

    let sugar = items::get(&other.conn, other.company.id, "Sugar").expect("sugar");
    assert_eq!(sugar.unit, "kg");
    assert_eq!(sugar.gst_rate_bp, 500);
    assert_eq!(sugar.opening_qty, 2500);
    assert_eq!(sugar.opening_rate, 4000);
    assert_eq!(sugar.opening_value(), 2500 * 4000 / 1000);

    // Running it again is harmless: identical items are counted, not written.
    let again = masters::import(&other.conn, &other.company, &parsed).expect("import twice");
    assert_eq!(again.items_added, 0);
    assert_eq!(again.items_unchanged, 2);
    assert_eq!(item_count(&other.conn, &other.company), 2);
}

#[test]
fn an_item_already_here_with_other_figures_is_refused_rather_than_overwritten() {
    let f = fixture();
    item(&f.conn, f.company.id, "Sugar", "kg", 500, 2500, 4000);
    let document = Masters::read(&f.conn, &f.company).expect("masters");

    let other = fixture();
    item(
        &other.conn,
        other.company.id,
        "Sugar",
        "kg",
        500,
        1000,
        4000,
    );

    let refused = masters::import(&other.conn, &other.company, &document).expect_err("refused");
    assert!(
        refused.to_string().contains("different details"),
        "{refused}"
    );
    // And the figure the shop already had is still the figure it has.
    let sugar = items::get(&other.conn, other.company.id, "Sugar").expect("sugar");
    assert_eq!(sugar.opening_qty, 1000);
}

#[test]
fn a_rate_this_build_does_not_charge_is_refused_by_the_engine() {
    let f = fixture();
    item(&f.conn, f.company.id, "Sugar", "kg", 500, 2500, 4000);
    let mut document = Masters::read(&f.conn, &f.company).expect("masters");
    document.items[0].gst_rate_bp = 1700; // no such slab

    let other = fixture();
    let ledgers_before = ledger_count(&other.conn, &other.company);
    let refused = masters::import(&other.conn, &other.company, &document).expect_err("refused");
    assert!(!refused.to_string().is_empty());

    // All or nothing: the item is not there, and neither is anything the file would have
    // brought with it.
    assert_eq!(item_count(&other.conn, &other.company), 0);
    assert_eq!(ledger_count(&other.conn, &other.company), ledgers_before);
}

#[test]
fn a_masters_file_written_before_items_still_reads() {
    let f = fixture();
    item(&f.conn, f.company.id, "Sugar", "kg", 500, 2500, 4000);
    let document = Masters::read(&f.conn, &f.company).expect("masters");

    // An `0.9.0` export: the same document with no `items` key at all.
    let mut value: serde_json::Value =
        serde_json::from_str(&document.to_json().expect("json")).expect("value");
    value.as_object_mut().expect("object").remove("items");
    let older = serde_json::to_string(&value).expect("json");

    let parsed = Masters::from_json(&older).expect("an older file is still a masters file");
    assert!(parsed.items.is_empty());

    let other = fixture();
    let outcome = masters::import(&other.conn, &other.company, &parsed).expect("import");
    assert_eq!(outcome.items_added, 0);
    assert_eq!(outcome.ledgers_added, 0, "the ledgers were already there");
    assert_eq!(item_count(&other.conn, &other.company), 0);
}

#[test]
fn the_same_item_twice_in_the_file_is_refused() {
    let f = fixture();
    item(&f.conn, f.company.id, "Sugar", "kg", 500, 2500, 4000);
    let mut document = Masters::read(&f.conn, &f.company).expect("masters");
    let twice = document.items[0].clone();
    document.items.push(twice);

    let other = fixture();
    let refused = masters::import(&other.conn, &other.company, &document).expect_err("refused");
    assert!(refused.to_string().contains("appears twice"), "{refused}");
    assert_eq!(item_count(&other.conn, &other.company), 0);
}

#[test]
fn an_item_with_no_unit_is_not_a_masters_item() {
    let f = fixture();
    item(&f.conn, f.company.id, "Sugar", "kg", 500, 2500, 4000);
    let document = Masters::read(&f.conn, &f.company).expect("masters");
    let mut value: serde_json::Value =
        serde_json::from_str(&document.to_json().expect("json")).expect("value");
    value["items"][0]["unit"] = serde_json::Value::String("  ".to_string());
    let refused =
        Masters::from_json(&serde_json::to_string(&value).expect("json")).expect_err("refused");
    assert!(refused.to_string().contains("no unit"), "{refused}");
}
