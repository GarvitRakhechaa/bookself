//! The stock journal: goods move and no money does (m113).
//!
//! A journal is the fourth voucher that posts nothing to the ledger book -- the three documents
//! are the other three -- and the only one whose **lines carry their own direction**. These
//! tests hold the promises that make it safe to have such a voucher at all: it never touches the
//! trial balance, the shelf moves by exactly what it says, it is valued at the moving average
//! and never at a rate somebody typed, a short shelf warns instead of stopping, cancelling puts
//! the goods back, and a file carries it out and back in with the signs still on the lines.

mod common;

use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::items::{self, NewItem};
use bookself_core::models::Item;
use bookself_core::reports;
use bookself_core::stock::{self, NewLine, SignedLine};
use bookself_core::voucher::{
    self, Adjust, Fx, JournalInput, LineInput, PurchaseInput, StockJournalInput,
};
use bookself_core::vouchers::{self, Vouchers};
use bookself_core::{money, Side, VoucherType};
use common::{fixture, Fixture, FY_START, LATER};

/// An item with an opening stock, so a test starts from a shelf that is not empty.
fn an_item(f: &Fixture, name: &str, opening_qty: i64, opening_rate: i64) -> Item {
    items::create(
        &f.conn,
        f.company.id,
        &NewItem {
            unit: "kg",
            opening_qty,
            opening_rate,
            ..NewItem::new(name)
        },
    )
    .expect("item")
}

/// Forty-five rupees a kilo, 100 kg on the shelf: 4,500 paise a unit, 4,50,000 paise of value.
fn sugar(f: &Fixture) -> Item {
    an_item(f, "Sugar 1kg", 100_000, 4_500)
}

/// A journal over the lines given, each a name and a **signed** quantity.
fn journal(f: &Fixture, lines: &[(&str, i64)]) -> voucher::Posted {
    journal_on(f, LATER, lines)
}

fn journal_on(f: &Fixture, date: &str, lines: &[(&str, i64)]) -> voucher::Posted {
    let signed: Vec<SignedLine<'_>> = lines
        .iter()
        .map(|(item, quantity)| SignedLine {
            item,
            quantity: *quantity,
            rate: None,
        })
        .collect();
    voucher::stock_journal(
        &f.conn,
        &f.company,
        &StockJournalInput {
            date: Some(date),
            narration: "stock journal",
            number: None,
        },
        &signed,
    )
    .expect("stock journal")
}

fn shelf(f: &Fixture, item: &Item) -> stock::Position {
    stock::position(&f.conn, item.id).expect("position")
}

/// A shop that already has some books: capital in, and sugar bought and paid for.
fn a_shop_with_books(f: &Fixture) -> Item {
    let item = sugar(f);
    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Cash",
            credit: "Capital",
            amount: money::parse_amount("500000").expect("amount"),
            date: Some(FY_START),
            narration: "opening capital",
            number: None,
        },
    )
    .expect("capital");
    voucher::purchase_with_items(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable: 450_000,
            date: Some(FY_START),
            ..PurchaseInput::default()
        },
        &[NewLine::new("Sugar 1kg", 100_000, 4_500)],
    )
    .expect("purchase");
    item
}

// 1 ---------------------------------------------------------------------------
#[test]
fn a_stock_journal_posts_no_money_and_no_ledger_line() {
    let f = fixture();
    let item = a_shop_with_books(&f);
    let before = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");

    let posted = journal(&f, &[("Sugar 1kg", -20_000)]);

    assert!(
        posted.voucher.entries.is_empty(),
        "a stock journal posts no ledger line at all, and this one posted {}",
        posted.voucher.entries.len()
    );
    assert_eq!(posted.voucher.total(), 0, "a journal moves no money");
    assert_eq!(posted.voucher.voucher_type, VoucherType::StockJournal);

    let after = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");
    assert_eq!(before.rows, after.rows, "not one ledger balance may move");
    assert_eq!(before.total_debit, after.total_debit);
    assert_eq!(before.total_credit, after.total_credit);
    // The shelf did move, all the same: 100 kg of opening stock plus the 100 kg this shop
    // bought, less the 20 kg written off.
    assert_eq!(shelf(&f, &item).qty, 180_000);
}

// 2 ---------------------------------------------------------------------------
#[test]
fn the_shelf_moves_by_what_the_journal_says() {
    let f = fixture();
    let item = sugar(&f);
    let first = shelf(&f, &item);
    assert_eq!((first.qty, first.value), (100_000, 450_000));

    journal(&f, &[("Sugar 1kg", 25_000)]);
    let up = shelf(&f, &item);
    assert_eq!(up.qty, 125_000, "the 100 kg of opening stock plus 25 kg");
    // `in_qty` is what came in on vouchers; the opening stock is not a voucher.
    assert_eq!(up.in_qty, 25_000);

    journal(&f, &[("Sugar 1kg", -5_000)]);
    let down = shelf(&f, &item);
    assert_eq!(down.qty, 120_000, "5 kg went out");
    assert_eq!(down.out_qty, 5_000);
}

// 3 ---------------------------------------------------------------------------
#[test]
fn a_damaged_line_takes_the_value_out_at_the_moving_average() {
    let f = fixture();
    let item = sugar(&f);

    // 20 kg written off: 20 x 45.00 = 900.00, to the paisa, with no rate typed anywhere.
    let posted = journal(&f, &[("Sugar 1kg", -20_000)]);
    let lines = stock::lines_of(&f.conn, posted.voucher.id).expect("lines");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].quantity, -20_000);
    assert_eq!(
        lines[0].rate, 4_500,
        "the shelf's average, not a typed rate"
    );
    assert_eq!(lines[0].amount, 90_000);

    let after = shelf(&f, &item);
    assert_eq!(after.qty, 80_000);
    assert_eq!(after.value, 360_000, "4,50,000 less 90,000");
    assert_eq!(
        after.average_rate(),
        4_500,
        "the average does not move on the way out"
    );
}

// 4 ---------------------------------------------------------------------------
#[test]
fn a_found_line_brings_goods_in_at_the_moving_average() {
    let f = fixture();
    let item = sugar(&f);

    let posted = journal(&f, &[("Sugar 1kg", 10_000)]);
    let lines = stock::lines_of(&f.conn, posted.voucher.id).expect("lines");
    assert_eq!(lines[0].rate, 4_500);
    assert_eq!(lines[0].amount, 45_000);

    let after = shelf(&f, &item);
    assert_eq!(after.qty, 110_000);
    assert_eq!(after.value, 495_000, "4,50,000 plus 45,000");
    assert_eq!(after.average_rate(), 4_500);
}

// 5 ---------------------------------------------------------------------------
#[test]
fn the_average_holds_through_a_stock_journal() {
    let f = fixture();
    let item = sugar(&f);

    // A purchase at a different rate moves the average: 100 kg at 45 plus 100 kg at 55 is
    // 5,000 paise a unit.
    voucher::purchase_with_items(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable: 550_000,
            date: Some(FY_START),
            ..PurchaseInput::default()
        },
        &[NewLine::new("Sugar 1kg", 100_000, 5_500)],
    )
    .expect("purchase");
    let before = shelf(&f, &item);
    assert_eq!(before.qty, 200_000);
    assert_eq!(before.value, 1_000_000);
    assert_eq!(before.average_rate(), 5_000);

    // Out at the average, then back in at the average: the average cannot move, and the value
    // moved is exactly the quantity at that rate.
    journal(&f, &[("Sugar 1kg", -50_000)]);
    let out = shelf(&f, &item);
    assert_eq!(out.qty, 150_000);
    assert_eq!(out.value, 750_000);
    assert_eq!(out.average_rate(), 5_000);

    journal(&f, &[("Sugar 1kg", 50_000)]);
    let back = shelf(&f, &item);
    assert_eq!(back.qty, 200_000);
    assert_eq!(back.value, 1_000_000);
    assert_eq!(back.average_rate(), 5_000);
}

// 6 ---------------------------------------------------------------------------
#[test]
fn a_short_line_is_flagged_and_still_posts() {
    let f = fixture();
    let item = an_item(&f, "Rice", 2_000, 3_000);

    // 5 kg of rice out of a shelf holding 2: the books say the shop is short, and the journal
    // still posts -- writing it off is the whole reason it is being written.
    let posted = journal(&f, &[("Rice", -5_000)]);
    assert_eq!(shelf(&f, &item).qty, -3_000);
    assert!(
        posted.notes.iter().any(|note| note.contains("short by")),
        "the shop has to be told: {:?}",
        posted.notes
    );
}

// 7 ---------------------------------------------------------------------------
#[test]
fn a_journal_with_no_item_line_is_refused() {
    let f = fixture();
    sugar(&f);
    let refused = voucher::stock_journal(
        &f.conn,
        &f.company,
        &StockJournalInput {
            date: Some(LATER),
            narration: "nothing moved",
            number: None,
        },
        &[],
    )
    .expect_err("refused");
    assert!(
        refused.to_string().contains("at least one line"),
        "{}",
        refused
    );
}

// 8 ---------------------------------------------------------------------------
#[test]
fn a_journal_with_a_ledger_line_is_refused() {
    let f = fixture();
    sugar(&f);
    let refused = voucher::replay(
        &f.conn,
        &f.company,
        VoucherType::StockJournal,
        Some(LATER),
        "a journal that posts money",
        None,
        &[LineInput {
            ledger: "Cash",
            side: Side::Credit,
            amount: 90_000,
        }],
        &[NewLine::new("Sugar 1kg", 20_000, 4_500)],
        None,
        Adjust::NONE,
        Fx::NONE,
    )
    .expect_err("refused");
    let message = refused.to_string();
    assert!(
        message.contains("carries goods, not ledger lines"),
        "{message}"
    );
}

// 9 ---------------------------------------------------------------------------
#[test]
fn the_number_series_is_its_own() {
    let f = fixture();
    sugar(&f);
    let first = journal(&f, &[("Sugar 1kg", -1_000)]);
    let second = journal(&f, &[("Sugar 1kg", -1_000)]);
    assert_eq!(first.voucher.number, "SJ-0001");
    assert_eq!(second.voucher.number, "SJ-0002");

    // And it is not the sale series: a bill still starts at one.
    let bill = voucher::sale_with_items(
        &f.conn,
        &f.company,
        &bookself_core::voucher::SaleInput {
            party: "Ram Traders",
            taxable: 9_000,
            date: Some(LATER),
            ..Default::default()
        },
        &[NewLine::new("Sugar 1kg", 2_000, 4_500)],
    )
    .expect("sale");
    assert_eq!(bill.voucher.number, "SAL-0001");
}

// 10 --------------------------------------------------------------------------
#[test]
fn cancelling_a_stock_journal_puts_the_shelf_back() {
    let f = fixture();
    let item = sugar(&f);
    let posted = journal(&f, &[("Sugar 1kg", -20_000)]);
    assert_eq!(shelf(&f, &item).qty, 80_000);

    voucher::cancel(&f.conn, posted.voucher.id, "wrong item").expect("cancel");

    let back = shelf(&f, &item);
    assert_eq!(back.qty, 100_000, "the goods come back");
    assert_eq!(back.value, 450_000, "and so does their value");
    let live =
        voucher::list(&f.conn, f.company.id, &voucher::VoucherFilter::default()).expect("list");
    assert!(
        live.iter()
            .all(|v| v.voucher_type != VoucherType::StockJournal),
        "a cancelled journal is not in the day book or the list"
    );
}

// 11 --------------------------------------------------------------------------
#[test]
fn the_day_book_lists_it_and_the_gst_summary_does_not() {
    let f = fixture();
    let item = a_shop_with_books(&f);
    let before =
        reports::gst_summary(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("gst before");

    journal(&f, &[("Sugar 1kg", -20_000)]);

    let day = reports::day_book(&f.conn, f.company.id, Some(LATER)).expect("day book");
    assert_eq!(day.len(), 1);
    assert_eq!(day[0].voucher_type, VoucherType::StockJournal);
    assert_eq!(day[0].number, "SJ-0001");

    let after =
        reports::gst_summary(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("gst after");
    assert_eq!(before.total_output, after.total_output);
    assert_eq!(before.total_input, after.total_input);
    assert_eq!(before.net_payable(), after.net_payable());
    // The shelf is the only book that heard it: 200 kg less the 20 kg written off.
    assert_eq!(shelf(&f, &item).qty, 180_000);
}

// 12 --------------------------------------------------------------------------
#[test]
fn the_vouchers_file_carries_it_and_a_second_import_is_refused() {
    let source = fixture();
    let item = sugar(&source);
    journal(&source, &[("Sugar 1kg", -20_000)]);
    let json = Vouchers::read(&source.conn, &source.company)
        .expect("vouchers")
        .to_json()
        .expect("json");

    let target = fixture();
    let masters =
        bookself_core::masters::Masters::read(&source.conn, &source.company).expect("masters");
    bookself_core::masters::import(&target.conn, &target.company, &masters).expect("masters in");
    let document = Vouchers::from_json(&json).expect("a vouchers file");
    vouchers::import(&target.conn, &target.company, &document).expect("import");

    // The sign came back with the line: the target's shelf is where the source's is.
    let landed = items::get(&target.conn, target.company.id, "Sugar 1kg").expect("item");
    assert_eq!(shelf(&source, &item).qty, 80_000);
    assert_eq!(shelf(&target, &landed).qty, 80_000);

    let again = vouchers::import(&target.conn, &target.company, &document)
        .expect_err("a second import is refused");
    // A vouchers file only goes into empty books, so the same file twice is refused rather
    // than doubled.
    assert!(again.to_string().contains("already has"), "{again}");
}

// 13 --------------------------------------------------------------------------
#[test]
fn a_books_file_from_before_stock_journal_gains_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("v16.db");

    // The file as m109 shipped it: the voucher table's CHECK names eleven kinds and no stock
    // journal, and the ledger has no credit terms. Written out here on purpose -- a test that
    // asks the current schema to pretend to be old is not a test of the migration.
    {
        let conn = bookself_core::db::init(&path).expect("init");
        let company = bookself_core::company::create(
            &conn,
            "Old Traders",
            &bookself_core::CompanyOptions {
                fiscal_year_start: Some(FY_START.to_string()),
                ..Default::default()
            },
        )
        .expect("company");
        voucher::journal(
            &conn,
            &company,
            &JournalInput {
                debit: "Cash",
                credit: "Capital",
                amount: money::parse_amount("100000").expect("amount"),
                date: Some(FY_START),
                narration: "opening capital",
                number: None,
            },
        )
        .expect("capital");
        let before = reports::trial_balance(&conn, company.id, None).expect("trial balance");
        assert!(before.balanced());

        conn.pragma_update(None, "foreign_keys", "OFF")
            .expect("fk off");
        conn.execute_batch(
            "CREATE TABLE voucher_v16 (
                 id              INTEGER PRIMARY KEY,
                 company_id      INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
                 voucher_type    TEXT    NOT NULL CHECK (voucher_type IN (
                                     'sale','purchase','payment','receipt','contra','journal',
                                     'credit_note','debit_note',
                                     'purchase_order','sales_order','delivery_challan')),
                 number          TEXT    NOT NULL,
                 date            TEXT    NOT NULL,
                 narration       TEXT    NOT NULL DEFAULT '',
                 created_at      TEXT    NOT NULL,
                 cancelled_at    TEXT,
                 cancel_reason   TEXT,
                 discount_paise  INTEGER NOT NULL DEFAULT 0,
                 round_off_paise INTEGER NOT NULL DEFAULT 0,
                 transport_paise INTEGER NOT NULL DEFAULT 0,
                 pf_paise        INTEGER NOT NULL DEFAULT 0,
                 testing_paise   INTEGER NOT NULL DEFAULT 0,
                 tcs_bp          INTEGER NOT NULL DEFAULT 0,
                 tcs_paise       INTEGER NOT NULL DEFAULT 0,
                 party           TEXT,
                 billed_as       TEXT,
                 reversal_of     INTEGER REFERENCES voucher(id),
                 currency        TEXT,
                 fx_rate_micro   INTEGER NOT NULL DEFAULT 0,
                 fx_total        INTEGER NOT NULL DEFAULT 0,
                 UNIQUE (company_id, voucher_type, number)
             );
             INSERT INTO voucher_v16
                 (id, company_id, voucher_type, number, date, narration, created_at,
                  cancelled_at, cancel_reason, discount_paise, round_off_paise,
                  transport_paise, pf_paise, testing_paise, tcs_bp, tcs_paise,
                  party, billed_as, reversal_of, currency, fx_rate_micro, fx_total)
             SELECT id, company_id, voucher_type, number, date, narration, created_at,
                    cancelled_at, cancel_reason, discount_paise, round_off_paise,
                    transport_paise, pf_paise, testing_paise, tcs_bp, tcs_paise,
                    party, billed_as, reversal_of, currency, fx_rate_micro, fx_total
             FROM voucher;
             ALTER TABLE ledger DROP COLUMN credit_limit;
             ALTER TABLE ledger DROP COLUMN interest_rate;
             DROP TABLE voucher;
             ALTER TABLE voucher_v16 RENAME TO voucher;
             CREATE INDEX IF NOT EXISTS idx_voucher_live
                 ON voucher (company_id, cancelled_at, date);",
        )
        .expect("the file as v16 had it");
        conn.pragma_update(None, "user_version", 16)
            .expect("stamp v16");
        conn.pragma_update(None, "foreign_keys", "ON")
            .expect("fk on");
    }

    // Opening it again is the upgrade.
    let conn = bookself_core::db::init(&path).expect("the old file opens");
    let company = bookself_core::company::list(&conn)
        .expect("companies")
        .into_iter()
        .next()
        .expect("the company is still there");

    // The figures did not move, and the table says it can hold the new kind.
    let trial = reports::trial_balance(&conn, company.id, None).expect("trial balance");
    assert!(trial.balanced());
    assert_eq!(
        trial.total_debit,
        money::parse_amount("100000").expect("amount"),
        "the capital journal is untouched by the rebuild"
    );

    let mut stmt = conn
        .prepare("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'voucher'")
        .expect("prepare");
    let sql: String = stmt
        .query_row([], |row| row.get(0))
        .expect("the voucher table");
    assert!(sql.contains("stock_journal"), "{sql}");

    // And a journal can now be written into it, on the same shelf the new build uses.
    items::create(
        &conn,
        company.id,
        &NewItem {
            unit: "kg",
            opening_qty: 10_000,
            opening_rate: 2_000,
            ..NewItem::new("Rice")
        },
    )
    .expect("item");
    let posted = voucher::stock_journal(
        &conn,
        &company,
        &StockJournalInput {
            date: Some(FY_START),
            narration: "found in the back",
            number: None,
        },
        &[SignedLine {
            item: "Rice",
            quantity: 5_000,
            rate: None,
        }],
    )
    .expect("stock journal into a migrated file");
    assert_eq!(posted.voucher.number, "SJ-0001");

    // The credit terms arrived as zeros, which is "no limit, no interest".
    let party = bookself_core::ledger::get(&conn, company.id, "Cash").expect("cash");
    assert_eq!((party.credit_limit, party.interest_rate), (0, 0));
    let set = bookself_core::ledger::set_credit_terms(
        &conn,
        company.id,
        "Cash",
        money::parse_amount("50000").expect("limit"),
        1800,
    )
    .expect("credit terms");
    assert_eq!(set.credit_limit, 5_000_000);
    assert_eq!(set.interest_rate, 1800);
}

#[test]
fn the_journals_paper_carries_the_goods_it_moved() {
    let f = fixture();
    sugar(&f);
    an_item(&f, "Salt 1kg", 50_000, 2_000);
    let posted = journal(&f, &[("Sugar 1kg", -2_500), ("Salt 1kg", 1_000)]);
    let paper = stock::journal_paper(&f.conn, &f.company, posted.voucher.id).expect("paper");
    assert_eq!(paper.number, posted.voucher.number);
    assert_eq!(paper.lines.len(), 2);
    assert_eq!(paper.lines[0].item_name, "Sugar 1kg");
    assert_eq!(paper.lines[0].quantity, -2_500);
    assert_eq!(
        paper.lines[0].base_rate, 4_500,
        "the shelf average, not a typed rate"
    );
    assert_eq!(paper.lines[1].item_name, "Salt 1kg");
    assert_eq!(paper.lines[1].quantity, 1_000);
}

#[test]
fn a_cancelled_journal_has_no_paper_and_a_money_voucher_is_not_a_journal() {
    let f = fixture();
    sugar(&f);
    let posted = journal(&f, &[("Sugar 1kg", -1_000)]);
    voucher::cancel(&f.conn, posted.voucher.id, "counted wrong").expect("cancel");
    let cancelled = stock::journal_paper(&f.conn, &f.company, posted.voucher.id)
        .expect_err("a cancelled journal prints nothing");
    assert!(cancelled.to_string().contains("cancelled"), "{cancelled}");

    let money_voucher = voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Cash",
            credit: "Capital",
            amount: 100_000,
            date: Some(FY_START),
            narration: "opening capital",
            number: None,
        },
    )
    .expect("journal");
    let refused = stock::journal_paper(&f.conn, &f.company, money_voucher.voucher.id)
        .expect_err("a money voucher is not a journal");
    assert!(
        refused.to_string().contains("not a stock journal"),
        "{refused}"
    );
}

#[test]
fn the_stock_journal_register_lists_its_lines_signed() {
    let f = fixture();
    sugar(&f);
    an_item(&f, "Salt 1kg", 50_000, 2_000);

    let empty = reports::stock_journal_register(&f.conn, f.company.id, None, None)
        .expect("an empty register");
    assert!(empty.is_empty());
    assert_eq!(empty.journals, 0);
    assert_eq!(empty.net_value(), 0);

    journal(&f, &[("Sugar 1kg", -2_500), ("Salt 1kg", 1_000)]);

    let register =
        reports::stock_journal_register(&f.conn, f.company.id, None, None).expect("register");
    assert_eq!(register.name(), "stock_journal_register");
    assert_eq!(register.journals, 1, "one journal, two lines");
    assert_eq!(register.count(), 2);
    assert_eq!(register.cancelled_count, 0);
    assert!(register.from.is_none() && register.to.is_none());

    let out = &register.rows[0];
    assert_eq!(out.number, "SJ-0001");
    assert_eq!(out.date, LATER);
    assert_eq!(out.item, "Sugar 1kg");
    assert_eq!(out.unit, "kg");
    assert_eq!(out.quantity, -2_500, "the sign the line was posted with");
    assert_eq!(out.rate, 4_500, "the shelf's average, in rupees");
    assert_eq!(out.amount, 11_250, "2.5 kg at 45.00, held positive");
    assert_eq!(out.narration, "stock journal");
    assert!(!out.cancelled);

    assert_eq!(register.rows[1].item, "Salt 1kg");
    assert_eq!(register.rows[1].quantity, 1_000);
    assert_eq!(register.rows[1].amount, 2_000);

    // The foot separates the directions, the way the stock reports do: a journal has no
    // single money total to add up to.
    assert_eq!(register.total_in_value, 2_000);
    assert_eq!(register.total_out_value, 11_250);
    assert_eq!(register.net_value(), -9_250);
}

#[test]
fn the_register_obeys_its_window_and_a_cancelled_journal_is_out_of_its_totals() {
    let f = fixture();
    sugar(&f);
    journal_on(&f, FY_START, &[("Sugar 1kg", -1_000)]);
    let cancelled = journal(&f, &[("Sugar 1kg", 2_000)]);
    voucher::cancel(&f.conn, cancelled.voucher.id, "counted wrong").expect("cancel");

    let all = reports::stock_journal_register(&f.conn, f.company.id, None, None).expect("register");
    assert_eq!(all.journals, 2);
    assert_eq!(all.cancelled_count, 1);
    assert_eq!(all.count(), 2);
    assert!(all.rows[1].cancelled);
    assert_eq!(
        all.total_in_value, 0,
        "the cancelled line is out of the foot"
    );
    assert_eq!(all.total_out_value, 4_500);
    assert_eq!(all.net_value(), -4_500);

    let first_day =
        reports::stock_journal_register(&f.conn, f.company.id, Some(FY_START), Some(FY_START))
            .expect("windowed");
    assert_eq!(first_day.journals, 1);
    assert_eq!(first_day.cancelled_count, 0);
    assert_eq!(first_day.rows[0].date, FY_START);
    assert_eq!(first_day.from.as_deref(), Some(FY_START));

    // A blank box is no window; a wrong date is refused, as on every register.
    let blank = reports::stock_journal_register(&f.conn, f.company.id, Some("  "), Some(""))
        .expect("blank dates");
    assert_eq!(blank.journals, 2);
    let error = reports::stock_journal_register(&f.conn, f.company.id, Some("2026-13-01"), None)
        .expect_err("13 is not a month");
    assert!(error.to_string().contains("invalid date"), "{error}");

    // The money register still refuses a journal by name: this one is its own shape.
    let refused = reports::register(&f.conn, f.company.id, VoucherType::StockJournal, None, None)
        .expect_err("no money register");
    assert!(
        refused.to_string().contains("no money register"),
        "{refused}"
    );
}

#[test]
fn the_stock_journal_register_is_a_report_like_any_other() {
    let f = fixture();
    sugar(&f);
    journal(&f, &[("Sugar 1kg", -20_000)]);

    assert_eq!(
        ReportKind::RegisterStockJournal.name(),
        "stock_journal_register"
    );
    assert_eq!(
        ReportKind::parse("stock_journal_register"),
        Some(ReportKind::RegisterStockJournal)
    );
    // Its own shape, not a money register's: the eight registers stay the money eight.
    assert_eq!(ReportKind::RegisterStockJournal.register(), None);
    assert_eq!(ReportKind::REGISTERS.len(), 8);
    assert!(!reports::REGISTER_KINDS.contains(&VoucherType::StockJournal));

    let request = ReportRequest {
        kind: ReportKind::RegisterStockJournal,
        date_from: Some(FY_START),
        date_to: Some(LATER),
        ..Default::default()
    };
    let report = export::build(&f.conn, &f.company, &request).expect("register report");
    let register = match &report {
        Report::StockJournalRegister(register) => register,
        other => panic!("asked for the stock journal register, got {}", other.kind()),
    };
    assert_eq!(report.kind(), "stock_journal_register");
    assert_eq!(register.journals, 1);
    assert_eq!(register.total_out_value, 90_000);

    let csv = report.to_csv();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines[0],
        "Date,Voucher,Item,Unit,Quantity,Rate,Value,Narration,Status"
    );
    assert_eq!(
        lines.len(),
        5,
        "header, one line, and the three foot figures"
    );
    assert!(lines[1].contains("SJ-0001"), "{}", lines[1]);
    assert!(lines[1].contains("-20"), "{}", lines[1]);
    assert!(lines[1].contains("45.00"), "{}", lines[1]);
    assert!(lines[1].contains("900.00"), "{}", lines[1]);
    assert!(lines[1].contains("live"), "{}", lines[1]);
    assert!(lines[2].starts_with("Total in,"), "{}", lines[2]);
    assert!(lines[3].starts_with("Total out,"), "{}", lines[3]);
    assert!(lines[3].contains("900.00"), "{}", lines[3]);
    assert!(lines[4].starts_with("Net,"), "{}", lines[4]);
    assert!(lines[4].contains("1 journal(s)"), "{}", lines[4]);
    assert!(lines[4].contains("-900.00"), "{}", lines[4]);

    let json = report.to_json().expect("json");
    assert!(
        json.contains("\"kind\": \"stock_journal_register\""),
        "{json}"
    );
    assert!(json.contains("-20000"), "{json}");
    assert_eq!(
        report.file_name("2026-12-26", "csv"),
        "stock_journal_register-2026-12-26.csv"
    );
}
