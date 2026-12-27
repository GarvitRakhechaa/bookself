//! The bill on the other two papers: a 58 mm thermal roll, and a plain-text copy for a
//! printer that wants bytes.
//!
//! The A4 sheet has its own tests in `bill_html.rs`. These three papers have to say the same
//! figures -- if a shopkeeper prints the roll and hands over a total the sheet disagrees with,
//! the bug is here -- so the tests read each one the way its own reader would: the roll as a
//! narrow page, the text copy as 32 columns of ASCII that will not wrap on a counter printer.

mod common;

use bookself_core::bill::Bill;
use bookself_core::bill_html::{self, Labels, TEXT_WIDTH};
use bookself_core::company::{self, BillDetails};
use bookself_core::items::{self, NewItem};
use bookself_core::models::Company;
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, Discount, SaleInput};
use common::{fixture, fixture_without_state, Fixture, FY_START};

fn a_shop(f: &Fixture) -> Company {
    company::update_bill_details(
        &f.conn,
        f.company.id,
        &BillDetails {
            address: Some("12, Johari Bazar\nJaipur 302003"),
            phone: Some("98290 12345"),
            email: None,
            bill_footer: Some("Goods once sold will not be taken back."),
        },
    )
    .expect("shop details")
}

fn an_item(f: &Fixture, name: &str, hsn: Option<&str>) {
    items::create(
        &f.conn,
        f.company.id,
        &NewItem {
            unit: "kg",
            hsn,
            gst_rate_bp: 1800,
            opening_qty: 100_000,
            opening_rate: 4_500,
            ..NewItem::new(name)
        },
    )
    .expect("item");
}

/// An itemised sale: two kilos of sugar at 45.00, GST on it, ten percent off the bill, and the
/// total rounded to the rupee. Every figure the three papers have to agree on is on it.
fn a_discounted_sale(f: &Fixture, shop: &Company) -> Bill {
    an_item(f, "Sugar 1kg", Some("1701"));
    let posted = voucher::sale_with_items(
        &f.conn,
        shop,
        &SaleInput {
            party: "Ram Traders",
            party_gstin: Some("08AAACR1234F1Z9"),
            place_of_supply: Some("08"),
            taxable: 9_000,
            gst_rate_bp: 1800,
            discount: Discount::Percent(1000),
            round_off: true,
            date: Some(FY_START),
            narration: "Sugar for the shop",
            ..SaleInput::default()
        },
        &[NewLine::new("Sugar 1kg", 2_000, 4_500)],
    )
    .expect("sale");
    Bill::build(&f.conn, shop, posted.voucher.id).expect("bill")
}

#[test]
fn the_roll_declares_the_paper_it_is_for() {
    let f = fixture();
    let shop = a_shop(&f);
    let bill = a_discounted_sale(&f, &shop);
    let roll = bill_html::to_thermal(&bill, &Labels::english());
    assert!(
        roll.contains("size: 58mm auto"),
        "the browser has to be told the roll, not asked"
    );
    assert!(roll.contains("58mm"), "the page knows its own width");
    assert!(
        !roll.contains("@page { size: A4"),
        "a roll file that also claims A4 prints on the wrong paper"
    );
}

#[test]
fn the_roll_says_what_the_sheet_says() {
    let f = fixture();
    let shop = a_shop(&f);
    let bill = a_discounted_sale(&f, &shop);
    let labels = Labels::english();
    let roll = bill_html::to_thermal(&bill, &labels);
    let sheet = bill_html::to_html(&bill, &labels);

    for (name, figure) in [
        ("gross", bill.gross),
        ("discount", bill.discount),
        ("taxable", bill.taxable),
        ("total", bill.total),
    ] {
        let printed = bookself_core::money::format_paise(figure);
        assert!(roll.contains(&printed), "{name} {printed} on the roll");
        assert!(sheet.contains(&printed), "{name} {printed} on the sheet");
    }
    assert!(roll.contains("Less: discount"));
    assert!(roll.contains("Round off"));
    assert!(
        roll.contains(&bill.in_words),
        "the words are on the roll too"
    );
}

#[test]
fn the_roll_prints_the_warnings_nowhere() {
    // No GSTIN on the shop: the sheet tells the shopkeeper, the customer must not read it.
    let f = fixture_without_state();
    let bill = a_discounted_sale(&f, &f.company);
    assert!(!bill.notes.is_empty(), "this bill has something to confess");
    let roll = bill_html::to_thermal(&bill, &Labels::english());
    for note in &bill.notes {
        assert!(
            !roll.contains(note.as_str()),
            "a customer has no business reading {note:?}"
        );
    }
}

#[test]
fn the_text_copy_fits_the_roll_it_is_meant_for() {
    let f = fixture();
    let shop = a_shop(&f);
    let bill = a_discounted_sale(&f, &shop);
    let copy = bill_html::to_text(&bill, &Labels::english());
    for line in copy.lines() {
        assert!(
            line.chars().count() <= TEXT_WIDTH,
            "{line:?} is wider than {TEXT_WIDTH} characters and would wrap"
        );
    }
    assert!(copy.lines().count() > 10, "the copy is a bill, not a stub");
}

#[test]
fn the_text_copy_carries_no_rupee_sign() {
    let f = fixture();
    let shop = a_shop(&f);
    let bill = a_discounted_sale(&f, &shop);
    let copy = bill_html::to_text(&bill, &Labels::english());
    assert!(
        !copy.contains('\u{20b9}'),
        "an old console code page cannot draw the rupee sign"
    );
    assert!(copy.is_ascii(), "the English copy is pure ASCII");
    assert!(copy.contains("Rs "), "amounts say Rs instead");
}

#[test]
fn the_text_copy_says_the_discount_the_round_off_and_the_words() {
    let f = fixture();
    let shop = a_shop(&f);
    let bill = a_discounted_sale(&f, &shop);
    let copy = bill_html::to_text(&bill, &Labels::english());
    assert!(copy.contains("Gross value"));
    assert!(copy.contains("Less: discount"));
    assert!(copy.contains("Round off"));
    assert!(copy.contains(&bill.in_words));
    // The total is the last figure a person reads before the words.
    let total_line = copy
        .lines()
        .find(|line| line.trim_start().starts_with("Total"))
        .expect("a total line");
    assert!(total_line.contains(&bookself_core::money::format_paise(bill.total)));
}

#[test]
fn a_lump_sum_bill_says_nothing_it_does_not_know() {
    let f = fixture();
    let shop = a_shop(&f);
    let posted = voucher::sale(
        &f.conn,
        &shop,
        &SaleInput {
            party: "Ram Traders",
            taxable: 5_000,
            gst_rate_bp: 0,
            date: Some(FY_START),
            narration: "Goods",
            ..SaleInput::default()
        },
    )
    .expect("sale");
    let bill = Bill::build(&f.conn, &shop, posted.voucher.id).expect("bill");
    let copy = bill_html::to_text(&bill, &Labels::english());
    assert!(!copy.contains(" x Rs "), "no rate was ever written down");
    assert!(
        copy.contains(&bookself_core::money::format_paise(5_000)),
        "the figure it does know is on the paper"
    );
}

#[test]
fn every_paper_has_a_name_a_shopkeeper_can_find_again() {
    let f = fixture();
    let shop = a_shop(&f);
    let bill = a_discounted_sale(&f, &shop);
    assert_eq!(bill_html::file_name(&bill), "SAL-0001-2026-04-01.html");
    assert_eq!(
        bill_html::thermal_file_name(&bill),
        "SAL-0001-2026-04-01-58mm.html"
    );
    assert_eq!(bill_html::text_file_name(&bill), "SAL-0001-2026-04-01.txt");
}

#[test]
fn a_long_shop_name_is_cut_rather_than_pushed_off_the_roll() {
    let f = fixture();
    let long = "Shri Ganesh Kirana Store and Provision Dealers, Johari Bazar";
    let shop = company::update_bill_details(
        &f.conn,
        f.company.id,
        &BillDetails {
            address: Some(long),
            phone: Some("98290 12345"),
            email: None,
            bill_footer: None,
        },
    )
    .expect("shop details");
    let bill = a_discounted_sale(&f, &shop);
    let copy = bill_html::to_text(&bill, &Labels::english());
    for line in copy.lines() {
        assert!(line.chars().count() <= TEXT_WIDTH, "{line:?}");
    }
    assert!(copy.contains("Shri"), "the words that fit are kept");
}
