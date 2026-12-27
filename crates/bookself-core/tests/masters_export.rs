//! Masters out: the chart of accounts and its ledgers as a portable document.
//!
//! The point of this file is that somebody else can read it, so the tests here are about
//! what the document *says* -- names not ids, integers not floats, the same bytes every
//! time -- rather than about how it was assembled.

mod common;

use bookself_core::chart;
use bookself_core::ledger::{self, LedgerUpdate, NewLedger};
use bookself_core::masters::{Masters, FORMAT, VERSION};
use common::{fixture, FY_START};

#[test]
fn a_fresh_company_exports_its_whole_chart_and_its_default_ledgers() {
    let f = fixture();
    let document = Masters::read(&f.conn, &f.company).expect("masters");

    assert_eq!(document.groups.len(), chart::STANDARD_GROUPS.len());
    assert_eq!(document.ledgers.len(), chart::DEFAULT_LEDGERS.len());

    // The chart keeps the order it was seeded in, so the document reads like the chart.
    let first = &document.groups[0];
    assert_eq!(first.name, "Capital Account");
    assert_eq!(first.nature, "equity");
    assert_eq!(first.parent, None);

    let duties = document
        .groups
        .iter()
        .find(|group| group.name == "Duties & Taxes")
        .expect("duties group");
    assert_eq!(duties.parent.as_deref(), Some("Current Liabilities"));
    assert_eq!(duties.nature, "liability");

    // And every ledger carries the group it sits in, which is what makes the file
    // importable rather than just a list of names.
    for (name, group) in chart::DEFAULT_LEDGERS {
        let entry = document
            .ledgers
            .iter()
            .find(|entry| entry.name == *name)
            .unwrap_or_else(|| panic!("{name} missing"));
        assert_eq!(entry.group, *group, "{name} sits in the wrong group");
    }
}

#[test]
fn the_document_names_itself_and_its_version() {
    let f = fixture();
    let document = Masters::read(&f.conn, &f.company).expect("masters");

    assert_eq!(document.format, FORMAT);
    assert_eq!(document.version, VERSION);

    let json = document.to_json().expect("json");
    assert!(json.contains("\"format\": \"bookself.masters\""));
    assert!(json.contains("\"version\": 1"));
    // A person can read it: pretty printed, one field per line.
    assert!(json.lines().count() > 20);
}

#[test]
fn the_same_books_produce_the_same_bytes() {
    let f = fixture();
    let first = Masters::read(&f.conn, &f.company).expect("masters");
    let second = Masters::read(&f.conn, &f.company).expect("masters");

    // No timestamp, no id, no hash map in the way: two exports are comparable with `fc`.
    assert_eq!(first, second);
    assert_eq!(
        first.to_json().expect("json"),
        second.to_json().expect("json")
    );

    // Ledgers come out in name order, case-insensitively, so adding a ledger in March
    // does not reshuffle the file.
    let names: Vec<String> = first
        .ledgers
        .iter()
        .map(|entry| entry.name.to_lowercase())
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
}

#[test]
fn nothing_machine_specific_leaks_into_the_file() {
    let f = fixture();
    let json = Masters::read(&f.conn, &f.company)
        .expect("masters")
        .to_json()
        .expect("json");

    // Ids mean nothing on another install, so they are not in the file at all.
    assert!(!json.contains("\"id\""));
    assert!(!json.contains("company_id"));
    // What is in it: names a person recognises.
    assert!(json.contains("\"Cash\""));
    assert!(json.contains("\"Sundry Debtors\""));
    assert!(json.contains(&format!("\"fiscal_year_start\": \"{}\",", FY_START)));
}

#[test]
fn amounts_are_paise_and_the_gst_details_survive() {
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
    let entry = document
        .ledgers
        .iter()
        .find(|entry| entry.name == "Sharma & Sons")
        .expect("the new ledger");

    // 1,234.56 rupees, kept as the integer 123456: no float, no rupee symbol, no comma.
    assert_eq!(entry.opening_balance, 123_456);
    assert_eq!(entry.group, "Sundry Debtors");
    assert_eq!(entry.gstin.as_deref(), Some("08ABCDE1234F1Z5"));
    assert_eq!(entry.state_code.as_deref(), Some("08"));

    let json = document.to_json().expect("json");
    assert!(json.contains("\"opening_balance\": 123456"));
    assert!(json.contains("\"gstin\": \"08ABCDE1234F1Z5\""));
}

#[test]
fn a_renamed_ledger_travels_under_its_new_name() {
    let f = fixture();
    let cash = ledger::get(&f.conn, f.company.id, "Cash").expect("cash ledger");
    ledger::update(
        &f.conn,
        cash.id,
        &LedgerUpdate {
            name: Some("Petty Cash"),
            ..Default::default()
        },
    )
    .expect("rename");

    let document = Masters::read(&f.conn, &f.company).expect("masters");
    let names: Vec<&str> = document
        .ledgers
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert!(names.contains(&"Petty Cash"));
    assert!(!names.contains(&"Cash"));
    // The rename does not move the ledger out of its group.
    let entry = document
        .ledgers
        .iter()
        .find(|entry| entry.name == "Petty Cash")
        .expect("renamed ledger");
    assert_eq!(entry.group, "Cash-in-Hand");
}

#[test]
fn the_document_parses_back_and_refuses_strangers() {
    let f = fixture();
    let document = Masters::read(&f.conn, &f.company).expect("masters");
    let json = document.to_json().expect("json");

    // Round trip: what comes back is what went out.
    let back = Masters::from_json(&json).expect("parse");
    assert_eq!(back, document);
    assert_eq!(back.to_json().expect("json"), json);

    // A voucher export is not a masters file, whatever its fields look like.
    let other = json.replace(FORMAT, "bookself.reports");
    assert!(Masters::from_json(&other).is_err());

    // A newer version may carry fields this build would silently drop, so it is refused.
    let newer = json.replace("\"version\": 1", "\"version\": 2");
    assert!(Masters::from_json(&newer).is_err());

    // A ledger with nowhere to sit cannot be imported, so it is refused here, once.
    let homeless = json.replace("\"group\": \"Cash-in-Hand\"", "\"group\": \"\"");
    assert!(Masters::from_json(&homeless).is_err());

    assert_eq!(
        document.file_name("2026-12-27", "json"),
        "masters-2026-12-27.json"
    );
}
