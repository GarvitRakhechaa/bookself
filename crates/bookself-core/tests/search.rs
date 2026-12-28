//! SmartFind: one box, three kinds of thing, and a ranking a shopkeeper can predict.

mod common;

use bookself_core::ledger::{self, NewLedger};
use bookself_core::search::{self, HitKind};
use bookself_core::voucher::{self, SaleInput};
use common::{fixture, Fixture, FY_START};

fn labels(hits: &[search::Hit], kind: HitKind) -> Vec<&str> {
    hits.iter()
        .filter(|hit| hit.kind == kind)
        .map(|hit| hit.label.as_str())
        .collect()
}

fn find(f: &Fixture, query: &str) -> Vec<search::Hit> {
    search::find(&f.conn, f.company.id, query, search::DEFAULT_LIMIT).expect("a search")
}

/// A sale of 1,000 + 18% GST = 1,180.00, numbered `INV-1` by the engine.
fn a_sale(f: &Fixture, party: &str, narration: &str) {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party,
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            narration,
            ..SaleInput::default()
        },
    )
    .expect("sale");
}

#[test]
fn a_ledger_is_found_by_the_word_a_shopkeeper_remembers() {
    let f = fixture();
    ledger::create(
        &f.conn,
        f.company.id,
        &NewLedger {
            name: "Ram Traders",
            group: "Sundry Debtors",
            opening: 0,
            gstin: None,
            state_code: None,
        },
    )
    .expect("ledger");

    let hits = find(&f, "ram");
    let named = labels(&hits, HitKind::Ledger);
    assert!(named.contains(&"Ram Traders"), "found: {named:?}");
    let hit = hits
        .iter()
        .find(|hit| hit.label == "Ram Traders")
        .expect("the hit");
    assert_eq!(hit.detail, "Sundry Debtors");
    assert_eq!(hit.date, None, "a ledger has no day of its own");
}

#[test]
fn capital_letters_are_not_a_different_word() {
    let f = fixture();
    a_sale(&f, "Ram Traders", "");
    let hits = find(&f, "RAM TRADERS");
    assert!(labels(&hits, HitKind::Ledger).contains(&"Ram Traders"));
}

#[test]
fn an_exact_name_beats_a_prefix_and_a_prefix_beats_a_mention() {
    let f = fixture();
    for name in ["Ram", "Ram Traders", "Shri Ram & Sons"] {
        ledger::create(
            &f.conn,
            f.company.id,
            &NewLedger {
                name,
                group: "Sundry Debtors",
                opening: 0,
                gstin: None,
                state_code: None,
            },
        )
        .expect("ledger");
    }

    let hits = find(&f, "ram");
    assert_eq!(
        labels(&hits, HitKind::Ledger),
        vec!["Ram", "Ram Traders", "Shri Ram & Sons"],
        "exact, then prefix, then the mention"
    );
}

#[test]
fn an_item_is_found_by_its_name_or_its_hsn() {
    let f = fixture();
    bookself_core::items::create(
        &f.conn,
        f.company.id,
        &bookself_core::items::NewItem {
            name: "MS Angle 40x40",
            unit: "kg",
            hsn: Some("7214"),
            gst_rate_bp: 1800,
            opening_qty: 0,
            opening_rate: 0,
        },
    )
    .expect("item");

    let by_name = find(&f, "angle");
    assert_eq!(labels(&by_name, HitKind::Item), vec!["MS Angle 40x40"]);
    let hit = by_name
        .iter()
        .find(|hit| hit.kind == HitKind::Item)
        .expect("the hit");
    assert_eq!(hit.detail, "HSN 7214 · kg");

    let by_code = find(&f, "7214");
    assert_eq!(
        labels(&by_code, HitKind::Item),
        vec!["MS Angle 40x40"],
        "an HSN is a name the goods are known by"
    );
}

#[test]
fn a_retired_item_says_so_and_is_still_found() {
    let f = fixture();
    let item = bookself_core::items::create(
        &f.conn,
        f.company.id,
        &bookself_core::items::NewItem {
            name: "Old Hammer",
            unit: "pcs",
            hsn: None,
            gst_rate_bp: 1800,
            opening_qty: 0,
            opening_rate: 0,
        },
    )
    .expect("item");
    bookself_core::items::update(
        &f.conn,
        item.id,
        &bookself_core::items::ItemUpdate {
            is_active: Some(false),
            ..bookself_core::items::ItemUpdate::default()
        },
    )
    .expect("retired");

    let hits = find(&f, "hammer");
    let hit = hits
        .iter()
        .find(|hit| hit.kind == HitKind::Item)
        .expect("the retired item");
    assert!(hit.detail.ends_with("retired"), "detail: {}", hit.detail);
}

#[test]
fn a_voucher_is_found_by_its_number() {
    let f = fixture();
    a_sale(&f, "Ram Traders", "");
    let number = voucher::list(&f.conn, f.company.id, &voucher::VoucherFilter::default())
        .expect("vouchers")[0]
        .number
        .clone();

    let hits = find(&f, &number);
    let first = hits.first().expect("a hit");
    assert_eq!(first.kind, HitKind::Voucher);
    assert_eq!(first.label, number);
    assert_eq!(
        first.date.as_deref(),
        Some(FY_START),
        "the day book needs it"
    );
    assert!(
        first.detail.starts_with(FY_START),
        "detail: {}",
        first.detail
    );
}

#[test]
fn a_voucher_is_found_by_what_was_written_on_it() {
    let f = fixture();
    a_sale(&f, "Ram Traders", "cement for the roof");
    let hits = find(&f, "roof");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].kind, HitKind::Voucher);
}

#[test]
fn an_amount_typed_in_full_finds_the_bill() {
    let f = fixture();
    a_sale(&f, "Ram Traders", "");
    // 1,000 + 18% = 1,180.00.
    let hits = find(&f, "1180.00");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].kind, HitKind::Voucher);
    assert!(
        hits[0].detail.contains("1,180.00"),
        "detail: {}",
        hits[0].detail
    );
}

#[test]
fn a_date_finds_the_bills_of_that_day() {
    let f = fixture();
    a_sale(&f, "Ram Traders", "");
    let hits = find(&f, FY_START);
    assert!(
        hits.iter().any(|hit| hit.kind == HitKind::Voucher),
        "the day's vouchers come back"
    );
}

#[test]
fn a_cancelled_voucher_is_found_and_named_as_one() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            narration: "typed twice",
            ..SaleInput::default()
        },
    )
    .expect("sale");
    voucher::cancel(&f.conn, posted.voucher.id, "typed twice").expect("cancel");

    let hits = find(&f, &posted.voucher.number);
    let hit = hits.first().expect("the cancelled bill is still findable");
    assert!(hit.detail.ends_with("cancelled"), "detail: {}", hit.detail);
}

#[test]
fn an_empty_box_is_not_a_question() {
    let f = fixture();
    a_sale(&f, "Ram Traders", "");
    assert!(find(&f, "").is_empty());
    assert!(find(&f, "   ").is_empty());
}

#[test]
fn nothing_matching_is_an_answer_and_not_a_failure() {
    let f = fixture();
    a_sale(&f, "Ram Traders", "");
    assert!(search::find(&f.conn, f.company.id, "zip zap", 10)
        .expect("a search")
        .is_empty());
}

#[test]
fn the_limit_bounds_the_list_and_zero_means_the_default() {
    let f = fixture();
    for number in 0..6 {
        a_sale(&f, &format!("Party {number}"), "");
    }
    let limited = search::find(&f.conn, f.company.id, "party", 3).expect("a search");
    assert_eq!(limited.len(), 3);

    let unbounded = search::find(&f.conn, f.company.id, "party", 0).expect("a search");
    assert!(
        unbounded.len() > 3,
        "zero is the default limit, not no rows"
    );
}

#[test]
fn two_hits_with_the_same_name_keep_a_fixed_order() {
    let f = fixture();
    // A ledger and an item that answer to the same word.
    ledger::create(
        &f.conn,
        f.company.id,
        &NewLedger {
            name: "Cement",
            group: "Indirect Expenses",
            opening: 0,
            gstin: None,
            state_code: None,
        },
    )
    .expect("ledger");
    bookself_core::items::create(
        &f.conn,
        f.company.id,
        &bookself_core::items::NewItem {
            name: "Cement",
            unit: "bag",
            hsn: Some("2523"),
            gst_rate_bp: 2800,
            opening_qty: 0,
            opening_rate: 0,
        },
    )
    .expect("item");

    let first = find(&f, "cement");
    let second = find(&f, "cement");
    assert_eq!(first, second, "the same query twice gives the same list");
    assert_eq!(first.len(), 2);
    assert_eq!(
        first[0].kind,
        HitKind::Ledger,
        "the tie is settled the same way every keystroke"
    );
}
