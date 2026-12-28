//! The edit log: every write the engine was willing to make leaves one line, and a refused
//! write leaves none. That second half is the whole point -- a log that records attempts is a
//! log nobody can trust.

mod common;

use bookself_core::editlog::{self, Action, Kind};
use bookself_core::items::{self, ItemUpdate, NewItem};
use bookself_core::ledger::{self, LedgerUpdate, NewLedger};
use bookself_core::voucher::{self, SaleInput};
use common::{fixture, Fixture, FY_START};

fn lines(f: &Fixture) -> Vec<editlog::Entry> {
    editlog::list(&f.conn, f.company.id, None, None, 0).expect("the log")
}

/// A new ledger, through the engine's own door.
fn a_ledger(f: &Fixture, name: &str, group: &str) -> bookself_core::Ledger {
    ledger::create(
        &f.conn,
        f.company.id,
        &NewLedger {
            name,
            group,
            opening: 0,
            gstin: None,
            state_code: None,
        },
    )
    .expect("ledger")
}

/// A new item.
fn an_item(f: &Fixture, name: &str) -> bookself_core::Item {
    items::create(
        &f.conn,
        f.company.id,
        &NewItem {
            name,
            unit: "kg",
            hsn: Some("7214"),
            gst_rate_bp: 1800,
            opening_qty: 0,
            opening_rate: 0,
        },
    )
    .expect("item")
}

/// A sale of 1,000 + 18%.
fn a_sale(f: &Fixture, party: &str) {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party,
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..SaleInput::default()
        },
    )
    .expect("sale");
}

#[test]
fn a_new_ledger_leaves_a_line_with_its_group() {
    let f = fixture();
    let before = editlog::count(&f.conn, f.company.id).expect("count");
    a_ledger(&f, "Ram Traders", "Sundry Debtors");

    let log = lines(&f);
    assert_eq!(log.len() as i64, before + 1);
    let newest = &log[0];
    assert_eq!(newest.kind, Kind::Ledger);
    assert_eq!(newest.action, Action::Created);
    assert_eq!(newest.label, "Ram Traders");
    assert_eq!(newest.detail, "group Sundry Debtors");
    assert_eq!(
        newest.day,
        bookself_core::dates::today(),
        "a line is filed under the business day it happened on"
    );
}

#[test]
fn an_altered_ledger_says_which_fields_moved() {
    let f = fixture();
    let ram = a_ledger(&f, "Ram Traders", "Sundry Debtors");
    let before = lines(&f).len();

    ledger::update(
        &f.conn,
        ram.id,
        &LedgerUpdate {
            name: Some("Ram Traders & Sons"),
            opening: Some(7_500),
            ..LedgerUpdate::default()
        },
    )
    .expect("updated");

    let log = lines(&f);
    assert_eq!(log.len(), before + 1);
    let newest = &log[0];
    assert_eq!(newest.action, Action::Altered);
    assert_eq!(newest.label, "Ram Traders & Sons");
    assert!(newest.detail.contains("name"), "detail: {}", newest.detail);
    assert!(
        newest.detail.contains("opening"),
        "detail: {}",
        newest.detail
    );
    assert!(
        !newest.detail.contains("group"),
        "a field nobody touched is not in the line: {}",
        newest.detail
    );
}

#[test]
fn a_write_that_changed_nothing_leaves_no_line() {
    let f = fixture();
    let ram = a_ledger(&f, "Ram Traders", "Sundry Debtors");
    let before = lines(&f).len();

    ledger::update(&f.conn, ram.id, &LedgerUpdate::default()).expect("updated");
    assert_eq!(lines(&f).len(), before, "nothing changed, nothing logged");
}

#[test]
fn a_rename_the_engine_refuses_leaves_no_trace() {
    let f = fixture();
    a_ledger(&f, "Ram Traders", "Sundry Debtors");
    let shyam = a_ledger(&f, "Shyam Stores", "Sundry Debtors");
    let before = lines(&f).len();

    let refused = ledger::update(
        &f.conn,
        shyam.id,
        &LedgerUpdate {
            name: Some("Ram Traders"),
            ..LedgerUpdate::default()
        },
    );
    assert!(refused.is_err(), "a duplicate name is refused");
    assert_eq!(
        lines(&f).len(),
        before,
        "a refused write is not a change and must not be a line"
    );
}

#[test]
fn deleting_an_unused_ledger_is_recorded() {
    let f = fixture();
    let ram = a_ledger(&f, "Ram Traders", "Sundry Debtors");
    ledger::delete(&f.conn, ram.id).expect("deleted");

    let log = lines(&f);
    let newest = &log[0];
    assert_eq!(newest.kind, Kind::Ledger);
    assert_eq!(newest.action, Action::Deleted);
    assert_eq!(newest.label, "Ram Traders");
}

#[test]
fn an_item_says_its_unit_and_its_hsn_when_it_arrives() {
    let f = fixture();
    an_item(&f, "MS Angle 40x40");
    let log = lines(&f);
    let newest = &log[0];
    assert_eq!(newest.kind, Kind::Item);
    assert_eq!(newest.action, Action::Created);
    assert_eq!(newest.detail, "unit kg, HSN 7214");
}

#[test]
fn retiring_an_item_is_an_alteration_that_says_so() {
    let f = fixture();
    let angle = an_item(&f, "MS Angle 40x40");
    items::update(
        &f.conn,
        angle.id,
        &ItemUpdate {
            is_active: Some(false),
            ..ItemUpdate::default()
        },
    )
    .expect("retired");

    let log = lines(&f);
    let newest = &log[0];
    assert_eq!(newest.action, Action::Altered);
    assert_eq!(newest.detail, "active -> retired");
}

#[test]
fn a_posted_voucher_is_logged_with_its_number_and_its_figure() {
    let f = fixture();
    a_sale(&f, "Ram Traders");

    let log = lines(&f);
    let posted = log
        .iter()
        .find(|line| line.kind == Kind::Voucher && line.action == Action::Created)
        .expect("the voucher line");
    assert_eq!(posted.label, "SAL-0001");
    assert!(
        posted.detail.contains(FY_START),
        "detail: {}",
        posted.detail
    );
    assert!(
        posted.detail.contains("1,180.00"),
        "the figure the bill moved is in the line: {}",
        posted.detail
    );
}

#[test]
fn the_party_ledger_a_bill_creates_is_logged_too() {
    let f = fixture();
    a_sale(&f, "Ram Traders");

    let created_ledger = lines(&f)
        .into_iter()
        .find(|line| line.kind == Kind::Ledger && line.label == "Ram Traders")
        .expect("the ledger the bill opened");
    assert_eq!(created_ledger.action, Action::Created);
}

#[test]
fn a_cancelled_voucher_keeps_the_reason_in_the_log() {
    let f = fixture();
    a_sale(&f, "Ram Traders");
    let posted = voucher::list(&f.conn, f.company.id, &voucher::VoucherFilter::default())
        .expect("vouchers")[0]
        .clone();
    voucher::cancel(&f.conn, posted.id, "typed twice").expect("cancelled");

    let log = lines(&f);
    let newest = &log[0];
    assert_eq!(newest.kind, Kind::Voucher);
    assert_eq!(newest.action, Action::Cancelled);
    assert_eq!(newest.label, posted.number);
    assert!(
        newest.detail.contains("typed twice"),
        "detail: {}",
        newest.detail
    );
}

#[test]
fn a_second_cancellation_is_refused_and_logged_once() {
    let f = fixture();
    a_sale(&f, "Ram Traders");
    let posted = voucher::list(&f.conn, f.company.id, &voucher::VoucherFilter::default())
        .expect("vouchers")[0]
        .clone();
    voucher::cancel(&f.conn, posted.id, "typed twice").expect("cancelled");
    let before = lines(&f).len();
    assert!(voucher::cancel(&f.conn, posted.id, "again").is_err());
    assert_eq!(lines(&f).len(), before);
}

#[test]
fn the_log_is_newest_first() {
    let f = fixture();
    a_ledger(&f, "First", "Sundry Debtors");
    a_ledger(&f, "Second", "Sundry Debtors");
    a_ledger(&f, "Third", "Sundry Debtors");

    let log = lines(&f);
    let labels: Vec<&str> = log.iter().map(|line| line.label.as_str()).collect();
    assert_eq!(labels, vec!["Third", "Second", "First"]);
}

#[test]
fn the_limit_bounds_the_list() {
    let f = fixture();
    for number in 0..5 {
        a_ledger(&f, &format!("Party {number}"), "Sundry Debtors");
    }
    let limited = editlog::list(&f.conn, f.company.id, None, None, 2).expect("the log");
    assert_eq!(limited.len(), 2);
}

#[test]
fn the_window_is_the_business_day() {
    let f = fixture();
    a_ledger(&f, "Ram Traders", "Sundry Debtors");

    let today = bookself_core::dates::today();
    let inside = editlog::list(&f.conn, f.company.id, Some(&today), Some(&today), 0).expect("log");
    assert_eq!(inside.len(), 1, "today's window holds today's line");

    let past = editlog::list(
        &f.conn,
        f.company.id,
        Some("2020-04-01"),
        Some("2020-04-30"),
        0,
    )
    .expect("log");
    assert!(past.is_empty(), "a window before the line holds nothing");

    let open = editlog::list(&f.conn, f.company.id, Some("   "), Some(""), 0).expect("log");
    assert_eq!(open.len(), 1, "blank ends are open ends, not empty windows");
}

#[test]
fn one_shop_s_log_is_not_another_shop_s() {
    let f = fixture();
    a_ledger(&f, "Ram Traders", "Sundry Debtors");

    let other = bookself_core::company::create(
        &f.conn,
        "Second Shop",
        &bookself_core::CompanyOptions::default(),
    )
    .expect("second company");
    assert_eq!(editlog::count(&f.conn, other.id).expect("count"), 0);
    assert!(editlog::list(&f.conn, other.id, None, None, 0)
        .expect("log")
        .is_empty());
}
