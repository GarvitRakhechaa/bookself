//! A party's phone, email and bank details (schema v21): stored on the ledger master,
//! checked like the shop's own contact details, and printed in the buyer block of a bill.
//!
//! Three things are proved here, and each has its own reason:
//!
//! * **Round trip and the blank rule.** The paper door writes what was typed (trimmed,
//!   IFSC upper case) and reads it back through the list the bill reads; a blank clears a
//!   field and `None` leaves it alone, the rule every other paper field follows.
//! * **A refusal writes nothing.** A phone that is not a phone, an email without an `@`,
//!   a five-digit account or a ten-character IFSC is refused -- and the values already
//!   stored stay stored, because a refused edit must not look like a saved one.
//! * **An older books file gains the columns** and keeps its ledgers, the v15 pattern.

mod common;

use bookself_core::bill::Bill;
use bookself_core::bill_html::{self, Labels};
use bookself_core::ledger::{self, NewLedger, PartyPaper};
use bookself_core::voucher::{self, SaleInput};
use bookself_core::{company, db, CompanyOptions};
use common::fixture;

fn a_party(f: &common::Fixture) -> bookself_core::Ledger {
    ledger::create(
        &f.conn,
        f.company.id,
        &NewLedger::new("Ram Traders", "Sundry Debtors"),
    )
    .expect("a party")
}

#[test]
fn a_partys_phone_email_and_bank_are_stored_and_read_back() {
    let f = fixture();
    let party = a_party(&f);
    assert_eq!(party.phone, None, "a new party has no phone yet");
    assert_eq!(party.bank_ifsc, None, "nor a bank block");

    let papered = ledger::set_party_paper(
        &f.conn,
        party.id,
        &PartyPaper {
            phone: Some("  +91 98290 12345  "),
            email: Some("  ram@traders.example "),
            bank_name: Some("State Bank of India"),
            bank_account: Some("50100234567890"),
            bank_ifsc: Some("sbin0123456"),
            ..PartyPaper::default()
        },
    )
    .expect("party paper");

    assert_eq!(papered.phone.as_deref(), Some("+91 98290 12345"), "trimmed");
    assert_eq!(papered.email.as_deref(), Some("ram@traders.example"));
    assert_eq!(papered.bank_name.as_deref(), Some("State Bank of India"));
    assert_eq!(papered.bank_account.as_deref(), Some("50100234567890"));
    assert_eq!(
        papered.bank_ifsc.as_deref(),
        Some("SBIN0123456"),
        "stored upper case, like a PAN"
    );

    // And the party is found again with them, through the list the bill reads.
    let listed = ledger::list(&f.conn, f.company.id, None).expect("ledgers");
    let found = listed
        .iter()
        .find(|row| row.name == "Ram Traders")
        .expect("the party, listed");
    assert_eq!(found.phone.as_deref(), Some("+91 98290 12345"));
    assert_eq!(found.bank_ifsc.as_deref(), Some("SBIN0123456"));
}

#[test]
fn a_blank_clears_a_contact_field_and_none_leaves_it_alone() {
    let f = fixture();
    let party = a_party(&f);
    ledger::set_party_paper(
        &f.conn,
        party.id,
        &PartyPaper {
            phone: Some("+91 98290 12345"),
            email: Some("ram@traders.example"),
            bank_account: Some("50100234567890"),
            ..PartyPaper::default()
        },
    )
    .expect("first write");

    let cleared = ledger::set_party_paper(
        &f.conn,
        party.id,
        &PartyPaper {
            phone: Some(""),
            ..PartyPaper::default()
        },
    )
    .expect("clear the phone");

    assert_eq!(cleared.phone, None, "a blank clears");
    assert_eq!(
        cleared.email.as_deref(),
        Some("ram@traders.example"),
        "None keeps what was there"
    );
    assert_eq!(cleared.bank_account.as_deref(), Some("50100234567890"));
}

#[test]
fn a_bad_phone_email_account_or_ifsc_is_refused_and_nothing_is_written() {
    let f = fixture();
    let party = a_party(&f);
    ledger::set_party_paper(
        &f.conn,
        party.id,
        &PartyPaper {
            phone: Some("+91 98290 12345"),
            email: Some("ram@traders.example"),
            bank_account: Some("50100234567890"),
            bank_ifsc: Some("SBIN0123456"),
            ..PartyPaper::default()
        },
    )
    .expect("first write");

    for paper in [
        PartyPaper {
            phone: Some("not a phone"),
            ..PartyPaper::default()
        },
        PartyPaper {
            email: Some("not-an-email"),
            ..PartyPaper::default()
        },
        PartyPaper {
            bank_account: Some("12345"),
            ..PartyPaper::default()
        },
        PartyPaper {
            bank_ifsc: Some("SBIN012345"),
            ..PartyPaper::default()
        },
    ] {
        assert!(
            ledger::set_party_paper(&f.conn, party.id, &paper).is_err(),
            "a bad contact detail is refused: {paper:?}"
        );
    }

    let kept = ledger::get(&f.conn, f.company.id, "Ram Traders").expect("the party");
    assert_eq!(kept.phone.as_deref(), Some("+91 98290 12345"));
    assert_eq!(kept.email.as_deref(), Some("ram@traders.example"));
    assert_eq!(kept.bank_account.as_deref(), Some("50100234567890"));
    assert_eq!(kept.bank_ifsc.as_deref(), Some("SBIN0123456"));
}

#[test]
fn the_bill_prints_the_partys_phone_email_and_bank() {
    let f = fixture();
    let sold = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            date: Some("2026-12-24"),
            party: "Ram Traders",
            taxable: 100_000,
            ..SaleInput::default()
        },
    )
    .expect("a sale");
    let party = ledger::find(&f.conn, f.company.id, "Ram Traders")
        .expect("find")
        .expect("the party the sale made");
    ledger::set_party_paper(
        &f.conn,
        party.id,
        &PartyPaper {
            phone: Some("+91 98290 12345"),
            email: Some("ram@traders.example"),
            bank_name: Some("State Bank of India"),
            bank_account: Some("50100234567890"),
            bank_ifsc: Some("SBIN0123456"),
            ..PartyPaper::default()
        },
    )
    .expect("party paper");

    let bill = Bill::build(&f.conn, &f.company, sold.voucher.id).expect("bill");
    assert_eq!(bill.buyer.phone.as_deref(), Some("+91 98290 12345"));
    assert_eq!(bill.buyer.bank_ifsc.as_deref(), Some("SBIN0123456"));

    let html = bill_html::to_html(&bill, &Labels::english());
    assert!(html.contains("+91 98290 12345"), "the phone prints");
    assert!(html.contains("ram@traders.example"), "the email prints");
    assert!(html.contains("State Bank of India"), "the bank prints");
    assert!(html.contains("50100234567890"), "the account prints");
    assert!(html.contains("SBIN0123456"), "the IFSC prints");
}

#[test]
fn an_older_books_file_gains_the_party_contact_columns() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("books.db");
    let conn = db::init(&path).expect("books");
    let shop = company::create(&conn, "Old Shop", &CompanyOptions::default()).expect("company");
    let party = ledger::create(
        &conn,
        shop.id,
        &NewLedger::new("Ram Traders", "Sundry Debtors"),
    )
    .expect("a party");
    // Wind the file back to schema v20: the five columns do not exist.
    conn.execute_batch(
        "ALTER TABLE ledger DROP COLUMN phone;
         ALTER TABLE ledger DROP COLUMN email;
         ALTER TABLE ledger DROP COLUMN bank_name;
         ALTER TABLE ledger DROP COLUMN bank_account;
         ALTER TABLE ledger DROP COLUMN bank_ifsc;
         PRAGMA user_version = 20;",
    )
    .expect("wind back");
    drop(conn);

    let conn = db::init(&path).expect("reopen");
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("version");
    assert_eq!(version, db::SCHEMA_VERSION);

    // The ledger written before the columns is still there, with none of them filled in.
    let kept = ledger::get(&conn, shop.id, "Ram Traders").expect("the party");
    assert_eq!(kept.id, party.id);
    assert_eq!(kept.phone, None);

    // And the carried-forward file takes the new fields.
    let papered = ledger::set_party_paper(
        &conn,
        party.id,
        &PartyPaper {
            phone: Some("+91 98290 12345"),
            bank_ifsc: Some("sbin0123456"),
            ..PartyPaper::default()
        },
    )
    .expect("party paper");
    assert_eq!(papered.phone.as_deref(), Some("+91 98290 12345"));
    assert_eq!(papered.bank_ifsc.as_deref(), Some("SBIN0123456"));
}
