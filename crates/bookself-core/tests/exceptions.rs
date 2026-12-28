//! The doctor's findings, read as a list (m75).
//!
//! `backup_integrity.rs` holds the checks themselves to their word -- a clean file passes, a
//! tampered voucher fails one check by name. This file holds the *rows*: one per hole, each
//! naming what it is about and the day a shop can open to go and look.

mod common;

use bookself_core::integrity::{self, Fault};
use common::{fixture, seed_demo};

#[test]
fn a_clean_file_has_nothing_to_list() {
    let f = fixture();
    seed_demo(&f);

    let findings = integrity::findings(&f.conn, Some(f.company.id)).expect("findings");
    assert!(
        findings.ok(),
        "the demo books should pass: {:?}",
        findings
            .checks
            .iter()
            .filter(|check| !check.ok)
            .collect::<Vec<_>>()
    );
    assert!(
        findings.exceptions.is_empty(),
        "nothing to list, got: {:?}",
        findings.exceptions
    );
    assert_eq!(findings.failed(), 0);
    assert!(findings.faults_found().is_empty());
    assert!(findings.checks.len() >= 7, "the seven checks are still run");
}

#[test]
fn a_tampered_voucher_is_one_row_on_the_day_it_was_written_on() {
    let f = fixture();
    seed_demo(&f);

    // Which voucher the corruption lands on, and the day it was written on.
    let (_, day): (i64, String) = f
        .conn
        .query_row(
            "SELECT v.id, v.date FROM voucher v
             JOIN voucher_entry e ON e.voucher_id = v.id
             WHERE e.id = (SELECT MIN(id) FROM voucher_entry)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("the first line's voucher");
    f.conn
        .execute(
            "UPDATE voucher_entry SET amount = amount + 1
             WHERE id = (SELECT MIN(id) FROM voucher_entry)",
            [],
        )
        .expect("tamper");

    let findings = integrity::findings(&f.conn, Some(f.company.id)).expect("findings");
    assert!(!findings.ok());
    let unbalanced = findings.of_fault(Fault::Unbalanced);
    assert_eq!(unbalanced.len(), 1, "one voucher, one row: {unbalanced:?}");
    let row = unbalanced[0];
    assert_eq!(row.day.as_deref(), Some(day.as_str()));
    assert_eq!(
        row.amount,
        Some(1),
        "the figure at stake is the paisa that went missing"
    );
    assert!(row.detail.contains("debits"), "got: {}", row.detail);
    assert!(
        row.opens_something(),
        "a voucher row is a door onto its day"
    );
    assert!(
        row.check == "Vouchers balance",
        "the row says which check found it"
    );
    // The company's own footing is off by the same paisa, so that check speaks too.
    assert_eq!(findings.of_fault(Fault::TrialBalance).len(), 1);
}

#[test]
fn a_voucher_with_no_lines_is_named_and_can_be_opened() {
    let f = fixture();
    seed_demo(&f);

    let (voucher_id, day): (i64, String) = f
        .conn
        .query_row(
            "SELECT id, date FROM voucher ORDER BY id LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("the first voucher");
    f.conn
        .execute(
            "DELETE FROM voucher_entry WHERE voucher_id = ?1",
            [voucher_id],
        )
        .expect("strip the lines");

    let findings = integrity::findings(&f.conn, Some(f.company.id)).expect("findings");
    let stubs = findings.of_fault(Fault::Stub);
    assert_eq!(stubs.len(), 1, "one voucher, one row: {stubs:?}");
    assert!(!stubs[0].label.is_empty(), "the row names the voucher");
    assert_eq!(stubs[0].day.as_deref(), Some(day.as_str()));
    assert!(
        stubs[0].detail.contains("0 line"),
        "it says how many are left: {}",
        stubs[0].detail
    );
    assert!(stubs[0].opens_something());
}

#[test]
fn a_shared_number_is_one_row_whichever_check_finds_it() {
    let f = fixture();
    seed_demo(&f);

    // The app's own schema makes a repeated number impossible -- UNIQUE (company_id,
    // voucher_type, number) -- so a file can only hold two vouchers with one number if that
    // constraint was lost: a table rebuilt by hand, or written by a build that predates it.
    // That is exactly the file this check exists for, so the test builds one.
    f.conn
        .pragma_update(None, "foreign_keys", "OFF")
        .expect("keys off");
    f.conn
        .execute_batch(
            "CREATE TABLE voucher_nounique (
                 id              INTEGER PRIMARY KEY,
                 company_id      INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
                 voucher_type    TEXT    NOT NULL,
                 number          TEXT    NOT NULL,
                 date            TEXT    NOT NULL,
                 narration       TEXT    NOT NULL DEFAULT '',
                 created_at      TEXT    NOT NULL,
                 cancelled_at    TEXT,
                 cancel_reason   TEXT,
                 discount_paise  INTEGER NOT NULL DEFAULT 0,
                 round_off_paise INTEGER NOT NULL DEFAULT 0,
                 party           TEXT,
                 billed_as       TEXT,
                 currency        TEXT,
                 fx_rate_micro   INTEGER NOT NULL DEFAULT 0,
                 fx_total        INTEGER NOT NULL DEFAULT 0
             );
             INSERT INTO voucher_nounique
                 (id, company_id, voucher_type, number, date, narration, created_at,
                  cancelled_at, cancel_reason, discount_paise, round_off_paise, party,
                  billed_as, currency, fx_rate_micro, fx_total)
             SELECT id, company_id, voucher_type, number, date, narration, created_at,
                    cancelled_at, cancel_reason, discount_paise, round_off_paise, party,
                    billed_as, currency, fx_rate_micro, fx_total
             FROM voucher;
             DROP TABLE voucher;
             ALTER TABLE voucher_nounique RENAME TO voucher;",
        )
        .expect("a file without the constraint");

    // A second voucher with the same type and number as the first: the numbering scheme the
    // app promises stops being trustworthy.
    let (_, number): (String, String) = f
        .conn
        .query_row(
            "SELECT voucher_type, number FROM voucher ORDER BY id LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("the first voucher");
    f.conn
        .execute(
            "INSERT INTO voucher (company_id, voucher_type, number, date, narration, created_at)
             SELECT company_id, voucher_type, number, date, narration, created_at
             FROM voucher ORDER BY id LIMIT 1",
            [],
        )
        .expect("a twin");
    f.conn
        .pragma_update(None, "foreign_keys", "ON")
        .expect("keys on");

    let findings = integrity::findings(&f.conn, Some(f.company.id)).expect("findings");
    let duplicates = findings.of_fault(Fault::Duplicate);
    assert_eq!(duplicates.len(), 1, "one number, one row: {duplicates:?}");
    assert!(
        duplicates[0].label.contains(&number),
        "the row names the number: {}",
        duplicates[0].label
    );
    assert!(
        duplicates[0].detail.contains('2'),
        "it says how many share it: {}",
        duplicates[0].detail
    );
    assert_eq!(duplicates[0].check, "Voucher numbers");
    assert!(
        duplicates[0].day.is_some(),
        "the row carries the day of the oldest one"
    );
}

#[test]
fn an_entry_whose_ledger_is_gone_is_named_and_dated() {
    let f = fixture();
    seed_demo(&f);

    let (voucher_id, day): (i64, String) = f
        .conn
        .query_row(
            "SELECT id, date FROM voucher ORDER BY id LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("the first voucher");
    // The ledger and the voucher both disappear from under the line. Foreign keys are held
    // off for the length of the corruption, which is exactly the accident this check is for.
    f.conn
        .pragma_update(None, "foreign_keys", "OFF")
        .expect("keys off");
    f.conn
        .execute("DELETE FROM ledger WHERE id IN (SELECT ledger_id FROM voucher_entry WHERE voucher_id = ?1)", [voucher_id])
        .expect("remove the ledgers");
    f.conn
        .pragma_update(None, "foreign_keys", "ON")
        .expect("keys on");

    let findings = integrity::findings(&f.conn, Some(f.company.id)).expect("findings");
    let orphans = findings.of_fault(Fault::OrphanEntry);
    assert!(!orphans.is_empty(), "the stripped lines are named");
    assert!(
        orphans
            .iter()
            .any(|row| row.day.as_deref() == Some(day.as_str())),
        "a line on that day carries the day of the voucher that is left: {orphans:?}"
    );
    assert!(
        orphans.iter().all(|row| row.detail.contains("ledger")),
        "each one says what is missing: {orphans:?}"
    );
}

#[test]
fn the_lines_and_the_rows_are_one_run() {
    let f = fixture();
    seed_demo(&f);
    f.conn
        .execute(
            "UPDATE voucher_entry SET amount = amount + 25
             WHERE id = (SELECT MIN(id) FROM voucher_entry)",
            [],
        )
        .expect("tamper");

    let findings = integrity::findings(&f.conn, Some(f.company.id)).expect("findings");
    let report = integrity::doctor(&f.conn, Some(f.company.id)).expect("doctor");
    let rows = integrity::exceptions(&f.conn, Some(f.company.id)).expect("exceptions");

    assert_eq!(
        report.checks.len(),
        findings.checks.len(),
        "the doctor answers with the lines of the same run"
    );
    assert!(
        report.summary().contains("failed"),
        "got: {}",
        report.summary()
    );
    assert_eq!(rows, findings.exceptions);
    assert!(rows.len() >= 2, "a tampered voucher is at least two rows");

    // The list is in the order a shop reads it: the broken things first, the numbers last.
    let ranks: Vec<usize> = rows
        .iter()
        .map(|row| {
            Fault::ALL
                .iter()
                .position(|fault| *fault == row.fault)
                .expect("every fault is in the list")
        })
        .collect();
    let mut sorted = ranks.clone();
    sorted.sort_unstable();
    assert_eq!(ranks, sorted, "the rows are ordered by kind");
}

#[test]
fn a_fault_reads_back_from_its_own_name() {
    for fault in Fault::ALL {
        assert_eq!(Fault::parse(fault.as_str()), Some(fault));
    }
    assert_eq!(Fault::parse("something else"), None);
}
