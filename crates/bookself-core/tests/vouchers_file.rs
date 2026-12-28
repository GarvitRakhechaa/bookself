//! Vouchers out and back in: `bookself.vouchers`.
//!
//! The promise is exactness. A voucher that leaves the books and comes back should be the
//! same voucher -- same number, same date, same legs to the paisa, same goods, same
//! cancellation -- because a migration that "recalculates" is a migration that changes what
//! the shop earned. These tests hold that promise apart from the things the file deliberately
//! does not carry, and they hold the import to the engine's rules.

mod common;

use bookself_core::items::{self, NewItem};
use bookself_core::stock::{self, NewLine};
use bookself_core::voucher::{self, Discount, DocumentInput, JournalInput, SaleInput};
use bookself_core::vouchers::{self, Vouchers, FORMAT};
use bookself_core::VoucherType;
use common::{fixture, seed_demo, Fixture, FY_START};
use rusqlite::Connection;

/// One item on the shelf: 100 kg of sugar at 45.00.
fn an_item(f: &Fixture) {
    items::create(
        &f.conn,
        f.company.id,
        &NewItem {
            unit: "kg",
            hsn: Some("1701"),
            gst_rate_bp: 1800,
            opening_qty: 100_000,
            opening_rate: 4_500,
            ..NewItem::new("Sugar 1kg")
        },
    )
    .expect("item");
}

fn sugar() -> NewLine<'static> {
    NewLine::new("Sugar 1kg", 2_000, 4_500)
}

/// A bill with a discount and a round-off, so the two columns have something to carry.
fn a_discounted_bill(f: &Fixture) -> String {
    an_item(f);
    voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 9_000,
            gst_rate_bp: 1800,
            discount: Discount::Percent(500),
            round_off: true,
            narration: "Sugar with 5 percent off",
            ..SaleInput::default()
        },
        &[sugar()],
    )
    .expect("sale")
    .voucher
    .number
}

/// The same shop's second install: same name, state and year, its own empty books.
fn second_install() -> Fixture {
    fixture()
}

fn exported(f: &Fixture) -> String {
    Vouchers::read(&f.conn, &f.company)
        .expect("vouchers")
        .to_json()
        .expect("json")
}

fn imported(target: &Fixture, json: &str) -> vouchers::ImportOutcome {
    let document = Vouchers::from_json(json).expect("a vouchers file");
    vouchers::import(&target.conn, &target.company, &document).expect("import")
}

/// A migration is **two files and in this order**: the vocabulary first, then the
/// transactions. A voucher names ledgers and items, so the names have to exist before the
/// vouchers that use them -- which is why `import` refuses a file whose names are unknown
/// rather than inventing an account behind the shopkeeper's back.
fn migrate(source: &Fixture, target: &Fixture) -> vouchers::ImportOutcome {
    let masters =
        bookself_core::masters::Masters::read(&source.conn, &source.company).expect("masters");
    bookself_core::masters::import(&target.conn, &target.company, &masters).expect("masters in");
    imported(target, &exported(source))
}

/// The vouchers on both sides are the same voucher: header, legs and goods.
fn same_voucher(source: &Connection, source_company: i64, target: &Fixture, number: &str) {
    let a = voucher::get_by_number(source, source_company, number).expect("source voucher");
    let b =
        voucher::get_by_number(&target.conn, target.company.id, number).expect("target voucher");

    assert_eq!(a.voucher_type, b.voucher_type, "{number}");
    assert_eq!(a.date, b.date, "{number}");
    assert_eq!(a.narration, b.narration, "{number}");
    assert_eq!(a.total(), b.total(), "{number}");

    let mut left: Vec<(String, String, i64)> = a
        .entries
        .iter()
        .map(|entry| {
            (
                entry.ledger_name.clone(),
                entry.side.as_str().to_string(),
                entry.amount,
            )
        })
        .collect();
    let mut right: Vec<(String, String, i64)> = b
        .entries
        .iter()
        .map(|entry| {
            (
                entry.ledger_name.clone(),
                entry.side.as_str().to_string(),
                entry.amount,
            )
        })
        .collect();
    left.sort();
    right.sort();
    assert_eq!(left, right, "{number}: the legs");

    let mut goods_left: Vec<(String, i64, i64, i64)> = stock::lines_of(source, a.id)
        .expect("lines")
        .iter()
        .map(|line| {
            (
                line.item_name.clone(),
                line.quantity,
                line.rate,
                line.amount,
            )
        })
        .collect();
    let mut goods_right: Vec<(String, i64, i64, i64)> = stock::lines_of(&target.conn, b.id)
        .expect("lines")
        .iter()
        .map(|line| {
            (
                line.item_name.clone(),
                line.quantity,
                line.rate,
                line.amount,
            )
        })
        .collect();
    goods_left.sort();
    goods_right.sort();
    assert_eq!(goods_left, goods_right, "{number}: the goods");
}

#[test]
fn the_file_carries_every_voucher_by_name_and_carries_no_ids() {
    let f = fixture();
    seed_demo(&f);
    a_discounted_bill(&f);

    let document = Vouchers::read(&f.conn, &f.company).expect("vouchers");
    assert_eq!(
        document.vouchers.len(),
        8,
        "seven from the demo, one bill with goods"
    );

    let json = document.to_json().expect("json");
    assert!(json.contains(FORMAT));
    assert!(!json.contains("\"id\""), "names, never ids");
    assert!(!json.contains("ledger_id"));
    assert!(!json.contains("item_id"));
    assert!(json.contains("\"SAL-"), "the number series travels: {json}");
    // A leg says which ledger and which side, in words.
    assert!(json.contains("\"side\": \"debit\""));
    assert!(json.contains("\"ledger\": \"Cash\""));

    // The bill's goods are on the file, unsigned: the voucher type says which way they went.
    let bill = document
        .vouchers
        .iter()
        .find(|posted| posted.voucher_type == "sale" && !posted.items.is_empty())
        .expect("the bill");
    assert_eq!(bill.items[0].item, "Sugar 1kg");
    assert_eq!(bill.items[0].quantity, 2_000);
    assert_eq!(bill.items[0].rate, 4_500);
    assert_eq!(bill.items[0].amount, 9_000);
}

#[test]
fn a_round_trip_rebuilds_the_books_paisa_for_paisa() {
    let f = fixture();
    seed_demo(&f);
    a_discounted_bill(&f);
    let json = exported(&f);

    let target = second_install();
    let outcome = migrate(&f, &target);
    assert!(outcome.documents_left == 0);
    assert_eq!(outcome.vouchers_imported, 8);
    assert_eq!(outcome.cancelled_imported, 0);

    for voucher in &Vouchers::from_json(&json).expect("file").vouchers {
        same_voucher(&f.conn, f.company.id, &target, &voucher.number);
    }
}

#[test]
fn a_bill_keeps_its_discount_and_its_round_off_on_the_way_back() {
    let f = fixture();
    let number = a_discounted_bill(&f);
    let source = voucher::get_by_number(&f.conn, f.company.id, &number).expect("bill");
    let adjust = voucher::adjust_of(&f.conn, source.id).expect("adjust");
    assert!(
        adjust.discount > 0 && adjust.round_off != 0,
        "the bill did both"
    );

    let target = second_install();
    migrate(&f, &target);

    let rebuilt = voucher::get_by_number(&target.conn, target.company.id, &number).expect("bill");
    assert_eq!(
        voucher::adjust_of(&target.conn, rebuilt.id).expect("adjust"),
        adjust
    );
    // And the round-off leg is on the books once, not twice.
    let legs = rebuilt
        .entries
        .iter()
        .filter(|entry| entry.ledger_name == "Round Off")
        .count();
    assert_eq!(legs, 1);
}

#[test]
fn documents_are_reported_and_left_behind() {
    let f = fixture();
    an_item(&f);
    voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            narration: "Goods sent ahead of the bill",
            number: None,
        },
        &[sugar()],
    )
    .expect("challan");

    let target = second_install();
    let outcome = migrate(&f, &target);
    assert_eq!(outcome.documents_left, 1);
    assert_eq!(outcome.vouchers_imported, 0);
    assert_eq!(
        voucher::count(&target.conn, target.company.id).expect("count"),
        0,
        "a document holds no money, so there is nothing to carry"
    );
}

#[test]
fn a_cancelled_voucher_arrives_cancelled_with_its_reason() {
    let f = fixture();
    let posted = voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Bank",
            credit: "Cash",
            amount: 800_000,
            date: Some(FY_START),
            narration: "Rent for April",
            number: None,
        },
    )
    .expect("journal");
    voucher::cancel(&f.conn, posted.voucher.id, "wrong month").expect("cancel");

    let target = second_install();
    let outcome = migrate(&f, &target);
    assert_eq!(outcome.cancelled_imported, 1);
    assert_eq!(outcome.vouchers_imported, 0);

    let rebuilt = voucher::get_by_number(&target.conn, target.company.id, &posted.voucher.number)
        .expect("journal");
    assert!(rebuilt.is_cancelled());
    assert_eq!(rebuilt.cancel_reason_text(), "wrong month");
    assert_eq!(
        voucher::count_cancelled(&target.conn, target.company.id).expect("count"),
        1,
        "the audit trail travels with the books"
    );
}

#[test]
fn a_second_import_is_refused_because_the_books_are_not_empty() {
    let f = fixture();
    seed_demo(&f);
    let json = exported(&f);

    let target = second_install();
    migrate(&f, &target);
    let document = Vouchers::from_json(&json).expect("file");
    let refused = vouchers::import(&target.conn, &target.company, &document).expect_err("refused");
    assert!(refused.to_string().contains("empty books"), "{refused}");
}

#[test]
fn an_item_line_that_does_not_add_up_is_refused_and_writes_nothing() {
    let f = fixture();
    a_discounted_bill(&f);
    let mut document = Vouchers::read(&f.conn, &f.company).expect("vouchers");
    let bill = document
        .vouchers
        .iter_mut()
        .find(|posted| !posted.items.is_empty())
        .expect("bill");
    bill.items[0].amount += 1; // a paisa the shelf cannot explain

    let target = second_install();
    let refused = vouchers::import(&target.conn, &target.company, &document).expect_err("refused");
    assert!(refused.to_string().contains("make them agree"), "{refused}");
    assert_eq!(
        voucher::count(&target.conn, target.company.id).expect("count"),
        0,
        "all or nothing"
    );
}

#[test]
fn a_masters_file_is_not_a_vouchers_file() {
    let f = fixture();
    let masters = bookself_core::masters::Masters::read(&f.conn, &f.company)
        .expect("masters")
        .to_json()
        .expect("json");
    let refused = Vouchers::from_json(&masters).expect_err("refused");
    assert!(
        refused.to_string().contains("not a vouchers file"),
        "{refused}"
    );
    // And the window can tell the two apart without guessing.
    assert_eq!(
        vouchers::format_of(&masters).expect("format"),
        bookself_core::masters::FORMAT
    );
}

#[test]
fn vouchers_before_the_masters_are_refused_by_name() {
    let f = fixture();
    a_discounted_bill(&f); // creates the party ledger "Ram Traders" on the way
    let json = exported(&f);

    // The transactions without the vocabulary: the engine will not invent an account.
    let target = second_install();
    let document = Vouchers::from_json(&json).expect("file");
    let refused = vouchers::import(&target.conn, &target.company, &document).expect_err("refused");
    let message = refused.to_string();
    assert!(message.contains("masters file first"), "{message}");
    assert!(message.contains("Ram Traders"), "{message}");
    assert_eq!(
        voucher::count(&target.conn, target.company.id).expect("count"),
        0,
        "and nothing was written"
    );

    // With the vocabulary first, the same file comes in.
    let outcome = migrate(&f, &target);
    assert_eq!(outcome.vouchers_imported, 1);
}

#[test]
fn the_wrong_shop_is_refused() {
    let f = fixture();
    seed_demo(&f);
    let json = exported(&f);

    // Same database shape, a different shop: a different name and no state code.
    let other = common::fixture_without_state();
    let document = Vouchers::from_json(&json).expect("file");
    let refused = vouchers::import(&other.conn, &other.company, &document).expect_err("refused");
    assert!(refused.to_string().contains("is for"), "{refused}");
}
