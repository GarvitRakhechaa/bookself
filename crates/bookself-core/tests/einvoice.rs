//! The offline e-invoice export (m135): the books stay the source of every figure,
//! and a bill the portal could not accept is refused before a file is written.

use bookself_core::bill::Bill;
use bookself_core::company::{self, BillDetails};
use bookself_core::db;
use bookself_core::einvoice;
use bookself_core::items::{self, NewItem};
use bookself_core::ledger::{self, NewLedger, PartyPaper};
use bookself_core::models::{Company, VoucherType};
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, Charges, Discount, SaleInput};
use bookself_core::CompanyOptions;
use rusqlite::Connection;
use serde_json::Value;
use tempfile::TempDir;

const SELLER_GSTIN: &str = "08AABCC1234F1Z7";
const BUYER_GSTIN: &str = "08AAACC1234F1Z8";
const INTERSTATE_GSTIN: &str = "27AAPFU0939F1ZV";

struct Fixture {
    _dir: TempDir,
    conn: Connection,
    company: Company,
}

/// A company and a registered buyer whose addresses and GSTINs pass the offline checks.
fn fixture(buyer_gstin: Option<&str>, buyer_state: &str) -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let conn = db::init(&dir.path().join("test.db")).expect("init db");
    let company = company::create(
        &conn,
        "Test Traders",
        &CompanyOptions {
            fiscal_year_start: Some("2026-04-01".into()),
            gstin: Some(SELLER_GSTIN.into()),
            state_code: Some("08".into()),
        },
    )
    .expect("create company");
    let company = company::update_bill_details(
        &conn,
        company.id,
        &BillDetails {
            address: Some("12 Johari Bazar\nJaipur, 302003"),
            phone: Some("9829012345"),
            ..BillDetails::default()
        },
    )
    .expect("shop address");

    let mut buyer = NewLedger::new("Ram Traders", "Sundry Debtors");
    buyer.gstin = buyer_gstin;
    buyer.state_code = Some(buyer_state);
    let buyer = ledger::create(&conn, company.id, &buyer).expect("buyer ledger");
    let buyer_address = if buyer_state == "27" {
        "4 MG Road\nPune, 411001"
    } else {
        "4 MG Road\nJaipur, 302001"
    };
    ledger::set_party_paper(
        &conn,
        buyer.id,
        &PartyPaper {
            address: Some(buyer_address),
            ..PartyPaper::default()
        },
    )
    .expect("buyer address");

    let mut shirt = NewItem::new("Cotton shirt");
    shirt.hsn = Some("6109");
    shirt.gst_rate_bp = 1800;
    shirt.opening_qty = 10_000;
    shirt.opening_rate = 50_000;
    items::create(&conn, company.id, &shirt).expect("shirt item");
    let mut scarf = NewItem::new("Silk scarf");
    scarf.hsn = Some("6214");
    scarf.gst_rate_bp = 1800;
    scarf.opening_qty = 10_000;
    scarf.opening_rate = 33_333;
    items::create(&conn, company.id, &scarf).expect("scarf item");

    Fixture {
        _dir: dir,
        conn,
        company,
    }
}

fn post_bill(f: &Fixture, party: &str, number: &str, discount: Discount, charges: Charges) -> Bill {
    let posted = voucher::sale_with_items_charged(
        &f.conn,
        &f.company,
        &SaleInput {
            party,
            taxable: 133_333,
            gst_rate_bp: 1800,
            discount,
            narration: "Goods for the shop",
            number: Some(number),
            date: Some("2026-12-26"),
            ..SaleInput::default()
        },
        &[
            NewLine::new("Cotton shirt", 2_000, 50_000),
            NewLine::new("Silk scarf", 1_000, 33_333),
        ],
        charges,
        0,
    )
    .expect("posted sale");
    Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill")
}

fn number(value: &Value, key: &str) -> f64 {
    value[key].as_f64().expect("numeric JSON field")
}

fn item_sum(items: &[Value], key: &str) -> f64 {
    items.iter().map(|item| number(item, key)).sum()
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 0.001,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn gstin_check_digit_and_format_are_checked_offline() {
    assert_eq!(einvoice::check_digit("27AAPFU0939F1Z"), Some('V'));
    assert_eq!(einvoice::check_digit("33AAACC1206D1Z"), Some('N'));
    assert!(einvoice::valid_gstin("27AAPFU0939F1ZV"));
    assert!(einvoice::valid_gstin("33AAACC1206D1ZN"));
    assert!(!einvoice::valid_gstin("27AAPFU0939F1ZW"));
    assert!(!einvoice::valid_gstin("00AAPFU0939F1ZV"));
    assert!(!einvoice::valid_gstin("27AAPFU0939F1Z"));
    assert!(!einvoice::valid_gstin("27AAPFU0939F1ZV\n"));
}

#[test]
fn a_posted_bill_becomes_nic_json_with_reconciled_totals() {
    let f = fixture(Some(BUYER_GSTIN), "08");
    let bill = post_bill(&f, "Ram Traders", "S-101", Discount::None, Charges::NONE);
    einvoice::validate(&bill).expect("valid bill");
    let text = einvoice::invoice_json(&bill).expect("JSON");
    let value: Value = serde_json::from_str(&text).expect("parse JSON");

    assert_eq!(value["Version"], einvoice::VERSION);
    assert_eq!(value["TranDtls"]["SupTyp"], "B2B");
    assert_eq!(value["DocDtls"]["Typ"], "INV");
    assert_eq!(value["DocDtls"]["No"], "S-101");
    assert_eq!(value["DocDtls"]["Dt"], "26/12/2026");
    assert_eq!(value["SellerDtls"]["Gstin"], SELLER_GSTIN);
    assert_eq!(value["SellerDtls"]["Pin"].as_i64(), Some(302003));
    assert_eq!(value["SellerDtls"]["Loc"], "Jaipur");
    assert_eq!(value["BuyerDtls"]["Gstin"], BUYER_GSTIN);
    assert_eq!(value["BuyerDtls"]["Pos"], "08");
    assert_eq!(value["ItemList"].as_array().unwrap().len(), 2);

    let items = value["ItemList"].as_array().unwrap();
    assert_eq!(items[0]["HsnCd"], "6109");
    assert_eq!(items[0]["Unit"], "PCS");
    close(number(&items[0], "Qty"), 2.0);
    close(number(&items[0], "UnitPrice"), 500.0);
    close(number(&value["ValDtls"], "AssVal"), 1333.33);
    close(number(&value["ValDtls"], "CgstVal"), 120.0);
    close(number(&value["ValDtls"], "SgstVal"), 120.0);
    close(number(&value["ValDtls"], "IgstVal"), 0.0);
    close(number(&value["ValDtls"], "TotInvVal"), 1573.33);
    close(
        item_sum(items, "AssAmt"),
        number(&value["ValDtls"], "AssVal"),
    );
    close(
        item_sum(items, "CgstAmt"),
        number(&value["ValDtls"], "CgstVal"),
    );
    close(
        item_sum(items, "SgstAmt"),
        number(&value["ValDtls"], "SgstVal"),
    );
    close(item_sum(items, "TotItemVal"), 1573.33);
    assert!(value.get("EwbDtls").is_none());
}

#[test]
fn discount_and_taxable_charges_are_allocated_without_losing_a_paise() {
    let f = fixture(Some(BUYER_GSTIN), "08");
    let charges = Charges {
        transport: 1_000,
        packing: 0,
        testing: 0,
    };
    let bill = post_bill(&f, "Ram Traders", "S-102", Discount::Amount(3_333), charges);
    let value: Value = serde_json::from_str(&einvoice::invoice_json(&bill).unwrap()).unwrap();
    let items = value["ItemList"].as_array().unwrap();

    // Gross 1,333.33 + freight 10.00 - discount 33.33 = taxable 1,310.00.
    close(item_sum(items, "TotAmt"), 1343.33);
    close(item_sum(items, "Discount"), 33.33);
    close(item_sum(items, "AssAmt"), 1310.0);
    close(number(&value["ValDtls"], "AssVal"), 1310.0);
    close(number(&value["ValDtls"], "CgstVal"), 117.90);
    close(number(&value["ValDtls"], "SgstVal"), 117.90);
    close(number(&value["ValDtls"], "TotInvVal"), 1545.80);
    close(item_sum(items, "TotItemVal"), 1545.80);
    // The adjustments live on the item lines, so subtracting them again at invoice
    // level would be wrong.
    close(number(&value["ValDtls"], "Discount"), 0.0);
    close(number(&value["ValDtls"], "OthChrg"), 0.0);
}

#[test]
fn an_inter_state_bill_carries_igst_and_the_buyers_state_as_pos() {
    let f = fixture(Some(INTERSTATE_GSTIN), "27");
    let bill = post_bill(&f, "Ram Traders", "S-103", Discount::None, Charges::NONE);
    let value: Value = serde_json::from_str(&einvoice::invoice_json(&bill).unwrap()).unwrap();
    assert_eq!(value["BuyerDtls"]["Pos"], "27");
    close(number(&value["ValDtls"], "IgstVal"), 240.0);
    close(number(&value["ValDtls"], "CgstVal"), 0.0);
    close(number(&value["ValDtls"], "SgstVal"), 0.0);
    close(
        item_sum(value["ItemList"].as_array().unwrap(), "IgstAmt"),
        240.0,
    );
}

#[test]
fn a_credit_note_uses_the_crn_document_type() {
    let f = fixture(Some(BUYER_GSTIN), "08");
    let posted = voucher::credit_note_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 133_333,
            gst_rate_bp: 1800,
            narration: "Goods returned",
            number: Some("C-101"),
            date: Some("2026-12-26"),
            ..SaleInput::default()
        },
        &[
            NewLine::new("Cotton shirt", 2_000, 50_000),
            NewLine::new("Silk scarf", 1_000, 33_333),
        ],
    )
    .expect("credit note");
    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill");
    assert_eq!(bill.kind, VoucherType::CreditNote);
    let value: Value = serde_json::from_str(&einvoice::invoice_json(&bill).unwrap()).unwrap();
    assert_eq!(value["DocDtls"]["Typ"], "CRN");
}

#[test]
fn b2c_is_refused_instead_of_writing_a_payload_the_portal_does_not_consider() {
    let f = fixture(None, "08");
    let bill = post_bill(&f, "Ram Traders", "S-104", Discount::None, Charges::NONE);
    let error = einvoice::invoice_json(&bill).unwrap_err().to_string();
    assert!(error.contains("B2C"), "{error}");
}

#[test]
fn bad_party_hsn_and_unitemised_bills_are_refused_before_json() {
    let f = fixture(Some(BUYER_GSTIN), "08");
    let bill = post_bill(&f, "Ram Traders", "S-105", Discount::None, Charges::NONE);

    let mut bad_gstin = bill.clone();
    bad_gstin.buyer.gstin = Some("08AAACC1234F1Z0".into());
    assert!(einvoice::invoice_json(&bad_gstin).is_err());

    let mut no_hsn = bill.clone();
    no_hsn.lines[0].hsn = None;
    assert!(einvoice::invoice_json(&no_hsn)
        .unwrap_err()
        .to_string()
        .contains("HSN"));

    let mut unitemised = bill.clone();
    unitemised.itemised = false;
    assert!(einvoice::invoice_json(&unitemised).is_err());

    let mut bad_number = bill.clone();
    bad_number.number = "s-101".into();
    assert!(einvoice::invoice_json(&bad_number).is_err());
}

#[test]
fn file_names_are_safe_and_pin_codes_come_from_free_text_addresses() {
    let f = fixture(Some(BUYER_GSTIN), "08");
    let bill = post_bill(&f, "Ram Traders", "S-106", Discount::None, Charges::NONE);
    assert_eq!(einvoice::file_name(&bill), "einvoice-S-106-20261226.json");
    assert_eq!(
        einvoice::pin_of(Some("12 Johari Bazar\nJaipur 302003")),
        Some(302003)
    );
    assert_eq!(einvoice::pin_of(Some("Near 30200, Jaipur")), None);
    assert_eq!(einvoice::pin_of(None), None);

    let dir = tempfile::tempdir().expect("export dir");
    let path = einvoice::write_json(dir.path(), &bill).expect("write JSON");
    assert_eq!(path, dir.path().join("einvoice-S-106-20261226.json"));
    assert!(path.exists());
    let mut bad = bill.clone();
    bad.seller.gstin = None;
    let refused = dir.path().join("refused");
    assert!(einvoice::write_json(&refused, &bad).is_err());
    assert!(!refused.exists());
}
