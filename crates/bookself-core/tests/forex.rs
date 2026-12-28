//! A bill written in dollars, and the rupees it becomes.
//!
//! Two promises hold the whole feature together, and every test here is one of them:
//!
//! 1. **The books are rupees.** Whatever the bill says, the legs that are posted are rupee
//!    legs, so every report, every return and every total in the app is exactly what it was
//!    before the shop ever sold abroad. The bill's own figures are kept beside them.
//! 2. **One rate, and the paisa goes to Round Off.** A shop that finds a stray paisa in a
//!    customer's balance has no way to explain it; a Round Off leg says what happened.
//!
//! Settlement is the second half: the bank never pays the number the bill was converted at, and
//! the difference has to land somewhere a shop can read ([`fx::EXCHANGE_DIFFERENCE`]).

mod common;

use bookself_core::bill::Bill;
use bookself_core::bill_html::{self, Labels};
use bookself_core::fx::{self, Settlement};
use bookself_core::gstr1::{self, Period};
use bookself_core::ledger;
use bookself_core::models::Side;
use bookself_core::voucher::{self, PurchaseInput, SaleInput};
use bookself_core::vouchers::{self, Vouchers};
use bookself_core::VoucherType;
use common::{fixture, Fixture, LATER};

/// A sale in dollars with no tax, so the arithmetic is the rate alone.
fn dollars(f: &Fixture, taxable: i64, rate: &str) -> voucher::Posted {
    voucher::sale_in_currency(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable,
            gst_rate_bp: 0,
            narration: "Export invoice",
            ..SaleInput::default()
        },
        "USD",
        fx::parse_rate(rate).expect("a rate"),
    )
    .expect("sale in dollars")
}

fn entry_of<'a>(
    voucher: &'a bookself_core::Voucher,
    ledger_name: &str,
) -> &'a bookself_core::Entry {
    voucher
        .entries
        .iter()
        .find(|entry| entry.ledger_name == ledger_name)
        .unwrap_or_else(|| panic!("no {ledger_name} leg in {}", voucher.number))
}

// ---------------------------------------------------------------------------
// the bill
// ---------------------------------------------------------------------------

/// USD 100.00 at 83.25 is 8,325.00, and that is what the two legs say.
#[test]
fn a_bill_in_dollars_posts_its_legs_in_rupees() {
    let f = fixture();
    let posted = voucher::sale_in_currency(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000, // USD 100.00
            gst_rate_bp: 0,
            narration: "Export invoice",
            ..SaleInput::default()
        },
        "USD",
        fx::parse_rate("83.25").unwrap(),
    )
    .expect("sale in dollars");

    assert_eq!(
        posted.voucher.total(),
        832_500,
        "100 dollars at 83.25 is 8325 rupees"
    );
    assert_eq!(entry_of(&posted.voucher, "Ram Traders").amount, 832_500);
    assert_eq!(entry_of(&posted.voucher, "Sales A/c").amount, 832_500);
    assert_eq!(
        entry_of(&posted.voucher, "Ram Traders").side,
        bookself_core::Side::Debit
    );
    assert_eq!(
        entry_of(&posted.voucher, "Sales A/c").side,
        bookself_core::Side::Credit
    );
}

/// The bill keeps its own figures beside the rupee legs: what it was written in, at what rate,
/// and for how much. A reprint has to say what the first print said.
#[test]
fn the_bill_keeps_its_own_figures_beside_the_rupee_legs() {
    let f = fixture();
    let posted = dollars(&f, 10_000, "83.25");
    let stored = voucher::get(&f.conn, posted.voucher.id).expect("the voucher back");

    assert_eq!(stored.currency.as_deref(), Some("USD"));
    assert_eq!(stored.fx_rate_micro, 83_250_000);
    assert_eq!(stored.fx_total, 10_000, "one hundred dollars, in cents");
}

/// A rupee bill says nothing about currencies, and storing `"INR"` on it would be a claim that
/// it had been converted.
#[test]
fn a_rupee_bill_carries_no_currency() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            gst_rate_bp: 0,
            narration: "Ordinary sale",
            ..SaleInput::default()
        },
    )
    .expect("sale");

    assert_eq!(posted.voucher.currency, None);
    assert_eq!(posted.voucher.fx_rate_micro, 0);
    assert_eq!(posted.voucher.fx_total, 0);
    assert_eq!(posted.voucher.total(), 10_000);
}

/// The GST on a foreign bill is charged in the bill's own currency and converted with
/// everything else -- and when the three legs do not add up to the paisa, the difference goes
/// to Round Off rather than into whoever is holding it.
///
/// USD 5.55 at 83.1234 is 461.33 and change; the halves of the 1.00 tax convert to 41.56 each,
/// so the credits come to one paisa less than the debit. One paisa, on Round Off.
#[test]
fn the_paisa_the_rounding_leaves_over_goes_to_round_off() {
    let f = fixture();
    let posted = voucher::sale_in_currency(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 555,
            gst_rate_bp: 1800,
            narration: "Export invoice",
            ..SaleInput::default()
        },
        "USD",
        fx::parse_rate("83.1234").unwrap(),
    )
    .expect("sale in dollars");

    // 655 hundredths at 83.1234 is 54,445.827 -> 54,446; the legs it has to cover are
    // 555 -> 46,133, 50 -> 4,156 and 50 -> 4,156, which is 54,445.
    assert_eq!(entry_of(&posted.voucher, "Ram Traders").amount, 54_446);
    let round_off = entry_of(&posted.voucher, "Round Off");
    assert_eq!(round_off.amount, 1);
    assert_eq!(round_off.side, bookself_core::Side::Credit);
    assert_eq!(
        posted.voucher.total(),
        54_446,
        "debits and credits still agree"
    );

    let note = posted
        .notes
        .iter()
        .find(|note| note.contains("Round Off"))
        .expect("a note about the paisa");
    assert!(note.contains("83.1234"), "{note}");
}

/// A purchase is the same bill the other way round: the supplier is a creditor, and the rupees
/// are what the shop paid.
#[test]
fn a_purchase_in_dollars_is_the_mirror_of_a_sale() {
    let f = fixture();
    let posted = voucher::purchase_in_currency(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Acme Exports",
            taxable: 20_000, // USD 200.00
            gst_rate_bp: 0,
            narration: "Imported parts",
            ..PurchaseInput::default()
        },
        "USD",
        fx::parse_rate("80").unwrap(),
    )
    .expect("purchase in dollars");

    assert_eq!(posted.voucher.total(), 1_600_000);
    assert_eq!(
        entry_of(&posted.voucher, "Purchase A/c").side,
        bookself_core::Side::Debit
    );
    assert_eq!(
        entry_of(&posted.voucher, "Acme Exports").side,
        bookself_core::Side::Credit
    );
    assert_eq!(posted.voucher.currency.as_deref(), Some("USD"));
    assert_eq!(posted.voucher.fx_rate_micro, 80_000_000);
    assert_eq!(posted.voucher.fx_total, 20_000);
}

// ---------------------------------------------------------------------------
// what is refused, and why
// ---------------------------------------------------------------------------

/// A bill in dollars with no rate is a bill whose rupee value nobody knows. This app does not
/// fetch one, and it does not guess: it refuses (forex scope, D3).
#[test]
fn a_currency_without_a_rate_is_refused() {
    let f = fixture();
    let refused = voucher::sale_in_currency(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            gst_rate_bp: 0,
            narration: "Export invoice",
            ..SaleInput::default()
        },
        "USD",
        0,
    )
    .expect_err("no rate");

    assert!(format!("{refused}").contains("needs a rate"), "{refused}");
}

/// The books' own currency is not a foreign currency: a rupee bill has no rate to be converted
/// at, and saying otherwise is how a shop ends up with a rupee bill wearing a rate.
#[test]
fn the_books_own_currency_is_not_a_foreign_currency() {
    let f = fixture();
    let refused = voucher::sale_in_currency(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            gst_rate_bp: 0,
            narration: "Ordinary sale",
            ..SaleInput::default()
        },
        "INR",
        fx::parse_rate("83.25").unwrap(),
    )
    .expect_err("INR");

    assert!(
        format!("{refused}").contains("books are kept in"),
        "{refused}"
    );
}

/// A code this shop does not bill in is refused by name, not converted at somebody else's rate.
#[test]
fn a_currency_the_shop_does_not_bill_in_is_refused() {
    let f = fixture();
    let refused = voucher::sale_in_currency(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            gst_rate_bp: 0,
            narration: "Export invoice",
            ..SaleInput::default()
        },
        "XYZ",
        fx::parse_rate("83.25").unwrap(),
    )
    .expect_err("XYZ");

    assert!(format!("{refused}").contains("XYZ"), "{refused}");
}

/// The rate the shop types is the rate that is stored, to six decimals of a rupee.
#[test]
fn the_rate_the_shop_types_is_the_rate_that_is_stored() {
    let f = fixture();
    let posted = dollars(&f, 10_000, "83.1234");
    let stored = voucher::get(&f.conn, posted.voucher.id).expect("the voucher back");

    assert_eq!(stored.fx_rate_micro, 83_123_400);
    assert_eq!(fx::rate_text(stored.fx_rate_micro), "83.1234");
}

/// The seeded list is the list, and the books' own currency is first.
#[test]
fn the_currency_list_is_seeded_with_the_books_own_first() {
    let f = fixture();
    let currencies = fx::list(&f.conn).expect("currencies");

    assert_eq!(currencies.len(), fx::SEED.len());
    assert_eq!(currencies[0].code, fx::BASE);
    assert!(currencies[0].is_base);
    assert_eq!(currencies.iter().filter(|c| c.is_base).count(), 1);
    assert!(currencies.iter().any(|c| c.code == "USD"));
    assert_eq!(
        fx::get(&f.conn, "usd").expect("case-insensitive").decimals,
        2
    );
}

/// A foreign bill goes through the vouchers file with its currency, its rate and its own total,
/// and comes back the same bill -- the legs are not converted a second time on the way in.
#[test]
fn a_bill_in_another_currency_survives_the_vouchers_file() {
    let source = fixture();
    let posted = dollars(&source, 10_000, "83.25");
    let target = fixture();

    let masters =
        bookself_core::masters::Masters::read(&source.conn, &source.company).expect("masters");
    bookself_core::masters::import(&target.conn, &target.company, &masters).expect("masters in");

    let document = Vouchers::read(&source.conn, &source.company).expect("vouchers");
    assert_eq!(document.vouchers[0].currency.as_deref(), Some("USD"));
    vouchers::import(&target.conn, &target.company, &document).expect("import");

    let landed = voucher::get_by_number(&target.conn, target.company.id, &posted.voucher.number)
        .expect("the voucher in the new books");
    assert_eq!(landed.currency.as_deref(), Some("USD"));
    assert_eq!(landed.fx_rate_micro, 83_250_000);
    assert_eq!(landed.fx_total, 10_000);
    assert_eq!(landed.total(), 832_500, "the legs were already rupees");
}

/// A file that says a bill is in dollars **and** carries item lines is refused: the shelf is
/// valued in rupees, and one line cannot be in two currencies at once.
/// An item on the shelf, so a bill can carry its invoice detail. Returns it, because the
/// shelf's own figures are part of what these tests check.
fn sugar(f: &Fixture, opening_qty: i64, opening_rate: i64) -> bookself_core::models::Item {
    bookself_core::items::create(
        &f.conn,
        f.company.id,
        &bookself_core::items::NewItem {
            unit: "kg",
            hsn: Some("1701"),
            gst_rate_bp: 0,
            opening_qty,
            opening_rate,
            ..bookself_core::items::NewItem::new("Sugar 1kg")
        },
    )
    .expect("item")
}

/// A bill in dollars with its item lines moves the shelf in rupees: the line keeps the dollars
/// the invoice states, and the rupees they became sit beside them, because every report and
/// the stock book are rupees (docs/forex-scope.md, F2).
#[test]
fn a_foreign_bill_carries_its_item_lines_and_the_shelf_is_rupees() {
    let f = fixture();
    let item = sugar(&f, 100_000, 4_500); // 100 kg at 45.00 on the shelf

    let posted = voucher::purchase_with_items_in_currency(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Acme Exports",
            taxable: 11_800, // USD 118.00
            gst_rate_bp: 0,
            narration: "Imported sugar",
            ..PurchaseInput::default()
        },
        &[bookself_core::NewLine::new("Sugar 1kg", 2_000, 5_900)], // 2 kg at USD 59.00
        "USD",
        fx::parse_rate("83.25").expect("a rate"),
    )
    .expect("a bill in dollars with lines");

    // The bill keeps its own figures: 118.00 dollars.
    assert_eq!(posted.voucher.fx_total, 11_800);
    let (rate, amount, base_rate, base_amount) = f
        .conn
        .query_row(
            "SELECT rate, amount, base_rate, base_amount FROM voucher_line WHERE voucher_id = ?1",
            [posted.voucher.id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            },
        )
        .expect("the line");
    // Cents on the bill, rupees beside them: 59.00 and 118.00 dollars at 83.25.
    assert_eq!((rate, amount), (5_900, 11_800));
    assert_eq!(
        base_rate, 491_175,
        "59.00 dollars is 4,911.75 rupees a kilo"
    );
    assert_eq!(base_amount, 982_350, "118.00 dollars is 9,823.50 rupees");
    // The rupee line and the rupee leg that posted are the same money.
    assert_eq!(
        base_amount,
        entry_of(&posted.voucher, "Purchase A/c").amount
    );
    // And the shelf: 102 kg, worth what it was worth plus what came in.
    let position = bookself_core::stock::position(&f.conn, item.id).expect("position");
    assert_eq!(position.qty, 102_000);
    assert_eq!(position.value, 450_000 + 982_350);
}

/// Converting each line on its own leaves a paisa over sometimes; the lines still have to add
/// up to the rupee value of the goods to the paisa, or the stock book and the bill disagree.
#[test]
fn the_paisa_the_line_conversion_leaves_over_lands_on_a_line() {
    let f = fixture();
    // Three items, so the same-item-twice rule stays out of the way.
    sugar(&f, 1_000_000, 4_500);
    for name in ["Rice 1kg", "Salt 1kg"] {
        bookself_core::items::create(
            &f.conn,
            f.company.id,
            &bookself_core::items::NewItem {
                unit: "kg",
                gst_rate_bp: 0,
                opening_qty: 1_000_000,
                opening_rate: 4_500,
                ..bookself_core::items::NewItem::new(name)
            },
        )
        .expect("item");
    }

    let posted = voucher::sale_with_items_in_currency(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 6_666, // three lines of cents, USD 66.66
            gst_rate_bp: 0,
            narration: "Three odd lines",
            ..SaleInput::default()
        },
        &[
            bookself_core::NewLine::new("Sugar 1kg", 1_000, 1_111),
            bookself_core::NewLine::new("Rice 1kg", 1_000, 2_222),
            bookself_core::NewLine::new("Salt 1kg", 1_000, 3_333),
        ],
        "USD",
        fx::parse_rate("83.1234").expect("a rate"),
    )
    .expect("three lines that do not convert cleanly");

    let lines = bookself_core::stock::lines_of(&f.conn, posted.voucher.id).expect("lines");
    let worth: i64 = lines.iter().map(|line| line.base_amount).sum();
    assert_eq!(
        worth,
        entry_of(&posted.voucher, "Sales A/c").amount,
        "the lines add up to the rupee value that posted, to the paisa"
    );
    assert_eq!(worth, 554_101, "6,666 cents at 83.1234 is 5,541.01 rupees");
}

/// The vouchers file carries a foreign bill's lines as the bill states them, and the rupees
/// are worked out again on the way in -- so a round trip lands the same paisa on the shelf.
#[test]
fn a_bill_in_dollars_carries_its_item_lines_through_the_file() {
    let source = fixture();
    sugar(&source, 100_000, 4_500);
    voucher::sale_with_items(
        &source.conn,
        &source.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 9_000,
            gst_rate_bp: 0,
            narration: "Sugar",
            ..SaleInput::default()
        },
        &[bookself_core::NewLine::new("Sugar 1kg", 2_000, 4_500)],
    )
    .expect("sale");

    let mut document = Vouchers::read(&source.conn, &source.company).expect("vouchers");
    document.vouchers[0].currency = Some("USD".to_string());
    document.vouchers[0].fx_rate_micro = 83_250_000;
    document.vouchers[0].fx_total = 10_000;

    let target = fixture();
    let masters =
        bookself_core::masters::Masters::read(&source.conn, &source.company).expect("masters");
    bookself_core::masters::import(&target.conn, &target.company, &masters).expect("masters in");

    vouchers::import(&target.conn, &target.company, &document).expect("the file comes in");
    let voucher =
        voucher::get_by_number(&target.conn, target.company.id, "SAL-0001").expect("the voucher");
    let lines = bookself_core::stock::lines_of(&target.conn, voucher.id).expect("lines");
    assert_eq!(lines.len(), 1);
    // The bill's own figures are still there -- they are what the file carries -- and the
    // rupees were worked out again on the way in: 90.00 dollars at 83.25 is 7,492.50.
    assert_eq!((lines[0].rate, lines[0].amount), (4_500, 9_000));
    assert_eq!(
        (lines[0].base_rate, lines[0].base_amount),
        (374_625, 749_250)
    );
}

// ---------------------------------------------------------------------------
// the paper, and the return
// ---------------------------------------------------------------------------

/// The paper says both figures: what the customer owes, and the rupees the books hold. A bill
/// that printed only one of them is a bill somebody has to re-type (F3).
#[test]
fn the_paper_says_what_the_bill_was_written_in() {
    let f = fixture();
    let posted = voucher::sale_in_currency(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000, // USD 100.00
            gst_rate_bp: 1800,
            narration: "Export invoice",
            ..SaleInput::default()
        },
        "USD",
        fx::parse_rate("83.25").unwrap(),
    )
    .expect("sale in dollars");

    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("the bill");
    let foreign = bill.fx.as_ref().expect("the bill was written in dollars");
    assert_eq!(foreign.code, "USD");
    assert_eq!(foreign.amount_text(), "118.00", "the customer's own total");
    assert_eq!(foreign.rate_text(), "83.25");
    assert_eq!(bill.total, 982_350, "and the rupees that were posted");

    // The text copy is wrapped at 32 columns, so the line is read flat.
    let labels = Labels::english();
    let text = bill_html::to_text(&bill, &labels);
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("Billed in USD 118.00 at 83.25 = Rs 9,823.50"),
        "{flat}"
    );
    assert!(bill_html::to_html(&bill, &labels).contains("Billed in USD 118.00 at 83.25"));
    assert!(bill_html::to_thermal(&bill, &labels).contains("Billed in USD 118.00 at 83.25"));
}

/// A rupee bill says nothing about currencies: the line is not printed at all.
#[test]
fn a_rupee_bill_prints_no_currency_line() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            gst_rate_bp: 1800,
            narration: "Ordinary sale",
            ..SaleInput::default()
        },
    )
    .expect("sale");

    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("the bill");
    assert!(bill.fx.is_none());
    let text = bill_html::to_text(&bill, &Labels::english());
    assert!(!text.contains("Billed in"), "{text}");
}

/// The return is filed in rupees at the invoice's own rate: the portal wants rupees, and the
/// rate on the invoice is the one that was charged (F2).
#[test]
fn the_gst_return_is_in_rupees_at_the_invoice_rate() {
    let f = fixture();
    voucher::sale_in_currency(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000, // USD 100.00
            gst_rate_bp: 1800,
            date: Some("2026-12-06"),
            narration: "Export invoice",
            ..SaleInput::default()
        },
        "USD",
        fx::parse_rate("83.25").unwrap(),
    )
    .expect("sale in dollars");

    let period = Period::new(2026, 12).expect("a month");
    let return_ = gstr1::build(&f.conn, &f.company, &period).expect("the return");

    // 100 dollars of goods and 18 dollars of tax, at 83.25: 8,325.00 and 1,498.50.
    assert_eq!(return_.totals.invoices, 1);
    assert_eq!(return_.totals.taxable, 832_500);
    assert_eq!(return_.totals.cgst + return_.totals.sgst, 149_850);
    assert_eq!(return_.totals.igst, 0);
    assert_eq!(return_.totals.value, 982_350);
    assert_eq!(return_.b2cs[0].pos, "08", "the shop's own state");
    assert_eq!(return_.b2cs[0].rate_bp, 1800);
    gstr1::check_against_books(&f.conn, &f.company, &return_)
        .expect("the return agrees with the books");
}

// ---------------------------------------------------------------------------
// the preview, which must promise what the post writes
// ---------------------------------------------------------------------------

/// The window quotes in rupees at the rate on the form, and the post writes exactly that: the
/// figures are converted by the same rule, round-off paisa included, so the shopkeeper is never
/// shown a number the books will not take.
#[test]
fn the_preview_promises_what_the_post_writes() {
    let f = fixture();
    let input = SaleInput {
        party: "Ram Traders",
        taxable: 555, // USD 5.55
        gst_rate_bp: 1800,
        narration: "Export invoice",
        ..SaleInput::default()
    };
    let rate = fx::parse_rate("83.1234").unwrap();
    let quoted = voucher::quote_sale(&f.conn, &f.company, &input).expect("the bill's own quote");
    let quote = voucher::quote_at_rate(&f.conn, quoted, "USD", rate).expect("converted");
    let posted =
        voucher::sale_in_currency(&f.conn, &f.company, &input, "USD", rate).expect("the post");

    assert_eq!(quote.total, posted.voucher.total());
    assert_eq!(quote.taxable, entry_of(&posted.voucher, "Sales A/c").amount);
    assert_eq!(quote.cgst, entry_of(&posted.voucher, "CGST Output").amount);
    assert_eq!(quote.sgst, entry_of(&posted.voucher, "SGST Output").amount);
    // The bill's own rupees round to 6.00, so the round-off figure carries the 45 paise it
    // moved, converted and signed: the preview and the post must agree on it, and on the side
    // its sign means.
    let round_off = entry_of(&posted.voucher, "Round Off");
    assert_eq!(round_off.amount, quote.round_off.abs());
    assert_eq!(
        round_off.side,
        if quote.round_off > 0 {
            Side::Credit
        } else {
            Side::Debit
        },
        "the round-off figure means the side its sign means"
    );
    assert_eq!(
        quote.taxable + quote.cgst + quote.sgst + quote.round_off,
        quote.total,
        "the preview adds up, as the voucher it promises does"
    );
    assert!(
        quote.notes.iter().any(|note| note.contains("USD 6.55")),
        "the preview says what the bill was written in: {:?}",
        quote.notes
    );
}

// ---------------------------------------------------------------------------
// the readers: the statement's currency column, and the dashboard's forex figure
// ---------------------------------------------------------------------------

/// A party's statement says which of its vouchers were written in another currency, and which
/// were rupees, without changing a single figure: the rupees are what is owed either way.
#[test]
fn the_statement_says_which_currency_the_voucher_was_written_in() {
    let f = fixture();
    // A dollar bill and a rupee bill on the same account.
    dollars(&f, 10_000, "83.25");
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 0,
            narration: "Local sale",
            ..SaleInput::default()
        },
    )
    .expect("a rupee sale");

    let statement =
        bookself_core::reports::ledger_statement(&f.conn, f.company.id, "Ram Traders", None, None)
            .expect("the statement");
    let currencies: Vec<&str> = statement
        .rows
        .iter()
        .map(|row| row.currency.as_str())
        .collect();

    assert!(currencies.contains(&"USD @ 83.25"), "{currencies:?}");
    assert!(
        currencies.contains(&""),
        "the rupee bill says nothing: {currencies:?}"
    );
    // And the rupees in the statement are the rupees the bill posted: a debtor owes both.
    assert_eq!(statement.closing, 832_500 + 100_000);
}

/// The dashboard names the forex figure only once there is one: a shop that has settled a bill
/// in another currency sees what settling made or cost it, and a shop that has not sees no
/// zero card at all.
#[test]
fn the_dashboard_names_the_forex_figure_once_there_is_one() {
    let f = fixture();
    let quiet = bookself_core::reports::snapshot(&f.conn, &f.company).expect("a snapshot");
    assert_eq!(quiet.exchange_difference, None, "nothing settled yet");

    // The bank paid 8,500.00 for a bill worth 8,325.00: 175.00 made on the rate.
    let posted = dollars(&f, 10_000, "83.25");
    settle(&f, &posted.voucher.number, 850_000);
    let gain = bookself_core::reports::snapshot(&f.conn, &f.company).expect("a snapshot");
    assert_eq!(gain.exchange_difference, Some(17_500), "a gain is positive");

    // A second bill, settled for less than it was worth: 325.00 lost on the rate.
    let second = voucher::sale_in_currency(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            gst_rate_bp: 0,
            narration: "Second export",
            ..SaleInput::default()
        },
        "USD",
        fx::parse_rate("83.25").expect("a rate"),
    )
    .expect("a second bill");
    settle(&f, &second.voucher.number, 800_000);
    let net = bookself_core::reports::snapshot(&f.conn, &f.company).expect("a snapshot");
    assert_eq!(
        net.exchange_difference,
        Some(17_500 - 32_500),
        "the two settlements net off on one ledger"
    );
}

/// The mirror: a purchase previews the same way round, and the round-off figure carries the
/// sign a purchase's total rounds by.
#[test]
fn a_purchase_preview_converts_the_same_way() {
    let f = fixture();
    let input = PurchaseInput {
        supplier: "Acme Exports",
        taxable: 20_000, // USD 200.00
        gst_rate_bp: 1800,
        narration: "Imported parts",
        ..PurchaseInput::default()
    };
    let rate = fx::parse_rate("80").unwrap();
    let quoted = voucher::quote_purchase(&f.conn, &f.company, &input).expect("its own quote");
    let quote = voucher::quote_at_rate(&f.conn, quoted, "USD", rate).expect("converted");
    let posted =
        voucher::purchase_in_currency(&f.conn, &f.company, &input, "USD", rate).expect("the post");

    assert_eq!(quote.total, posted.voucher.total());
    assert_eq!(
        quote.taxable,
        entry_of(&posted.voucher, "Purchase A/c").amount
    );
    assert_eq!(quote.cgst, entry_of(&posted.voucher, "CGST Input").amount);
    assert_eq!(quote.total, 1_888_000, "236 dollars at 80 is 18,880 rupees");
}

// ---------------------------------------------------------------------------
// settlement: what the bank actually paid
// ---------------------------------------------------------------------------

fn settle(f: &Fixture, invoice: &str, received: i64) -> fx::Settled {
    fx::settle(
        &f.conn,
        &f.company,
        &Settlement {
            invoice,
            received,
            date: Some(LATER),
            narration: "",
            number: None,
        },
    )
    .expect("settled")
}

/// The bill was worth 8,325.00 and the bank paid 8,000.00: the 325.00 the currency cost goes to
/// Exchange Difference, and the customer is square.
#[test]
fn settling_for_less_than_the_bill_books_the_loss_to_exchange_difference() {
    let f = fixture();
    let posted = dollars(&f, 10_000, "83.25");
    let settled = settle(&f, &posted.voucher.number, 800_000);

    assert_eq!(settled.expected, 832_500);
    assert_eq!(settled.received, 800_000);
    assert_eq!(settled.difference, -32_500);
    assert_eq!(settled.currency, "USD");

    let journal = settled.journal.expect("a journal for the difference");
    assert_eq!(journal.voucher_type, VoucherType::Journal);
    assert_eq!(journal.total(), 32_500);
    assert_eq!(
        entry_of(&journal, fx::EXCHANGE_DIFFERENCE).side,
        bookself_core::Side::Debit,
        "a short payment is an expense"
    );
    assert_eq!(
        entry_of(&journal, "Ram Traders").side,
        bookself_core::Side::Credit
    );
    assert!(ledger::find(&f.conn, f.company.id, fx::EXCHANGE_DIFFERENCE)
        .expect("ledger")
        .is_some());
}

/// Paid more than the bill was worth: the same ledger, credited, which is a negative expense.
#[test]
fn settling_for_more_than_the_bill_books_the_gain_to_exchange_difference() {
    let f = fixture();
    let posted = dollars(&f, 10_000, "83.25");
    let settled = settle(&f, &posted.voucher.number, 850_000);

    assert_eq!(settled.difference, 17_500);
    let journal = settled.journal.expect("a journal");
    assert_eq!(
        entry_of(&journal, fx::EXCHANGE_DIFFERENCE).side,
        bookself_core::Side::Credit
    );
    assert_eq!(
        entry_of(&journal, "Ram Traders").side,
        bookself_core::Side::Debit
    );
}

/// Paid exactly: nothing is written, because a journal for zero is a number to explain later.
#[test]
fn settling_exactly_books_nothing() {
    let f = fixture();
    let posted = dollars(&f, 10_000, "83.25");
    let before = voucher::count(&f.conn, f.company.id).expect("count");

    let settled = settle(&f, &posted.voucher.number, 832_500);
    assert_eq!(settled.difference, 0);
    assert!(settled.journal.is_none());
    assert_eq!(
        voucher::count(&f.conn, f.company.id).expect("count"),
        before
    );
}

/// A rupee bill has no rate to settle at: what the bank paid is what it was worth.
#[test]
fn a_rupee_bill_cannot_be_settled_at_a_rate() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            gst_rate_bp: 0,
            narration: "Ordinary sale",
            ..SaleInput::default()
        },
    )
    .expect("sale");

    let refused = fx::settle(
        &f.conn,
        &f.company,
        &Settlement {
            invoice: &posted.voucher.number,
            received: 9_000,
            date: Some(LATER),
            narration: "",
            number: None,
        },
    )
    .expect_err("a rupee bill");
    assert!(format!("{refused}").contains("rupee bill"), "{refused}");
}

/// Two settlements, one ledger: the shop reads the total the currency cost it in one place.
#[test]
fn there_is_one_exchange_difference_ledger_for_every_settlement() {
    let f = fixture();
    let first = dollars(&f, 10_000, "83.25");
    settle(&f, &first.voucher.number, 800_000);
    let second = dollars(&f, 5_000, "83.25");
    settle(&f, &second.voucher.number, 400_000);

    let count: i64 = f
        .conn
        .query_row(
            "SELECT COUNT(*) FROM ledger WHERE company_id = ?1 AND name = ?2",
            rusqlite::params![f.company.id, fx::EXCHANGE_DIFFERENCE],
            |row| row.get(0),
        )
        .expect("count ledgers");
    assert_eq!(count, 1);
}
