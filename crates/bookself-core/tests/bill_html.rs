//! The bill on paper: one HTML file, printed by the shop's own browser.
//!
//! These tests read the sheet the way a customer would, and the way the shopkeeper's
//! printer would: every figure on the paper is on the paper, nothing a person typed can
//! break the markup, the warnings stay on the screen, and the one button that matters
//! (Print) is the one that does not appear on paper.

mod common;

use bookself_core::bill::Bill;
use bookself_core::bill_html::{self, Labels};
use bookself_core::company::{self, BillDetails};
use bookself_core::items::{self, NewItem};
use bookself_core::models::Company;
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, SaleInput};
use common::{fixture, Fixture};

fn a_shop_with_paper(f: &Fixture) -> Company {
    company::update_bill_details(
        &f.conn,
        f.company.id,
        &BillDetails {
            address: Some("12, Johari Bazar\nJaipur 302003"),
            phone: Some("98290 12345"),
            email: Some("shop@example.com"),
            bill_footer: Some("Goods once sold will not be taken back."),
        },
    )
    .expect("shop details")
}

fn an_item(f: &Fixture, name: &str, hsn: Option<&str>, gst_rate_bp: i64) {
    items::create(
        &f.conn,
        f.company.id,
        &NewItem {
            unit: "kg",
            hsn,
            gst_rate_bp,
            opening_qty: 100_000,
            opening_rate: 4_500,
            ..NewItem::new(name)
        },
    )
    .expect("item");
}

fn a_sale(f: &Fixture, shop: &Company, taxable: i64, rate_bp: i64) -> Bill {
    let posted = voucher::sale(
        &f.conn,
        shop,
        &SaleInput {
            party: "Ram Traders",
            party_gstin: Some("08AAACR1234F1Z9"),
            place_of_supply: Some("08"),
            taxable,
            gst_rate_bp: rate_bp,
            narration: "Sugar for the shop",
            ..SaleInput::default()
        },
    )
    .expect("sale");
    Bill::build(&f.conn, shop, posted.voucher.id).expect("bill")
}

#[test]
fn the_sheet_carries_the_shop_the_buyer_and_every_figure() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    an_item(&f, "Sugar 1kg", Some("1701"), 1800);
    let posted = voucher::sale_with_items(
        &f.conn,
        &shop,
        &SaleInput {
            party: "Ram Traders",
            party_gstin: Some("08AAACR1234F1Z9"),
            place_of_supply: Some("08"),
            taxable: 9_000,
            gst_rate_bp: 1800,
            narration: "Sugar for the shop",
            ..SaleInput::default()
        },
        &[NewLine::new("Sugar 1kg", 2_000, 4_500)],
    )
    .expect("sale");
    let bill = Bill::build(&f.conn, &shop, posted.voucher.id).expect("bill");

    let html = bill_html::to_html(&bill, &Labels::english());

    // The heading, the shop, the buyer.
    assert!(html.contains("TAX INVOICE"), "{html}");
    assert!(html.contains("Test Traders"));
    assert!(
        html.contains("12, Johari Bazar\nJaipur 302003"),
        "the address keeps its lines"
    );
    assert!(html.contains("98290 12345"));
    assert!(html.contains("08ABCDE1234F1Z5"), "the shop's GSTIN");
    assert!(html.contains("Ram Traders"));
    assert!(html.contains("08AAACR1234F1Z9"), "the buyer's GSTIN");

    // The goods, line by line, with the HSN a government portal will ask for.
    assert!(html.contains("Sugar 1kg"));
    assert!(html.contains("1701"));
    assert!(
        html.contains(">2<"),
        "two kilos, not two thousand milli-units"
    );
    assert!(html.contains("45.00"));
    assert!(html.contains("90.00"));

    // The figures: taxable, both halves of the tax, the total, and the words.
    assert!(html.contains("90.00"));
    assert!(html.contains("8.10"), "CGST");
    assert!(html.contains("8.10"), "SGST");
    assert!(html.contains("106.20"), "what the buyer pays");
    assert!(html.contains("Rupees One Hundred Six and Paise Twenty Only"));
    assert!(
        html.contains("Goods once sold will not be taken back."),
        "the shop's own footer"
    );

    // A4 on paper.
    assert!(html.contains("@page { size: A4"), "{html}");
    assert!(html.contains("<!DOCTYPE html>"));
}

#[test]
fn the_tax_table_shows_only_the_tax_that_was_charged() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);

    let local = a_sale(&f, &shop, 100_000, 1800);
    let local_html = bill_html::to_html(&local, &Labels::english());
    assert!(local_html.contains("CGST"));
    assert!(local_html.contains("SGST"));
    assert!(
        !local_html.contains("IGST"),
        "an intra-state bill must not invite the shopkeeper to look for IGST"
    );

    // The same shop, a buyer in another state.
    let posted = voucher::sale(
        &f.conn,
        &shop,
        &SaleInput {
            party: "Kolkata Buyers",
            party_gstin: Some("19AAACR1234F1Z3"),
            place_of_supply: Some("19"),
            taxable: 100_000,
            gst_rate_bp: 1800,
            ..SaleInput::default()
        },
    )
    .expect("sale");
    let far = Bill::build(&f.conn, &shop, posted.voucher.id).expect("bill");
    let far_html = bill_html::to_html(&far, &Labels::english());
    assert!(far_html.contains("IGST"));
    assert!(!far_html.contains("CGST"), "no CGST on an inter-state bill");
}

#[test]
fn a_lump_sum_bill_prints_dashes_not_invented_numbers() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    let bill = a_sale(&f, &shop, 50_000, 0);

    let html = bill_html::to_html(&bill, &Labels::english());
    assert!(html.contains("Mixed goods") || html.contains("Sugar for the shop"));
    assert!(
        html.contains("<td>-</td>"),
        "no HSN, no quantity, no rate: a dash, not a zero"
    );
}

#[test]
fn the_print_button_is_offered_and_hidden_from_the_paper() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    let bill = a_sale(&f, &shop, 100_000, 1800);

    let html = bill_html::to_html(&bill, &Labels::english());
    assert!(html.contains("window.print()"), "{html}");
    assert!(html.contains("Print this bill"));
    assert!(
        html.contains(".no-print { display: none !important; }"),
        "the button and the warnings are hidden when the sheet prints"
    );
}

#[test]
fn the_shopkeepers_warnings_print_on_the_screen_only() {
    let f = fixture();
    // No GSTIN on this one, and the bill was never itemised: two warnings to show him.
    let bill = a_sale(&f, &f.company, 100_000, 0);
    assert!(
        !bill.notes.is_empty(),
        "the fixture leaves one thing unsaid"
    );

    let html = bill_html::to_html(&bill, &Labels::english());
    let notes_at = html.find("Check before printing").expect("the warning box");
    let box_at = html.rfind("<div class=\"notes no-print\">");
    assert!(
        box_at.is_some_and(|at| at < notes_at),
        "the warnings sit inside the screen-only box"
    );
}

#[test]
fn nothing_a_person_typed_can_break_the_page() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    // A shop named the way shops really are named.
    let posted = voucher::sale(
        &f.conn,
        &shop,
        &SaleInput {
            party: "Ram & Sons <script>alert(1)</script>",
            place_of_supply: Some("08"),
            taxable: 10_000,
            gst_rate_bp: 1800,
            ..SaleInput::default()
        },
    )
    .expect("sale");
    let bill = Bill::build(&f.conn, &shop, posted.voucher.id).expect("bill");
    let html = bill_html::to_html(&bill, &Labels::english());

    assert!(
        !html.contains("<script>alert(1)</script>"),
        "escaped, not injected"
    );
    assert!(html.contains("Ram &amp; Sons &lt;script&gt;"));
}

#[test]
fn a_hindi_shop_prints_a_hindi_sheet_with_the_same_figures() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    let bill = a_sale(&f, &shop, 100_000, 1800);

    let english = bill_html::to_html(&bill, &Labels::english());
    let hindi = bill_html::to_html(&bill, &hindi_labels());

    assert!(hindi.contains("कर बीजक"), "the heading is Hindi");
    assert!(hindi.contains("बिल किसके नाम"), "so is the buyer heading");
    // The money is the engine's, unchanged by the language.
    for figure in [
        "1,000.00",
        "90.00",
        "1,180.00",
        "Rupees One Thousand One Hundred Eighty Only",
    ] {
        assert!(english.contains(figure), "{figure} in English");
        assert!(hindi.contains(figure), "{figure} in Hindi");
    }
}

/// The sheet's words in Hindi, as the app builds them from its own table.
fn hindi_labels() -> Labels<'static> {
    Labels {
        title_sale: "कर बीजक",
        title_purchase: "खरीद बिल",
        title_credit_note: "वापसी पर्ची",
        title_debit_note: "डेबिट पर्ची",
        bill_to: "बिल किसके नाम",
        invoice_no: "बिल संख्या",
        date: "दिनांक",
        gstin: "जीएसटीआईएन",
        state: "राज्य कोड",
        col_description: "विवरण",
        col_hsn: "एचएसएन",
        col_qty: "मात्रा",
        col_unit: "इकाई",
        col_rate: "दर",
        col_amount: "रकम",
        gross: "सकल मूल्य",
        less_discount: "घटाओ: छूट",
        taxable: "कर योग्य",
        round_off: "राउंड ऑफ",
        rate: "दर",
        cgst: "सीजीएसटी",
        sgst: "एसजीएसटी",
        igst: "आईजीएसटी",
        total: "कुल",
        billed_in: "बिल इस मुद्रा में",
        at_rate: "दर",
        in_words: "शब्दों में",
        check_before_printing: "छापने से पहले देख लें",
        print: "यह बिल छापें",
        // The buyer and ship-to boxes the paper grew in m102. These two are the words the app
        // itself prints (its own table, `BillBuyerBox` and `BillShipTo`), so the test and a
        // Hindi shop cannot drift apart.
        bill_to_party: "(खरीदार) बिल किसके नाम",
        ship_to_party: "माल किसे भेजना है",
        // The rest of the block across the top and the sums under the goods are new enough that
        // this list has not been translated word by word yet: they print in English, which is
        // what the app does for anything a language has not been given a word for.
        ..Labels::english()
    }
}
