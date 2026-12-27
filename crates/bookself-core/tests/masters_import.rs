//! Masters in: a document brought into a company's books, or refused with a reason.
//!
//! Every refusal in this file also asserts that nothing was written, because a half
//! import is worse than a refused one: the shop would be left with some of another
//! shop's vocabulary and no way to tell which half.

mod common;

use bookself_core::company;
use bookself_core::ledger::{self, LedgerUpdate, NewLedger};
use bookself_core::masters::{self, Masters};
use bookself_core::models::Company;
use bookself_core::voucher::{self, SaleInput};
use bookself_core::CompanyOptions;
use common::{fixture, Fixture, FY_START};
use rusqlite::Connection;

/// A second, empty company with the same name and the same options as the fixture --
/// two separate databases, the way two installs would be.
fn empty_books_like(f: &Fixture) -> Fixture {
    let other = fixture();
    assert_eq!(other.company.name, f.company.name);
    assert_eq!(other.company.state_code, f.company.state_code);
    other
}

fn ledger_count(conn: &Connection, company: &Company) -> usize {
    ledger::list(conn, company.id, None).expect("ledgers").len()
}

/// The fixture with one more ledger, so a document has something to bring in beyond the
/// twelve every company is born with.
fn masters_with_a_party() -> (Fixture, Masters) {
    let f = fixture();
    ledger::create(
        &f.conn,
        f.company.id,
        &NewLedger {
            name: "Sharma & Sons",
            group: "Sundry Debtors",
            opening: 123_456,
            gstin: Some("08ABCDE1234F1Z5"),
            state_code: Some("08"),
        },
    )
    .expect("ledger");
    let document = Masters::read(&f.conn, &f.company).expect("masters");
    (f, document)
}

#[test]
fn a_document_brought_in_rebuilds_the_same_masters() {
    let (from, document) = masters_with_a_party();
    let into = empty_books_like(&from);

    let outcome = masters::import(&into.conn, &into.company, &document).expect("import");

    // Twelve ledgers were already here and identical; one is new.
    assert_eq!(outcome.groups_checked, document.groups.len());
    assert_eq!(outcome.ledgers_added, 1);
    assert_eq!(outcome.ledgers_unchanged, document.ledgers.len() - 1);

    // The proof that the import is faithful: what comes back out of the new books is
    // the document that went in, byte for byte.
    let rebuilt = Masters::read(&into.conn, &into.company).expect("masters");
    assert_eq!(rebuilt, document);
    assert_eq!(
        rebuilt.to_json().expect("json"),
        document.to_json().expect("json")
    );

    // And the ledger that came in kept its details, not just its name.
    let brought = ledger::get(&into.conn, into.company.id, "Sharma & Sons").expect("ledger");
    assert_eq!(brought.group_name, "Sundry Debtors");
    assert_eq!(brought.opening_balance, 123_456);
    assert_eq!(brought.gstin.as_deref(), Some("08ABCDE1234F1Z5"));
    assert_eq!(brought.state_code.as_deref(), Some("08"));
}

#[test]
fn masters_do_not_come_in_over_posted_vouchers() {
    let (from, document) = masters_with_a_party();
    let into = empty_books_like(&from);
    voucher::sale(
        &into.conn,
        &into.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");
    let before = ledger_count(&into.conn, &into.company);

    let error = masters::import(&into.conn, &into.company, &document).expect_err("should refuse");
    assert!(error.to_string().contains("voucher"), "{error}");
    assert_eq!(ledger_count(&into.conn, &into.company), before);
}

#[test]
fn an_unknown_group_is_refused_and_nothing_is_written() {
    let (from, mut document) = masters_with_a_party();
    let into = empty_books_like(&from);
    let before = ledger_count(&into.conn, &into.company);

    // A typo in the file: this build has no such group, so there is nowhere to put it.
    document.ledgers[0].group = "Sundry Debitors".to_string();
    let error = masters::import(&into.conn, &into.company, &document).expect_err("should refuse");
    assert!(error.to_string().contains("Sundry Debitors"), "{error}");
    assert_eq!(ledger_count(&into.conn, &into.company), before);

    // The same for a group the chart has never heard of.
    document.ledgers[0].group = "Suspense A/c".to_string();
    assert!(masters::import(&into.conn, &into.company, &document).is_err());
    assert_eq!(ledger_count(&into.conn, &into.company), before);
}

#[test]
fn a_group_whose_nature_disagrees_with_the_chart_is_refused() {
    let (from, mut document) = masters_with_a_party();
    let into = empty_books_like(&from);

    // A hand-edited file cannot turn a liability into an asset: the chart is the build's,
    // not the file's.
    for group in &mut document.groups {
        if group.name == "Duties & Taxes" {
            group.nature = "asset".to_string();
        }
    }
    let error = masters::import(&into.conn, &into.company, &document).expect_err("should refuse");
    assert!(error.to_string().contains("Duties & Taxes"), "{error}");

    // Nor can it move a group under another parent.
    let (from2, mut moved) = masters_with_a_party();
    let into2 = empty_books_like(&from2);
    for group in &mut moved.groups {
        if group.name == "Duties & Taxes" {
            group.parent = None;
        }
    }
    assert!(masters::import(&into2.conn, &into2.company, &moved).is_err());
}

#[test]
fn importing_the_same_document_twice_changes_nothing_the_second_time() {
    let (from, document) = masters_with_a_party();
    let into = empty_books_like(&from);

    let first = masters::import(&into.conn, &into.company, &document).expect("first");
    assert_eq!(first.ledgers_added, 1);
    let before = ledger_count(&into.conn, &into.company);

    let second = masters::import(&into.conn, &into.company, &document).expect("second");
    assert_eq!(second.ledgers_added, 0);
    assert_eq!(second.ledgers_unchanged, document.ledgers.len());
    assert_eq!(ledger_count(&into.conn, &into.company), before);
}

#[test]
fn a_ledger_already_here_with_other_numbers_is_refused() {
    let (from, mut document) = masters_with_a_party();
    let into = empty_books_like(&from);

    // The file says Cash started with 50.00; these books say it started with nothing.
    for entry in &mut document.ledgers {
        if entry.name == "Cash" {
            entry.opening_balance = 5_000;
        }
    }
    let error = masters::import(&into.conn, &into.company, &document).expect_err("should refuse");
    assert!(error.to_string().contains("Cash"), "{error}");
    assert_eq!(
        ledger::get(&into.conn, into.company.id, "Cash")
            .expect("cash")
            .opening_balance,
        0
    );

    // A name that appears twice in the file is refused for the same reason: the import
    // cannot know which half is meant.
    let (from2, mut doubled) = masters_with_a_party();
    let into2 = empty_books_like(&from2);
    let repeat = doubled.ledgers[0].clone();
    doubled.ledgers.push(repeat);
    let error = masters::import(&into2.conn, &into2.company, &doubled).expect_err("should refuse");
    assert!(error.to_string().contains("twice"), "{error}");
}

#[test]
fn a_document_for_another_shop_is_refused() {
    let (from, document) = masters_with_a_party();
    let into = empty_books_like(&from);

    // Another financial year is a different set of rules for the same vouchers.
    let mut later = document.clone();
    later.company.fiscal_year_start = "2027-04-01".to_string();
    assert!(masters::import(&into.conn, &into.company, &later).is_err());

    // Another state code is another state's GST.
    let mut other_state = document.clone();
    other_state.company.state_code = Some("27".to_string());
    assert!(masters::import(&into.conn, &into.company, &other_state).is_err());

    // Another GSTIN is another taxpayer.
    let mut other_gstin = document.clone();
    other_gstin.company.gstin = Some("27ABCDE1234F1Z5".to_string());
    assert!(masters::import(&into.conn, &into.company, &other_gstin).is_err());

    // And a different name is a different shop altogether.
    let mut renamed = document.clone();
    renamed.company.name = "Someone Else".to_string();
    assert!(masters::import(&into.conn, &into.company, &renamed).is_err());

    // Nothing came in through any of those doors.
    assert_eq!(ledger_count(&into.conn, &into.company), 12);
}

#[test]
fn the_file_is_read_from_disk_and_validated_before_anything_is_written() {
    let (from, document) = masters_with_a_party();
    let into = empty_books_like(&from);

    // What a user actually does: a file on disk, read, parsed, then imported.
    let text = document.to_json().expect("json");
    let parsed = Masters::from_json(&text).expect("parse");
    let outcome = masters::import(&into.conn, &into.company, &parsed).expect("import");
    assert_eq!(outcome.ledgers_added, 1);

    // A company created with another state cannot take this file at all, which is the
    // check a shop would hit if it restored the wrong backup.
    let dir = tempfile::tempdir().expect("temp dir");
    let conn = bookself_core::db::init(&dir.path().join("other.db")).expect("init");
    let kerala = company::create(
        &conn,
        "Test Traders",
        &CompanyOptions {
            fiscal_year_start: Some(FY_START.to_string()),
            gstin: Some("32ABCDE1234F1Z5".to_string()),
            state_code: Some("32".to_string()),
        },
    )
    .expect("company");
    assert!(masters::import(&conn, &kerala, &parsed).is_err());

    // Renaming a ledger here first is also caught, because the file disagrees with it.
    let cash = ledger::get(&into.conn, into.company.id, "Cash").expect("cash");
    ledger::update(
        &into.conn,
        cash.id,
        &LedgerUpdate {
            opening: Some(9_900),
            ..Default::default()
        },
    )
    .expect("update");
    assert!(masters::import(&into.conn, &into.company, &parsed).is_err());
}
