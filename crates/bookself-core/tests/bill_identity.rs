//! The block a Tally-style tax invoice carries above the goods, and the letterhead that goes
//! with it: stored, read back, and validated by the engine.
//!
//! Three things are proved here, and each has its own reason:
//!
//! * **The letterhead and the party's paper survive a round trip** -- the tagline, the PAN, the
//!   bank block, the numbered terms, and on a party an address, a ship-to address and a PAN.
//!   They are what prints on the paper, so a value that silently does not come back is a bill
//!   that prints blanks.
//! * **The bill details belong to a voucher and are refused without one.** They are a row keyed
//!   by the voucher, so writing them against nothing is a row nobody can print.
//! * **An older books file gains the columns.** A file from before these fields existed has no
//!   tagline and no bank block; it opens, keeps its vouchers, and takes the new fields.

mod common;

use bookself_core::bill_details::{self, BillDetails};
use bookself_core::company::{self, Letterhead};
use bookself_core::ledger::{self, NewLedger, PartyPaper};
use bookself_core::voucher::{self, SaleInput};
use bookself_core::{db, CompanyOptions};
use common::fixture;

/// One sale through the engine, so the bill details have a voucher to hang on.
fn a_sale(f: &common::Fixture) -> i64 {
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
    sold.voucher.id
}

#[test]
fn the_letterhead_is_stored_and_read_back() {
    let f = fixture();
    let letter = company::update_letterhead(
        &f.conn,
        f.company.id,
        &Letterhead {
            tagline: Some("  Stockist and supplier of steel tubes and pipes  "),
            pan: Some("  dvkpk5313b "),
            bank_name: Some("IDBI Bank"),
            bank_account: Some("1577102000023302"),
            bank_ifsc: Some("IBKL0000157"),
            bank_branch: Some("Vasai (East)"),
            terms: Some(concat!(
                "1. Goods once sold will not be taken back.",
                "\n2. Interest at 18% after the due date."
            )),
        },
    )
    .expect("letterhead");

    assert_eq!(
        letter.tagline.as_deref(),
        Some("Stockist and supplier of steel tubes and pipes")
    );
    // A PAN is stored the way every form of it is written, and a blank one clears it.
    assert_eq!(letter.pan.as_deref(), Some("DVKPK5313B"));
    assert_eq!(letter.bank_name.as_deref(), Some("IDBI Bank"));
    assert_eq!(letter.bank_account.as_deref(), Some("1577102000023302"));
    assert_eq!(letter.bank_ifsc.as_deref(), Some("IBKL0000157"));
    assert_eq!(letter.bank_branch.as_deref(), Some("Vasai (East)"));
    assert!(letter
        .terms
        .as_deref()
        .unwrap_or("")
        .contains("Interest at 18%"));

    // In the file, not just in the value that came back.
    let again = company::get_by_id(&f.conn, f.company.id).expect("company");
    assert_eq!(again.pan.as_deref(), Some("DVKPK5313B"));
    assert_eq!(again.bank_ifsc.as_deref(), Some("IBKL0000157"));

    // `None` leaves a field alone; a blank clears it.
    let kept = company::update_letterhead(
        &f.conn,
        f.company.id,
        &Letterhead {
            tagline: None,
            bank_branch: Some("   "),
            ..Letterhead::default()
        },
    )
    .expect("kept");
    assert_eq!(
        kept.tagline.as_deref(),
        Some("Stockist and supplier of steel tubes and pipes"),
        "None keeps what was there"
    );
    assert_eq!(kept.bank_branch, None, "a blank clears the field");
}

#[test]
fn a_pan_that_is_not_a_pan_is_refused_and_nothing_is_written() {
    let f = fixture();
    let refused = company::update_letterhead(
        &f.conn,
        f.company.id,
        &Letterhead {
            pan: Some("12ABCDE345"),
            ..Letterhead::default()
        },
    )
    .expect_err("not a PAN");
    assert!(refused.to_string().contains("PAN"), "{refused}");
    assert_eq!(
        company::get_by_id(&f.conn, f.company.id)
            .expect("company")
            .pan,
        None
    );
}

#[test]
fn a_partys_address_ship_to_and_pan_are_stored_and_printed_where_they_belong() {
    let f = fixture();
    let party = ledger::create(
        &f.conn,
        f.company.id,
        &NewLedger::new("Innovative Automation", "Sundry Debtors"),
    )
    .expect("a party");
    assert_eq!(party.address, None, "a new party has no paper yet");

    let papered = ledger::set_party_paper(
        &f.conn,
        party.id,
        &PartyPaper {
            address: Some(
                "  Shed No. 183, GIDC, Bhoor Road\nKasundi Khe Ba, Tal. Bhoor\nPune 412205  ",
            ),
            ship_to: Some("Shed No. 183, GUT No. 194, Bhoor Road\nPune 412205"),
            pan: Some("abcde1234f"),
            ..PartyPaper::default()
        },
    )
    .expect("party paper");

    assert_eq!(
        papered.address.as_deref(),
        Some("Shed No. 183, GIDC, Bhoor Road\nKasundi Khe Ba, Tal. Bhoor\nPune 412205"),
        "trimmed outside, line breaks kept inside"
    );
    assert!(papered
        .ship_to
        .as_deref()
        .unwrap_or("")
        .contains("GUT No. 194"));
    assert_eq!(papered.pan.as_deref(), Some("ABCDE1234F"));

    // And the party is found again with it, through the list the bill reads.
    let listed = ledger::list(&f.conn, f.company.id, None).expect("ledgers");
    let found = listed
        .iter()
        .find(|row| row.name == "Innovative Automation")
        .expect("the party, listed");
    assert_eq!(found.pan.as_deref(), Some("ABCDE1234F"));
}

#[test]
fn the_bill_details_are_stored_against_a_voucher_and_read_back() {
    let f = fixture();
    let voucher_id = a_sale(&f);

    assert_eq!(
        bill_details::get(&f.conn, voucher_id).expect("nothing yet"),
        None
    );

    bill_details::save(
        &f.conn,
        voucher_id,
        &BillDetails {
            po_no: Some(" PO/26-27/782 ".to_string()),
            po_date: Some("2026-12-04".to_string()),
            challan_no: Some("134/2026-27".to_string()),
            challan_date: Some("2026-12-24".to_string()),
            transport: Some("ACPL Transport".to_string()),
            lr_no: Some("4233 5662 3403".to_string()),
            lr_date: Some("2026-12-24".to_string()),
            vehicle: Some("MH 04 AB 1234".to_string()),
            eway_bill: Some("MT2026122400123".to_string()),
            payment_days: Some(30),
        },
    )
    .expect("details");

    let read = bill_details::get(&f.conn, voucher_id)
        .expect("read")
        .expect("the block");
    assert_eq!(read.po_no.as_deref(), Some("PO/26-27/782"), "trimmed");
    assert_eq!(read.transport.as_deref(), Some("ACPL Transport"));
    assert_eq!(read.payment_days, Some(30));
    assert_eq!(
        bill_details::due_date("2026-12-24", 30).expect("due"),
        "2027-01-23"
    );

    // Clearing it takes the row away: the bill prints as though it never had one.
    bill_details::clear(&f.conn, voucher_id).expect("clear");
    assert_eq!(bill_details::get(&f.conn, voucher_id).expect("gone"), None);
}

#[test]
fn details_for_no_voucher_are_refused_rather_than_orphaned() {
    let f = fixture();
    let refused =
        bill_details::save(&f.conn, 999_999, &BillDetails::default()).expect_err("no such voucher");
    assert!(refused.to_string().contains("999999"), "{refused}");
}

#[test]
fn a_challan_date_that_is_not_a_date_and_negative_credit_days_are_both_refused() {
    let f = fixture();
    let voucher_id = a_sale(&f);

    let bad_date = bill_details::save(
        &f.conn,
        voucher_id,
        &BillDetails {
            challan_date: Some("2026-12-32".to_string()),
            ..BillDetails::default()
        },
    )
    .expect_err("32 December");
    assert!(bad_date.to_string().contains("challan date"), "{bad_date}");

    let bad_days = bill_details::save(
        &f.conn,
        voucher_id,
        &BillDetails {
            payment_days: Some(-5),
            ..BillDetails::default()
        },
    )
    .expect_err("negative days");
    assert!(bad_days.to_string().contains("credit days"), "{bad_days}");

    // Neither refusal wrote a row.
    assert_eq!(bill_details::get(&f.conn, voucher_id).expect("none"), None);
}

#[test]
fn an_older_books_file_gains_the_letterhead_and_keeps_its_vouchers() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("books.db");
    let conn = db::init(&path).expect("books");
    let shop = company::create(&conn, "Old Shop", &CompanyOptions::default()).expect("company");
    let sold = voucher::sale(
        &conn,
        &shop,
        &SaleInput {
            date: Some("2026-12-24"),
            party: "Ram Traders",
            taxable: 100_000,
            ..SaleInput::default()
        },
    )
    .expect("a sale");
    // Wind the file back to the version before the letterhead: the columns do not exist, and
    // neither does the table the bill details live in.
    conn.execute_batch(
        "ALTER TABLE company DROP COLUMN tagline;
         ALTER TABLE company DROP COLUMN pan;
         ALTER TABLE company DROP COLUMN bank_name;
         ALTER TABLE company DROP COLUMN bank_account;
         ALTER TABLE company DROP COLUMN bank_ifsc;
         ALTER TABLE company DROP COLUMN bank_branch;
         ALTER TABLE company DROP COLUMN terms;
         ALTER TABLE ledger DROP COLUMN address;
         ALTER TABLE ledger DROP COLUMN ship_to;
         ALTER TABLE ledger DROP COLUMN pan;
         DROP TABLE bill_details;
         PRAGMA user_version = 14;",
    )
    .expect("wind back");
    drop(conn);

    let conn = db::init(&path).expect("reopen");
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("version");
    assert_eq!(version, db::SCHEMA_VERSION);

    // The voucher written before the letterhead is still there and still readable.
    let kept = voucher::count(&conn, shop.id).expect("vouchers");
    assert_eq!(kept, 1);

    // And the carried-forward file takes the new fields, which is how we know the columns and
    // the table are really there.
    let lettered = company::update_letterhead(
        &conn,
        shop.id,
        &Letterhead {
            tagline: Some("Old shop, new paper"),
            pan: Some("ABCDE1234F"),
            ..Letterhead::default()
        },
    )
    .expect("letterhead on an older file");
    assert_eq!(lettered.pan.as_deref(), Some("ABCDE1234F"));

    bill_details::save(
        &conn,
        sold.voucher.id,
        &BillDetails {
            transport: Some("ACPL Transport".to_string()),
            ..BillDetails::default()
        },
    )
    .expect("details on an older file");
    assert_eq!(
        bill_details::get(&conn, sold.voucher.id)
            .expect("read")
            .and_then(|found| found.transport)
            .as_deref(),
        Some("ACPL Transport")
    );
}
