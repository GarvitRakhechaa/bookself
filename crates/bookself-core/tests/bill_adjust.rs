//! The bill's own arithmetic: a discount taken off the top before the tax, and the paisa a
//! rounded total moves onto the Round Off ledger.
//!
//! These are the two figures that change what posts, so they are tested at the engine rather
//! than in the window: the legs a sale writes, the bill the shop prints, and the HSN summary
//! the return is filed from all have to say the same thing.

mod common;

use bookself_core::bill::Bill;
use bookself_core::items::{self, NewItem};
use bookself_core::models::Side;
use bookself_core::voucher::{self, Discount, PurchaseInput, SaleInput};
use bookself_core::{bill_html, gstr1, ledger, stock};
use common::{fixture, FY_START};

fn leg(posted: &bookself_core::models::Voucher, ledger: &str, side: Side) -> i64 {
    posted
        .entries
        .iter()
        .find(|entry| entry.ledger_name == ledger && entry.side == side)
        .map(|entry| entry.amount)
        .unwrap_or(0)
}

fn an_item(f: &common::Fixture, name: &str, hsn: &str, rate_bp: i64) -> i64 {
    items::create(
        &f.conn,
        f.company.id,
        &NewItem {
            name,
            unit: "pcs",
            hsn: Some(hsn),
            gst_rate_bp: rate_bp,
            opening_qty: 100_000,
            opening_rate: 10_000,
        },
    )
    .expect("create item")
    .id
}

#[test]
fn the_discount_comes_off_before_the_tax() {
    let f = fixture();
    // Ten thousand rupees, ten percent off, eighteen percent GST: the tax is charged on the
    // nine thousand that is left, not on the ten the shop first asked for.
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 1_000_000,
            gst_rate_bp: 1800,
            discount: Discount::Percent(1000),
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");

    assert_eq!(leg(&posted.voucher, "Sales A/c", Side::Credit), 900_000);
    assert_eq!(leg(&posted.voucher, "CGST Output", Side::Credit), 81_000);
    assert_eq!(leg(&posted.voucher, "SGST Output", Side::Credit), 81_000);
    assert_eq!(
        leg(&posted.voucher, "Ram Traders", Side::Debit),
        1_062_000,
        "the party pays the discounted bill plus the tax on it"
    );

    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill");
    assert_eq!(bill.gross, 1_000_000);
    assert_eq!(bill.discount, 100_000);
    assert_eq!(bill.taxable, 900_000);
    assert_eq!(bill.tax_total, 162_000);
    assert_eq!(bill.total, 1_062_000);
}

#[test]
fn a_percent_discount_is_taken_to_the_paisa() {
    let f = fixture();
    // 2.5 percent of 1,234.56 is 30.864, which is 30.86 and not 30.87: half up at the paisa,
    // the same rule the tax follows.
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 123_456,
            gst_rate_bp: 0,
            discount: Discount::Percent(250),
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");

    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill");
    assert_eq!(bill.discount, 3_086);
    assert_eq!(bill.taxable, 120_370);
}

#[test]
fn the_round_off_ledger_credits_the_odd_paisa() {
    let f = fixture();
    // 1,234.56 rounds up to 1,235.00; the forty-four paise are credited to Round Off, which
    // is what keeps the voucher balanced.
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 123_456,
            gst_rate_bp: 0,
            round_off: true,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");

    assert_eq!(leg(&posted.voucher, "Ram Traders", Side::Debit), 123_500);
    assert_eq!(leg(&posted.voucher, "Sales A/c", Side::Credit), 123_456);
    assert_eq!(leg(&posted.voucher, "Round Off", Side::Credit), 44);
    assert!(ledger::find(&f.conn, f.company.id, "Round Off")
        .expect("look up")
        .is_some());

    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill");
    assert_eq!(bill.round_off, 44);
    assert_eq!(bill.total, 123_500);
}

#[test]
fn a_total_rounded_down_debits_the_round_off_ledger() {
    let f = fixture();
    // 1,234.40 rounds down to 1,234.00: the party is debited forty paise less than the sale,
    // so the same forty paise are debited from Round Off.
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 123_440,
            gst_rate_bp: 0,
            round_off: true,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");

    assert_eq!(leg(&posted.voucher, "Ram Traders", Side::Debit), 123_400);
    assert_eq!(leg(&posted.voucher, "Round Off", Side::Debit), 40);

    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill");
    assert_eq!(bill.round_off, -40);
}

#[test]
fn a_rounded_and_discounted_bill_still_balances() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 99_999,
            gst_rate_bp: 1800,
            discount: Discount::Amount(9_998),
            round_off: true,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");

    let debit: i64 = posted
        .voucher
        .entries
        .iter()
        .filter(|entry| entry.side == Side::Debit)
        .map(|entry| entry.amount)
        .sum();
    let credit: i64 = posted
        .voucher
        .entries
        .iter()
        .filter(|entry| entry.side == Side::Credit)
        .map(|entry| entry.amount)
        .sum();
    assert_eq!(debit, credit, "every voucher balances, rounded or not");

    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill");
    assert_eq!(bill.taxable, 90_001);
    assert_eq!(bill.round_off, -1, "1,06,201 rounds down to 1,06,200");
    assert_eq!(bill.round_off, bill.total - (bill.taxable + bill.tax_total));
}

#[test]
fn a_purchase_rounds_the_same_way() {
    let f = fixture();
    let posted = voucher::purchase(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Sharma Wholesale",
            taxable: 123_456,
            gst_rate_bp: 0,
            round_off: true,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("purchase");

    assert_eq!(
        leg(&posted.voucher, "Sharma Wholesale", Side::Credit),
        123_500
    );
    assert_eq!(leg(&posted.voucher, "Purchase A/c", Side::Debit), 123_456);
    assert_eq!(leg(&posted.voucher, "Round Off", Side::Debit), 44);
}

#[test]
fn a_discount_larger_than_the_bill_is_refused() {
    let f = fixture();
    let error = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            discount: Discount::Amount(110_000),
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect_err("a discount cannot be more than the bill");
    assert!(error.to_string().contains("more than the bill"), "{error}");
}

#[test]
fn a_discount_of_the_whole_bill_is_refused() {
    let f = fixture();
    let error = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            discount: Discount::Amount(100_000),
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect_err("a bill needs something left after the discount");
    assert!(error.to_string().contains("whole bill"), "{error}");
}

#[test]
fn an_itemised_bill_keeps_its_lines_equal_to_the_gross_value() {
    let f = fixture();
    an_item(&f, "Sugar", "1701", 1800);
    an_item(&f, "Jaggery", "1701", 1800);
    let lines = vec![
        stock::NewLine::new("Sugar", 2_000, 10_000),
        stock::NewLine::new("Jaggery", 500, 12_000),
    ];
    // 2,000 x 10,000 + 500 x 12,000 = 26,000 paise; the lines add up to the gross value, and
    // the discount comes off that, never off one line and not the other.
    let posted = voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 26_000,
            gst_rate_bp: 1800,
            discount: Discount::Percent(500),
            round_off: true,
            date: Some(FY_START),
            ..Default::default()
        },
        &lines,
    )
    .expect("sale with items");

    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill");
    assert!(bill.itemised);
    let printed: i64 = bill.lines.iter().map(|line| line.amount).sum();
    assert_eq!(printed, bill.gross);
    assert_eq!(bill.discount, 1_300);
    assert_eq!(bill.taxable, 24_700);
}

#[test]
fn the_item_lines_still_have_to_match_the_gross_value() {
    let f = fixture();
    an_item(&f, "Sugar", "1701", 1800);
    let lines = vec![stock::NewLine::new("Sugar", 2_000, 10_000)];
    let error = voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            // The lines are worth 20,000; a bill for 26,000 has a typo in it somewhere.
            taxable: 26_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
        &lines,
    )
    .expect_err("the lines and the figure must agree");
    assert!(error.to_string().contains("add up to"), "{error}");
}

#[test]
fn the_printed_bill_shows_the_discount_and_the_round_off() {
    let f = fixture();
    // 9,999.99 less ten percent is 8,999.99, the tax on it is 1,620.00, and 10,619.99 is a
    // total no shop asks for: the sheet says 10,620.00 and the paisa is on Round Off.
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 999_999,
            gst_rate_bp: 1800,
            discount: Discount::Percent(1000),
            round_off: true,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");

    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill");
    assert_eq!(bill.gross, 999_999);
    assert_eq!(bill.discount, 100_000);
    assert_eq!(bill.taxable, 899_999);
    assert_eq!(bill.round_off, 1, "one paisa rounds the bill up");
    assert_eq!(bill.total, 1_062_000);

    let html = bill_html::to_html(&bill, &bill_html::Labels::english());
    assert!(
        html.contains("Gross value"),
        "the gross value is on the paper"
    );
    assert!(html.contains("Less: discount"));
    assert!(html.contains("Round off"));
    assert!(html.contains("10,620.00"));
}

#[test]
fn table_12_spreads_the_discount_over_the_hsn_rows() {
    let f = fixture();
    an_item(&f, "Sugar", "1701", 1800);
    an_item(&f, "Tea", "0902", 1800);
    let lines = vec![
        stock::NewLine::new("Sugar", 1_000, 10_000),
        stock::NewLine::new("Tea", 1_000, 30_000),
    ];
    // 10,000 + 30,000 = 40,000 gross, five percent off: the return has to claim 38,000 across
    // the two HSN codes, or Table 12 would disagree with the bill it describes.
    let posted = voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 40_000,
            gst_rate_bp: 1800,
            discount: Discount::Percent(500),
            date: Some(FY_START),
            ..Default::default()
        },
        &lines,
    )
    .expect("sale with items");

    let bill = Bill::build(&f.conn, &f.company, posted.voucher.id).expect("bill");
    let period = gstr1::Period::new(2026, 4).expect("April 2026");
    let filed = gstr1::build(&f.conn, &f.company, &period).expect("gstr1");
    assert_eq!(
        filed.hsn.taxable(),
        bill.taxable,
        "the HSN rows add up to the bill's taxable value, discount and all"
    );
    let sugar = filed
        .hsn
        .rows
        .iter()
        .find(|row| row.hsn == "1701")
        .expect("sugar row");
    let tea = filed
        .hsn
        .rows
        .iter()
        .find(|row| row.hsn == "0902")
        .expect("tea row");
    assert_eq!(sugar.taxable, 9_500);
    assert_eq!(tea.taxable, 28_500);
}

#[test]
fn a_books_file_from_before_the_discount_gains_its_two_columns() {
    // A file written by 0.6.x: the voucher table predates the discount and the round-off.
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("old-books.db");
    {
        let conn = rusqlite::Connection::open(&path).expect("open raw db");
        conn.execute_batch(
            "CREATE TABLE company (
                 id                INTEGER PRIMARY KEY,
                 name              TEXT    NOT NULL UNIQUE,
                 fiscal_year_start TEXT    NOT NULL,
                 base_currency     TEXT    NOT NULL DEFAULT 'INR',
                 gstin             TEXT,
                 state_code        TEXT,
                 created_at        TEXT    NOT NULL
             );
             CREATE TABLE voucher (
                 id            INTEGER PRIMARY KEY,
                 company_id    INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
                 voucher_type  TEXT    NOT NULL,
                 number        TEXT    NOT NULL,
                 date          TEXT    NOT NULL,
                 narration     TEXT    NOT NULL DEFAULT '',
                 created_at    TEXT    NOT NULL,
                 cancelled_at  TEXT,
                 cancel_reason TEXT,
                 UNIQUE (company_id, voucher_type, number)
             );
             INSERT INTO company (name, fiscal_year_start, created_at)
                 VALUES ('Old Books', '2026-04-01', '2026-04-01T09:00:00Z');
             INSERT INTO voucher (company_id, voucher_type, number, date, narration, created_at)
                 VALUES (1, 'journal', 'JV-1', '2026-04-01', 'kept', '2026-04-01T09:00:00Z');
             PRAGMA user_version = 5;",
        )
        .expect("old schema");
    }

    let conn = bookself_core::db::init(&path).expect("carry the file forward");
    let columns: Vec<String> = conn
        .prepare("PRAGMA table_info(voucher)")
        .expect("table info")
        .query_map([], |row| row.get::<_, String>(1))
        .expect("columns")
        .collect::<rusqlite::Result<Vec<_>>>()
        .expect("read columns");
    assert!(columns.iter().any(|name| name == "discount_paise"));
    assert!(columns.iter().any(|name| name == "round_off_paise"));

    let packets: (i64, i64) = conn
        .query_row(
            "SELECT discount_paise, round_off_paise FROM voucher WHERE number = 'JV-1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("the voucher that was already there");
    assert_eq!(
        packets,
        (0, 0),
        "a voucher posted before the discount took none"
    );
}

#[test]
fn the_quote_says_what_the_post_will_do() {
    let f = fixture();
    let input = SaleInput {
        party: "Ram Traders",
        taxable: 1_000_000,
        gst_rate_bp: 1800,
        discount: Discount::Percent(1000),
        round_off: true,
        date: Some(FY_START),
        ..Default::default()
    };
    let quoted = voucher::quote_sale(&f.conn, &f.company, &input).expect("quote");
    let posted = voucher::sale(&f.conn, &f.company, &input).expect("sale");
    assert_eq!(quoted.gross, 1_000_000);
    assert_eq!(quoted.discount, 100_000);
    assert_eq!(quoted.taxable, 900_000);
    assert_eq!(quoted.total, posted.voucher.total());
}
