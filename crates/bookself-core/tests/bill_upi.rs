//! The QR on the bill (m134): scan it, and the phone asks for exactly what the paper says.
//!
//! Three things these tests are here to keep true, in the order they matter:
//!
//! * the code pays **the shop**, and the id it pays was checked before it was stored;
//! * the amount on the phone is **the bill's total**, in rupees and paise -- not the taxable
//!   value, not a rounded rupee, because a customer reading both numbers must not find two;
//! * the sheet **carries** the code. No `<img src>`, no address on the internet: a bill prints
//!   on a machine with the line down, and the code it prints is the same code every time.
//!
//! And one quiet case that matters as much as the others: a shop that has given no UPI ID
//! prints no code at all, because a QR that scans and pays nobody is discovered at the counter.

mod common;

use bookself_core::bill::Bill;
use bookself_core::bill_html::{self, Labels};
use bookself_core::company::{self, BillDetails};
use bookself_core::db;
use bookself_core::models::{Company, VoucherType};
use bookself_core::money;
use bookself_core::upi;
use bookself_core::voucher::{self, SaleInput};
use bookself_core::CompanyOptions;
use common::{fixture, Fixture};

/// The id every test below pays into.
const SHOP_VPA: &str = "testtraders@okhdfcbank";

/// A bill of ₹1,000 plus 18% GST: ₹1,180 all told, so the total and the taxable value are
/// different numbers and a test that confuses them fails.
fn a_sale(f: &Fixture) -> (Bill, i64) {
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            narration: "Sugar for the shop",
            ..SaleInput::default()
        },
    )
    .expect("sale");
    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill");
    (bill, posted.voucher.id)
}

fn a_shop_with_an_id(f: &Fixture) -> Company {
    upi::set(&f.conn, f.company.id, Some(SHOP_VPA)).expect("upi id")
}

fn paper(bill: &Bill) -> String {
    bill_html::to_html(bill, &Labels::english())
}

#[test]
fn a_upi_id_is_a_handle_and_a_bank_and_nothing_else() {
    assert_eq!(
        upi::validate("  testtraders@okhdfcbank  ").expect("a good id"),
        SHOP_VPA,
        "trimmed, and otherwise kept as the shop typed it"
    );
    assert_eq!(
        upi::validate("ram.kirana-2@ybl").expect("dots and a hyphen are ordinary"),
        "ram.kirana-2@ybl"
    );
    for bad in [
        "",
        "   ",
        "testtraders",
        "@okhdfcbank",
        "testtraders@",
        "a@b@c",
        "test traders@okhdfcbank",
        "testtraders@ok hdfc",
    ] {
        assert!(
            upi::validate(bad).is_err(),
            "{bad:?} must not be stored: it is a code that pays nobody"
        );
    }
    assert_eq!(
        upi::validate("testtraders@okhdfcbank\r\n").expect("trailing whitespace is not an id"),
        SHOP_VPA,
        "a pasted id comes with a line break on it, and the line break is not part of it"
    );
    let said = upi::validate("testtraders")
        .expect_err("refused")
        .to_string();
    assert!(
        said.contains("handle@bank"),
        "the shopkeeper is told how to type it, in their words: {said}"
    );
}

#[test]
fn the_id_is_saved_on_the_shop_and_a_blank_box_clears_it() {
    let f = fixture();
    let given = upi::set(&f.conn, f.company.id, Some(" TestTraders@OKHDFCBANK ")).expect("set");
    assert_eq!(
        given.upi_vpa.as_deref(),
        Some("TestTraders@OKHDFCBANK"),
        "stored on the company, so every bill reads the same fact"
    );
    assert_eq!(
        company::get_by_id(&f.conn, f.company.id)
            .expect("shop")
            .upi_vpa
            .as_deref(),
        Some("TestTraders@OKHDFCBANK"),
        "and it is in the books, not in the window's memory"
    );
    let kept = upi::set(&f.conn, f.company.id, None).expect("nothing typed changes nothing");
    assert_eq!(kept.upi_vpa.as_deref(), Some("TestTraders@OKHDFCBANK"));
    let cleared = upi::set(&f.conn, f.company.id, Some("   ")).expect("clear");
    assert_eq!(cleared.upi_vpa, None, "a blank box clears it");
    // A refused id leaves the books exactly as they were.
    assert!(upi::set(&f.conn, f.company.id, Some("not an id")).is_err());
    assert_eq!(
        company::get_by_id(&f.conn, f.company.id)
            .expect("shop")
            .upi_vpa,
        None
    );
}

#[test]
fn the_code_asks_for_the_bills_own_total_in_rupees_and_paise() {
    let f = fixture();
    let _shop = a_shop_with_an_id(&f);
    let (bill, _) = a_sale(&f);
    assert_eq!(bill.total, 118_000, "₹1,000 plus 18%");
    let data = upi::payload(&bill.seller.name, SHOP_VPA, bill.total, &bill.number);
    assert_eq!(
        data,
        format!(
            "upi://pay?pa={SHOP_VPA}&pn=Test%20Traders&am={}&cu=INR&tn={}",
            money::format_plain(118_000),
            bill.number
        ),
        "the scheme every bank app reads, in the order it reads it"
    );
    assert!(data.contains("am=1180.00"), "the total, not the taxable");
    assert!(
        !data.contains("am=1000.00"),
        "the taxable value is not asked for"
    );
    // And the sheet it is printed from says the same figure, once in the table and once
    // beside the code: a customer must not find two numbers for one bill.
    let html = paper(&bill);
    assert!(html.contains(&money::format_paise(bill.total)));
}

#[test]
fn the_same_bill_draws_the_same_code_every_time() {
    let f = fixture();
    let _shop = a_shop_with_an_id(&f);
    let (bill, id) = a_sale(&f);
    let once = paper(&bill);
    let rebuilt = Bill::build(&f.conn, &f.company, id).expect("again");
    let twice = bill_html::to_html(&rebuilt, &Labels::english());
    assert_eq!(once, twice, "the same figures must print the same code");
    assert!(once.contains("<svg"), "the code is drawn into the sheet");
    let other = upi::payload(&bill.seller.name, SHOP_VPA, bill.total, "SAL-9999");
    let first = upi::payload(&bill.seller.name, SHOP_VPA, bill.total, &bill.number);
    assert_ne!(first, other, "two bills are two payments");
}

#[test]
fn the_sheet_carries_the_code_and_fetches_nothing() {
    let f = fixture();
    let _shop = a_shop_with_an_id(&f);
    let (bill, _) = a_sale(&f);
    let html = paper(&bill);
    assert!(
        html.contains(SHOP_VPA),
        "the id is written beside the code, in case the phone will not scan"
    );
    assert!(html.contains("Scan to pay"));
    assert!(
        html.contains(&money::format_paise(bill.total)),
        "and the amount the phone will ask for"
    );
    assert!(
        !html.contains("<img"),
        "no picture element: the code is in the page"
    );
    // The one address an inline SVG must carry is its namespace, which is a name and not a
    // place: take it out, and the sheet holds no address at all.
    let without_namespace = html.replace("http://www.w3.org/2000/svg", "");
    assert!(
        !without_namespace.contains("http"),
        "nothing on the sheet is fetched from anywhere"
    );
    assert!(
        !html.contains("data:"),
        "not even a data URI: it is drawn, not embedded"
    );
}

#[test]
fn a_shop_with_no_id_prints_no_code() {
    let f = fixture();
    let (bill, _) = a_sale(&f);
    let html = paper(&bill);
    assert!(!html.contains("<svg"), "no id, no code");
    assert!(!html.contains("Scan to pay"));
    assert!(
        html.contains(&money::format_paise(bill.total)),
        "the bill is still a bill: the total is on the paper"
    );
}

#[test]
fn only_a_bill_the_buyer_pays_carries_a_code() {
    let f = fixture();
    let _shop = a_shop_with_an_id(&f);
    let (bill, _) = a_sale(&f);
    let mut paid_by_the_shop = bill.clone();
    paid_by_the_shop.kind = VoucherType::Purchase;
    assert!(
        !paper(&paid_by_the_shop).contains("<svg"),
        "a purchase is money leaving the shop, not money to be scanned in"
    );
    let mut nothing_to_pay = bill.clone();
    nothing_to_pay.total = 0;
    assert!(
        !paper(&nothing_to_pay).contains("<svg"),
        "a code for nothing is a code nobody can check"
    );
}

#[test]
fn a_bill_beside_bank_details_prints_both_or_either() {
    let f = fixture();
    let _shop = a_shop_with_an_id(&f);
    company::update_bill_details(
        &f.conn,
        f.company.id,
        &BillDetails {
            address: Some("12, Johari Bazar\nJaipur 302003"),
            phone: Some("98290 12345"),
            email: None,
            bill_footer: None,
        },
    )
    .expect("details");
    let (bill, _) = a_sale(&f);
    let html = paper(&bill);
    assert!(html.contains("<svg"));
    assert!(
        html.contains("12, Johari Bazar"),
        "the code is an addition to the sheet, never a replacement for it"
    );
}

#[test]
fn a_books_file_from_before_the_id_opens_without_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("books.db");
    let conn = db::init(&path).expect("books");
    let shop = company::create(&conn, "Old Shop", &CompanyOptions::default()).expect("company");
    // Wind the file back to a v19 books file: no column, and the version that says so.
    conn.execute_batch("ALTER TABLE company DROP COLUMN upi_vpa; PRAGMA user_version = 19;")
        .expect("wind back");
    drop(conn);

    let conn = db::init(&path).expect("reopen");
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("version");
    assert_eq!(version, db::SCHEMA_VERSION);
    assert_eq!(
        company::get_by_id(&conn, shop.id).expect("shop").upi_vpa,
        None,
        "a shop that never gave an id prints no code"
    );
    let given = upi::set(&conn, shop.id, Some(SHOP_VPA)).expect("give it one");
    assert_eq!(
        given.upi_vpa.as_deref(),
        Some(SHOP_VPA),
        "and can be given one"
    );
}
