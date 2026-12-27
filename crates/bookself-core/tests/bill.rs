//! The bill as data: what prints, read from the books.
//!
//! A bill is one voucher read as the customer's copy. These tests pin the three things a
//! shopkeeper would check on the paper -- the tax, the total and the amount in words --
//! and the two things a wrong bill costs him: a figure that disagrees with the ledger, and
//! a bill that quietly prints as a tax invoice when the shop has no GSTIN.

mod common;

use bookself_core::bill::{Bill, Seller};
use bookself_core::company::{self, BillDetails};
use bookself_core::items::{self, NewItem};
use bookself_core::models::VoucherType;
use bookself_core::money;
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, JournalInput, PurchaseInput, SaleInput};
use common::{fixture, Fixture};

/// A shop that has filled in its own details, the way the My shop screen writes them.
fn a_shop_with_paper(f: &Fixture) -> bookself_core::models::Company {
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

fn bill(f: &Fixture, company: &bookself_core::models::Company, voucher_id: i64) -> Bill {
    Bill::build(&f.conn, company, voucher_id).expect("bill")
}

#[test]
fn a_sale_bill_carries_the_shop_the_buyer_the_tax_and_the_total() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    an_item(&f, "Sugar 1kg", Some("1701"), 1800);

    // 2 kg at 45.00 = 90.00 taxable, 18% = 16.20 tax, so 106.20 on the paper.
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

    let found = bill(&f, &shop, posted.voucher.id);

    // The paper's header: the shop as the My shop screen saved it, not as the fixture made it.
    assert_eq!(found.seller.name, "Test Traders");
    assert_eq!(found.seller.gstin.as_deref(), Some("08ABCDE1234F1Z5"));
    assert_eq!(
        found.seller.address.as_deref(),
        Some("12, Johari Bazar\nJaipur 302003"),
        "the address line breaks print as breaks"
    );
    assert_eq!(found.seller.phone.as_deref(), Some("98290 12345"));
    assert_eq!(
        found.seller.footer.as_deref(),
        Some("Goods once sold will not be taken back.")
    );

    assert_eq!(found.kind, VoucherType::Sale);
    assert_eq!(found.number, posted.voucher.number);
    assert_eq!(found.buyer.name, "Ram Traders");
    assert!(found.buyer.registered, "a GSTIN makes it a B2B bill");

    // The goods.
    assert!(found.itemised);
    assert_eq!(found.lines.len(), 1);
    let line = &found.lines[0];
    assert_eq!(line.description, "Sugar 1kg");
    assert_eq!(line.hsn.as_deref(), Some("1701"));
    assert_eq!(line.unit.as_deref(), Some("kg"));
    assert_eq!(line.quantity, Some(2_000), "two kilos, outwards on a sale");
    assert_eq!(line.rate, Some(4_500));
    assert_eq!(line.amount, 9_000);

    // The money, straight from the voucher.
    assert_eq!(found.taxable, 9_000);
    assert_eq!(found.tax_rows.len(), 1);
    let row = found.tax_rows[0];
    assert_eq!(row.rate_bp, 1800);
    assert_eq!(row.cgst, 810);
    assert_eq!(row.sgst, 810);
    assert_eq!(row.igst, 0);
    assert!(found.intra_state);
    assert_eq!(found.tax_total, 1_620);
    assert_eq!(found.total, 10_620);
    assert_eq!(
        found.in_words,
        "Rupees One Hundred Six and Paise Twenty Only"
    );
    assert!(
        found.notes.is_empty(),
        "a clean bill confesses nothing: {:?}",
        found.notes
    );
}

#[test]
fn an_inter_state_bill_is_igst_and_no_cgst() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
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

    let found = bill(&f, &shop, posted.voucher.id);
    assert!(!found.intra_state);
    assert_eq!(found.tax_rows[0].igst, 18_000);
    assert_eq!(found.tax_rows[0].cgst, 0);
    assert_eq!(found.tax_rows[0].sgst, 0);
    assert_eq!(found.total, 118_000);
    assert_eq!(
        found.in_words,
        "Rupees One Thousand One Hundred Eighty Only"
    );
}

#[test]
fn a_lump_sum_bill_prints_one_line_and_says_it_was_never_itemised() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    let posted = voucher::sale(
        &f.conn,
        &shop,
        &SaleInput {
            party: "Walk-in Customer",
            taxable: 50_000,
            gst_rate_bp: 0,
            narration: "Mixed goods",
            ..SaleInput::default()
        },
    )
    .expect("sale");

    let found = bill(&f, &shop, posted.voucher.id);
    assert!(!found.itemised);
    assert_eq!(found.lines.len(), 1, "one line stands in for the goods");
    let line = &found.lines[0];
    assert_eq!(line.description, "Mixed goods", "the narration says what");
    assert_eq!(line.quantity, None, "no quantity was ever written down");
    assert_eq!(line.rate, None);
    assert_eq!(line.hsn, None);
    assert_eq!(line.amount, 50_000);
    assert!(found.tax_rows.is_empty(), "no tax was charged");
    assert_eq!(found.total, 50_000);
    assert_eq!(found.in_words, "Rupees Five Hundred Only");
    assert!(
        found
            .notes
            .iter()
            .any(|note| note.contains("never itemised")),
        "the paper says the detail is missing: {:?}",
        found.notes
    );
    assert!(
        found.notes.iter().any(|note| note.contains("B2C")),
        "a buyer with no GSTIN is named as such: {:?}",
        found.notes
    );
}

#[test]
fn a_shop_without_a_gstin_still_prints_but_says_what_the_paper_is() {
    let f = common::fixture_without_state();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Walk-in Customer",
            taxable: 10_000,
            gst_rate_bp: 0,
            ..SaleInput::default()
        },
    )
    .expect("sale");

    let found = bill(&f, &f.company, posted.voucher.id);
    assert_eq!(found.seller.gstin, None);
    assert!(
        found
            .notes
            .iter()
            .any(|note| note.contains("not a tax invoice")),
        "{:?}",
        found.notes
    );
}

#[test]
fn a_purchase_bill_reads_the_input_tax() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    let posted = voucher::purchase(
        &f.conn,
        &shop,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            supplier_gstin: Some("08AAACS1234F1Z1"),
            place_of_supply: Some("08"),
            taxable: 200_000,
            gst_rate_bp: 1200,
            ..PurchaseInput::default()
        },
    )
    .expect("purchase");

    let found = bill(&f, &shop, posted.voucher.id);
    assert_eq!(found.kind, VoucherType::Purchase);
    assert_eq!(found.buyer.name, "Shyam Supplies");
    assert_eq!(found.taxable, 200_000);
    assert_eq!(found.tax_rows[0].rate_bp, 1200);
    assert_eq!(found.tax_rows[0].cgst, 12_000, "input tax, same split");
    assert_eq!(found.tax_total, 24_000);
    assert_eq!(found.total, 224_000);
    assert_eq!(found.in_words, "Rupees Two Thousand Two Hundred Forty Only");
}

#[test]
fn a_credit_note_is_a_bill_against_the_shop() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    let posted = voucher::credit_note(
        &f.conn,
        &shop,
        &SaleInput {
            party: "Ram Traders",
            place_of_supply: Some("08"),
            taxable: 10_000,
            gst_rate_bp: 1800,
            narration: "Two pieces returned",
            ..SaleInput::default()
        },
    )
    .expect("credit note");

    let found = bill(&f, &shop, posted.voucher.id);
    assert_eq!(found.kind, VoucherType::CreditNote);
    assert_eq!(found.buyer.name, "Ram Traders");
    assert_eq!(found.taxable, 10_000);
    assert_eq!(found.total, 11_800, "what the shop gives back, as written");
    assert_eq!(found.in_words, "Rupees One Hundred Eighteen Only");
}

#[test]
fn a_cancelled_bill_is_not_printed_and_says_why() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            gst_rate_bp: 1800,
            ..SaleInput::default()
        },
    )
    .expect("sale");
    voucher::cancel(&f.conn, posted.voucher.id, "wrong rate, re-entered").expect("cancel");

    let error = Bill::build(&f.conn, &f.company, posted.voucher.id).expect_err("refused");
    let text = error.to_string();
    assert!(text.contains("cancelled"), "{text}");
    assert!(text.contains(&posted.voucher.number), "{text}");
    assert!(
        text.contains("wrong rate"),
        "the reason comes with it: {text}"
    );
}

#[test]
fn a_payment_voucher_is_not_a_bill() {
    let f = fixture();
    let posted = voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Cash",
            credit: "Capital",
            amount: 100_000,
            narration: "Opening capital",
            ..JournalInput::default()
        },
    )
    .expect("journal");

    let error = Bill::build(&f.conn, &f.company, posted.voucher.id).expect_err("refused");
    let text = error.to_string();
    assert!(text.contains("no bill to print"), "{text}");
}

#[test]
fn an_item_taxed_at_another_rate_is_flagged_not_corrected() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    an_item(&f, "Salt 1kg", Some("2501"), 500);

    // The item master says 5%, the bill charged 18%: the bill keeps the ledger's figure
    // and says so, because only the shopkeeper knows which of the two is wrong.
    let posted = voucher::sale_with_items(
        &f.conn,
        &shop,
        &SaleInput {
            party: "Ram Traders",
            place_of_supply: Some("08"),
            taxable: 10_000,
            gst_rate_bp: 1800,
            ..SaleInput::default()
        },
        &[NewLine::new("Salt 1kg", 2_000, 5_000)],
    )
    .expect("sale");

    let found = bill(&f, &shop, posted.voucher.id);
    assert_eq!(found.tax_rows[0].rate_bp, 1800, "the books are the truth");
    assert_eq!(found.tax_total, 1_800);
    assert!(
        found
            .notes
            .iter()
            .any(|note| note.contains("Salt 1kg") && note.contains("5%") && note.contains("18%")),
        "{:?}",
        found.notes
    );
}

#[test]
fn the_seller_is_read_fresh_from_the_books() {
    let f = fixture();
    a_shop_with_paper(&f);

    // The window may hold a company it loaded before the details were typed; the bill must
    // not. Reading the seller from the file is what keeps a stale window from printing a
    // bill with no address on it.
    let seller: Seller = bookself_core::bill::seller_of(&f.conn, f.company.id).expect("seller");
    assert_eq!(
        seller.address.as_deref(),
        Some("12, Johari Bazar\nJaipur 302003")
    );
    assert_eq!(
        seller.footer.as_deref(),
        Some("Goods once sold will not be taken back.")
    );
    assert_eq!(seller.name, "Test Traders");
    assert_eq!(seller.state_code.as_deref(), Some("08"));
}

#[test]
fn the_bill_totals_agree_with_the_ledger_it_came_from() {
    let f = fixture();
    let shop = a_shop_with_paper(&f);
    let posted = voucher::sale(
        &f.conn,
        &shop,
        &SaleInput {
            party: "Ram Traders",
            place_of_supply: Some("08"),
            taxable: 123_456,
            gst_rate_bp: 500,
            ..SaleInput::default()
        },
    )
    .expect("sale");

    let found = bill(&f, &shop, posted.voucher.id);
    assert_eq!(
        found.taxable + found.tax_total,
        found.total,
        "the paper adds up the way the voucher did"
    );
    assert_eq!(found.total, posted.voucher.total());
    assert_eq!(found.in_words, money::words(posted.voucher.total()));
}
