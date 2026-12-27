//! The shop's own details: the lines that print at the top and the bottom of a bill.
//!
//! These live in the books, not in a settings file, so a `.db` carried to another machine
//! prints the same bill. The last test winds a file back to the version before these
//! columns existed and proves it gains them on open.

mod common;

use bookself_core::company::{self, BillDetails};
use bookself_core::{db, CompanyOptions};
use common::fixture;

#[test]
fn a_bill_header_is_stored_and_read_back() {
    let f = fixture();
    let updated = company::update_bill_details(
        &f.conn,
        f.company.id,
        &BillDetails {
            address: Some("  12, Johari Bazar\n Jaipur 302003  "),
            phone: Some(" +91 98290 12345 "),
            email: Some(" shop@example.com "),
            bill_footer: Some("Goods once sold will not be taken back."),
        },
    )
    .expect("details");

    // Trimmed, and the line break inside the address is kept: a shop's address is lines.
    assert_eq!(
        updated.address.as_deref(),
        Some("12, Johari Bazar\n Jaipur 302003")
    );
    assert_eq!(updated.phone.as_deref(), Some("+91 98290 12345"));
    assert_eq!(updated.email.as_deref(), Some("shop@example.com"));
    assert_eq!(
        updated.bill_footer.as_deref(),
        Some("Goods once sold will not be taken back.")
    );

    // And it is in the file, not just in the value that came back.
    let reread = company::get_by_id(&f.conn, f.company.id).expect("company");
    assert_eq!(reread, updated);
}

#[test]
fn none_leaves_a_field_alone_and_a_blank_clears_it() {
    let f = fixture();
    company::update_bill_details(
        &f.conn,
        f.company.id,
        &BillDetails {
            address: Some("12, Johari Bazar\nJaipur 302003"),
            phone: Some("0141 2361234"),
            email: Some("shop@example.com"),
            bill_footer: Some("Thank you."),
        },
    )
    .expect("details");

    // Only the phone changes; everything else is left as it was.
    let updated = company::update_bill_details(
        &f.conn,
        f.company.id,
        &BillDetails {
            phone: Some("9829012345"),
            ..BillDetails::default()
        },
    )
    .expect("phone only");
    assert_eq!(updated.phone.as_deref(), Some("9829012345"));
    assert_eq!(
        updated.address.as_deref(),
        Some("12, Johari Bazar\nJaipur 302003")
    );
    assert_eq!(updated.bill_footer.as_deref(), Some("Thank you."));

    // A blank clears: the footer goes, the email stays.
    let cleared = company::update_bill_details(
        &f.conn,
        f.company.id,
        &BillDetails {
            bill_footer: Some("   "),
            ..BillDetails::default()
        },
    )
    .expect("clear footer");
    assert!(cleared.bill_footer.is_none());
    assert_eq!(cleared.email.as_deref(), Some("shop@example.com"));
}

#[test]
fn an_email_has_to_look_like_one() {
    let f = fixture();
    for wrong in [
        "shop",
        "shop@",
        "@example.com",
        "shop@example",
        "sh op@example.com",
    ] {
        let outcome = company::update_bill_details(
            &f.conn,
            f.company.id,
            &BillDetails {
                email: Some(wrong),
                ..BillDetails::default()
            },
        );
        assert!(outcome.is_err(), "{wrong:?} should not be an email");
    }
    // Nothing was written by the refusals.
    let company_now = company::get_by_id(&f.conn, f.company.id).expect("company");
    assert!(company_now.email.is_none());
}

#[test]
fn a_phone_is_digits_and_the_marks_a_person_writes() {
    let f = fixture();
    for wrong in ["shop", "12345", "98290-1234x"] {
        let outcome = company::update_bill_details(
            &f.conn,
            f.company.id,
            &BillDetails {
                phone: Some(wrong),
                ..BillDetails::default()
            },
        );
        assert!(outcome.is_err(), "{wrong:?} should not be a phone");
    }
    // A landline with a STD code, and a mobile with +91, both pass.
    for right in ["0141 2361234", "+91 98290 12345", "(0141) 236-1234"] {
        let outcome = company::update_bill_details(
            &f.conn,
            f.company.id,
            &BillDetails {
                phone: Some(right),
                ..BillDetails::default()
            },
        );
        assert!(outcome.is_ok(), "{right:?} should be a phone");
    }
}

#[test]
fn the_details_belong_to_one_company() {
    let f = fixture();
    let other = company::create(&f.conn, "Second Shop", &CompanyOptions::default())
        .expect("second company");

    company::update_bill_details(
        &f.conn,
        f.company.id,
        &BillDetails {
            address: Some("12, Johari Bazar"),
            ..BillDetails::default()
        },
    )
    .expect("details");

    let first = company::get_by_id(&f.conn, f.company.id).expect("first");
    let second = company::get_by_id(&f.conn, other.id).expect("second");
    assert_eq!(first.address.as_deref(), Some("12, Johari Bazar"));
    assert!(second.address.is_none(), "the other shop has no address");
}

#[test]
fn an_older_books_file_gains_the_bill_columns() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("books.db");
    let conn = db::init(&path).expect("books");
    let shop = company::create(&conn, "Old Shop", &CompanyOptions::default()).expect("company");
    // Wind the file back to look like a 0.7.0 books file: a company with no bill header,
    // and the schema version that file carried.
    conn.execute_batch(
        "ALTER TABLE company DROP COLUMN address;
         ALTER TABLE company DROP COLUMN phone;
         ALTER TABLE company DROP COLUMN email;
         ALTER TABLE company DROP COLUMN bill_footer;
         PRAGMA user_version = 4;",
    )
    .expect("wind back");
    drop(conn);

    let conn = db::init(&path).expect("reopen");
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("version");
    assert_eq!(version, db::SCHEMA_VERSION);

    let survived = company::get_by_id(&conn, shop.id).expect("company");
    assert_eq!(survived.name, "Old Shop");
    assert!(survived.address.is_none());

    // And the carried-forward file takes the details: the columns are really there.
    let updated = company::update_bill_details(
        &conn,
        shop.id,
        &BillDetails {
            address: Some("12, Johari Bazar\nJaipur 302003"),
            bill_footer: Some("Thank you, please visit again."),
            ..BillDetails::default()
        },
    )
    .expect("details");
    assert!(updated.address.as_deref().unwrap_or("").contains("Jaipur"));
    assert!(updated.bill_footer.is_some());
}
