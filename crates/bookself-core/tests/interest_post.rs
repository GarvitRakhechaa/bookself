//! Taking the interest sheet into the books (m133).
//!
//! What must hold:
//! 1. One journal per party, dated the sheet's own as-on day, for the sheet's own figure -- the
//!    row the shop just read and the voucher in the ledger cannot disagree.
//! 2. The legs are the ones a shop's books expect: a customer is **charged** (debited) and the
//!    interest is income; a supplier is credited and the interest is the shop's own cost.
//! 3. No GST leg, ever: this is the plain money charge, and tax on it would be a debit note.
//! 4. Pressing twice charges nobody twice, and a cancelled journal can be posted again.
//! 5. Interest is charged on bills and never on interest: yesterday's charge does not earn
//!    today's, however many times the shop presses.
//! 6. A party with no rate is not charged, and the books are exactly as they were.

mod common;

use bookself_core::models::{Side, VoucherType};
use bookself_core::voucher::{self, PurchaseInput, SaleInput};
use bookself_core::{balances, chart, dates, editlog, integrity, interest, ledger, reports};
use bookself_core::{company, db, CompanyOptions};
use common::{fixture, Fixture, FY_START};
use rusqlite::Connection;

/// 18% a year, the rate most shops quote.
const EIGHTEEN: i64 = 1800;
/// ₹1,000 in paise.
const A_THOUSAND: i64 = 100_000;

/// A sale on a date, tax-free, so the bill is exactly the taxable value.
fn sale(f: &Fixture, party: &str, date: &str, taxable: i64) {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party,
            taxable,
            gst_rate_bp: 0,
            date: Some(date),
            ..SaleInput::default()
        },
    )
    .expect("sale");
}

/// A purchase on a date, from a supplier, with no tax.
fn purchase(f: &Fixture, supplier: &str, date: &str, taxable: i64) {
    voucher::purchase(
        &f.conn,
        &f.company,
        &PurchaseInput {
            supplier,
            taxable,
            gst_rate_bp: 0,
            date: Some(date),
            ..PurchaseInput::default()
        },
    )
    .expect("purchase");
}

/// Put a rate on a party's ledger: what the shop charges that party for being late.
fn set_rate(f: &Fixture, party: &str, rate_bp: i64) {
    ledger::set_credit_terms(&f.conn, f.company.id, party, 0, rate_bp).expect("terms");
}

/// The day `days` after the books open.
fn day(days: i64) -> String {
    dates::add_days(FY_START, days).expect("a day in the year")
}

/// What one ledger is worth, from the trial balance the shop itself would read.
fn net_of(conn: &Connection, company_id: i64, name: &str, as_of: &str) -> i64 {
    let trial = reports::trial_balance(conn, company_id, Some(as_of)).expect("trial balance");
    trial
        .rows
        .iter()
        .find(|row| row.name == name)
        .map(|row| row.net())
        .unwrap_or(0)
}

#[test]
fn posting_charges_the_customer_and_books_the_income() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    set_rate(&f, "Ram Traders", EIGHTEEN);

    let as_on = day(30);
    let charged = interest::post(&f.conn, &f.company, Some(&as_on)).expect("post");

    assert_eq!(charged.as_on, as_on);
    assert_eq!(charged.count(), 1, "one journal, one party: {charged:?}");
    // 100000 x 1800 x 30 / (10000 x 365) = 1479 paise.
    assert_eq!(charged.receivable(), 1_479);
    assert_eq!(charged.payable(), 0);
    assert_eq!(charged.skipped, 0);

    let charge = &charged.charges[0];
    assert_eq!(charge.party, "Ram Traders");
    assert_eq!(charge.interest, 1_479);
    assert_eq!(charge.principal, A_THOUSAND);
    assert_eq!(charge.side, reports::AgeingSide::Receivable);
    assert!(
        charge.number.starts_with("JRN-"),
        "a journal in the journal series: {}",
        charge.number
    );

    // The voucher itself: the sheet's day, two legs, and the words that say what it is.
    let journal = voucher::get(&f.conn, charge.voucher_id).expect("the journal");
    assert_eq!(journal.voucher_type, VoucherType::Journal);
    assert_eq!(journal.date, as_on);
    assert!(
        journal.narration.starts_with(interest::MARKER),
        "got: {}",
        journal.narration
    );
    assert!(
        journal.narration.contains("14.79"),
        "the figure is on the paper: {}",
        journal.narration
    );
    assert_eq!(journal.entries.len(), 2, "a two-line journal: {journal:?}");
    let debit = journal
        .entries
        .iter()
        .find(|entry| entry.side == Side::Debit)
        .expect("a debit leg");
    let credit = journal
        .entries
        .iter()
        .find(|entry| entry.side == Side::Credit)
        .expect("a credit leg");
    assert_eq!(debit.ledger_name, "Ram Traders", "the party is charged");
    assert_eq!(credit.ledger_name, chart::LEDGER_INTEREST_INCOME);
    assert_eq!(debit.amount, 1_479);
    assert_eq!(credit.amount, 1_479);

    // No GST leg on the journal: this is the money charge, not a supply.
    for gst in [
        chart::LEDGER_CGST_OUTPUT,
        chart::LEDGER_SGST_OUTPUT,
        chart::LEDGER_IGST_OUTPUT,
        chart::LEDGER_CGST_INPUT,
        chart::LEDGER_SGST_INPUT,
        chart::LEDGER_IGST_INPUT,
    ] {
        assert!(
            journal.entries.iter().all(|entry| entry.ledger_name != gst),
            "no {gst} leg on an interest journal: {journal:?}"
        );
    }

    // The books: the party owes the bill **and** the charge; the charge is income.
    assert_eq!(
        net_of(&f.conn, f.company.id, "Ram Traders", &as_on),
        A_THOUSAND + 1_479
    );
    assert_eq!(
        net_of(&f.conn, f.company.id, chart::LEDGER_INTEREST_INCOME, &as_on),
        -1_479,
        "income is a credit balance"
    );
    let trial = reports::trial_balance(&f.conn, f.company.id, Some(&as_on)).expect("trial");
    assert!(trial.balanced(), "the books still tally: {trial:?}");
}

#[test]
fn pressing_twice_charges_nobody_twice() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    set_rate(&f, "Ram Traders", EIGHTEEN);
    let as_on = day(30);

    let first = interest::post(&f.conn, &f.company, Some(&as_on)).expect("first press");
    assert_eq!(first.count(), 1);
    let vouchers_after_first = voucher::count(&f.conn, f.company.id).expect("count");
    let owed_after_first = net_of(&f.conn, f.company.id, "Ram Traders", &as_on);

    let second = interest::post(&f.conn, &f.company, Some(&as_on)).expect("second press");
    assert!(second.is_empty(), "nothing more to write: {second:?}");
    assert_eq!(second.skipped, 1, "the party is counted, not charged");
    assert_eq!(
        voucher::count(&f.conn, f.company.id).expect("count"),
        vouchers_after_first,
        "not one voucher more"
    );
    assert_eq!(
        net_of(&f.conn, f.company.id, "Ram Traders", &as_on),
        owed_after_first,
        "and not one paisa more"
    );
}

#[test]
fn a_later_day_is_a_new_charge_and_yesterday_s_charge_earns_nothing() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    set_rate(&f, "Ram Traders", EIGHTEEN);

    interest::post(&f.conn, &f.company, Some(&day(30))).expect("the first month's charge");

    // The sheet on the next month: the charge is still on the principal it was charged on. The
    // journal is a bill to bill-wise -- an on-account one -- so a sheet that counted it would be
    // charging interest on interest, which is not what simple interest means.
    let sheet = interest::both(&f.conn, &f.company, Some(&day(60))).expect("the sheet");
    let line = sheet.receivable.line_of("Ram Traders").expect("a row");
    assert_eq!(line.principal, A_THOUSAND, "no interest on interest");
    assert_eq!(line.bills, 1, "the journal is not a bill to charge on");
    // 100000 x 1800 x 60 / 3650000 = 2958 paise.
    assert_eq!(line.interest, 2_958);

    let charged = interest::post(&f.conn, &f.company, Some(&day(60))).expect("the second charge");
    assert_eq!(charged.count(), 1, "a later day is a new charge");
    assert_eq!(charged.receivable(), 2_958);
    assert_eq!(
        charged.skipped, 0,
        "the first day's marker is not this day's"
    );

    // Two journals on the party's account now, and the sheet still charges on the bill alone.
    assert_eq!(
        net_of(&f.conn, f.company.id, "Ram Traders", &day(60)),
        A_THOUSAND + 1_479 + 2_958
    );
}

#[test]
fn a_cancelled_journal_can_be_posted_again() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    set_rate(&f, "Ram Traders", EIGHTEEN);
    let as_on = day(30);

    let first = interest::post(&f.conn, &f.company, Some(&as_on)).expect("post");
    let wrong = first.charges[0].voucher_id;
    voucher::cancel(&f.conn, wrong, "wrong figure").expect("cancel");
    assert_eq!(
        net_of(&f.conn, f.company.id, "Ram Traders", &as_on),
        A_THOUSAND,
        "a cancelled journal is out of the books"
    );

    let again = interest::post(&f.conn, &f.company, Some(&as_on)).expect("post again");
    assert_eq!(again.count(), 1, "the deliberate way to correct a figure");
    assert_eq!(again.skipped, 0, "a cancelled journal does not count");
    assert_ne!(
        again.charges[0].voucher_id, wrong,
        "a new voucher, not the old one"
    );
    assert_eq!(
        net_of(&f.conn, f.company.id, "Ram Traders", &as_on),
        A_THOUSAND + 1_479
    );
}

#[test]
fn the_interest_ledger_is_created_once_and_files_under_income() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    sale(&f, "Shyam Traders", FY_START, A_THOUSAND);
    set_rate(&f, "Ram Traders", EIGHTEEN);
    set_rate(&f, "Shyam Traders", EIGHTEEN);
    let as_on = day(30);

    assert!(
        ledger::find(&f.conn, f.company.id, chart::LEDGER_INTEREST_INCOME)
            .expect("look")
            .is_none(),
        "a shop that has charged nobody owns no interest account"
    );

    let charged = interest::post(&f.conn, &f.company, Some(&as_on)).expect("post");
    assert_eq!(charged.count(), 2, "two parties, two journals: {charged:?}");

    let account = ledger::find(&f.conn, f.company.id, chart::LEDGER_INTEREST_INCOME)
        .expect("look")
        .expect("the account the charge needed");
    assert_eq!(account.group_name, chart::GROUP_INDIRECT_INCOMES);

    // One account for both parties: the second journal found it and used it.
    let named: i64 = f
        .conn
        .query_row(
            "SELECT COUNT(*) FROM ledger WHERE company_id = ?1 AND name = ?2",
            rusqlite::params![f.company.id, chart::LEDGER_INTEREST_INCOME],
            |row| row.get(0),
        )
        .expect("count");
    assert_eq!(named, 1, "one account, not one per party");
    assert_eq!(
        net_of(&f.conn, f.company.id, chart::LEDGER_INTEREST_INCOME, &as_on),
        -2 * 1_479
    );
}

#[test]
fn the_supplier_side_is_the_other_way_up() {
    let f = fixture();
    purchase(&f, "Shyam Supplies", FY_START, A_THOUSAND);
    set_rate(&f, "Shyam Supplies", EIGHTEEN);

    // The last day of the books' own year: 364 days late.
    // 100000 x 1800 x 364 / 3650000 = 17950 paise.
    let as_on = day(364);
    let charged = interest::post(&f.conn, &f.company, Some(&as_on)).expect("post");
    assert_eq!(charged.count(), 1);
    assert_eq!(charged.payable(), 17_950);
    assert_eq!(charged.receivable(), 0);
    assert_eq!(charged.charges[0].side, reports::AgeingSide::Payable);

    let journal = voucher::get(&f.conn, charged.charges[0].voucher_id).expect("the journal");
    let debit = journal
        .entries
        .iter()
        .find(|entry| entry.side == Side::Debit)
        .expect("a debit leg");
    let credit = journal
        .entries
        .iter()
        .find(|entry| entry.side == Side::Credit)
        .expect("a credit leg");
    assert_eq!(
        credit.ledger_name, "Shyam Supplies",
        "the supplier is credited"
    );
    assert_eq!(debit.ledger_name, chart::LEDGER_INTEREST_EXPENSE);

    // The shop owes the bill and the charge; the charge is a cost of its own.
    assert_eq!(
        net_of(&f.conn, f.company.id, "Shyam Supplies", &as_on),
        -(A_THOUSAND + 17_950)
    );
    assert_eq!(
        net_of(
            &f.conn,
            f.company.id,
            chart::LEDGER_INTEREST_EXPENSE,
            &as_on
        ),
        17_950
    );
    let trial = reports::trial_balance(&f.conn, f.company.id, Some(&as_on)).expect("trial");
    assert!(trial.balanced(), "{trial:?}");
}

#[test]
fn a_party_with_no_rate_is_never_charged() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);

    let charged = interest::post(&f.conn, &f.company, Some(&day(300))).expect("post");
    assert!(charged.is_empty(), "{charged:?}");
    assert_eq!(charged.count(), 0);
    assert_eq!(charged.skipped, 0);
    assert_eq!(
        voucher::count(&f.conn, f.company.id).expect("count"),
        1,
        "the sale and nothing else"
    );
    assert!(
        ledger::find(&f.conn, f.company.id, chart::LEDGER_INTEREST_INCOME)
            .expect("look")
            .is_none(),
        "no rate means no charge, so no account either"
    );
    assert_eq!(
        net_of(&f.conn, f.company.id, "Ram Traders", &day(300)),
        A_THOUSAND
    );
}

#[test]
fn nothing_late_means_nothing_to_post() {
    let f = fixture();
    let charged = interest::post(&f.conn, &f.company, Some(&day(10))).expect("post");
    assert!(charged.is_empty());
    assert_eq!(charged.receivable(), 0);
    assert_eq!(charged.payable(), 0);
    assert_eq!(voucher::count(&f.conn, f.company.id).expect("count"), 0);
}

#[test]
fn the_journals_agree_with_the_sheet_to_the_paisa() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    sale(&f, "Mohan Lal", &day(10), 2 * A_THOUSAND);
    purchase(&f, "Shyam Supplies", FY_START, A_THOUSAND);
    set_rate(&f, "Ram Traders", EIGHTEEN);
    set_rate(&f, "Mohan Lal", 2_400);
    set_rate(&f, "Shyam Supplies", 1_200);

    let as_on = day(120);
    let sheet = interest::both(&f.conn, &f.company, Some(&as_on)).expect("the sheet");
    let charged = interest::post(&f.conn, &f.company, Some(&as_on)).expect("post");

    assert_eq!(
        charged.count(),
        sheet.receivable.lines.len() + sheet.payable.lines.len()
    );
    for line in sheet.receivable.lines.iter().chain(&sheet.payable.lines) {
        let posted = charged
            .charges
            .iter()
            .find(|charge| charge.party == line.party)
            .unwrap_or_else(|| panic!("no journal for {}: {charged:?}", line.party));
        assert_eq!(posted.interest, line.interest, "{}", line.party);
        assert_eq!(posted.principal, line.principal, "{}", line.party);
    }
    assert_eq!(charged.receivable(), sheet.receivable.interest);
    assert_eq!(charged.payable(), sheet.payable.interest);
    assert_eq!(
        sheet.receivable.interest - sheet.payable.interest,
        charged.receivable() - charged.payable()
    );
}

#[test]
fn the_books_still_tally_after_the_journals() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    purchase(&f, "Shyam Supplies", FY_START, A_THOUSAND);
    set_rate(&f, "Ram Traders", EIGHTEEN);
    set_rate(&f, "Shyam Supplies", EIGHTEEN);
    let as_on = day(90);

    let charged = interest::post(&f.conn, &f.company, Some(&as_on)).expect("post");
    assert_eq!(charged.count(), 2);

    let findings = integrity::findings(&f.conn, Some(f.company.id)).expect("the doctor");
    assert!(
        findings.ok(),
        "the doctor found something: {:?}",
        findings.checks
    );
    assert_eq!(findings.failed(), 0);
    assert!(
        balances::check(&f.conn, f.company.id)
            .expect("balances")
            .is_empty(),
        "the running balances still agree with the entries"
    );
    let trial = reports::trial_balance(&f.conn, f.company.id, Some(&as_on)).expect("trial");
    assert!(trial.balanced(), "{trial:?}");
}

#[test]
fn the_interest_stands_beside_the_bills_it_was_charged_on() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    set_rate(&f, "Ram Traders", EIGHTEEN);
    let as_on = day(30);

    interest::post(&f.conn, &f.company, Some(&as_on)).expect("post");

    // Bill-wise: the journal is an on-account row, so what bill-wise says the party owes and
    // what the ledger says are the same figure. A shop chasing bills must not find a ledger
    // balance it cannot explain.
    let bills = bookself_core::billwise::both(&f.conn, &f.company, Some(&as_on)).expect("bills");
    let party = bills
        .receivable
        .bills_of("Ram Traders")
        .expect("the party's sheet");
    assert_eq!(party.balance, A_THOUSAND + 1_479);
    let charged_row = party
        .bills
        .iter()
        .find(|bill| bill.number.starts_with("JRN-"))
        .expect("the charge on the sheet");
    assert!(charged_row.on_account, "not a sale, so not a bill of sale");
    assert_eq!(charged_row.balance, 1_479);
    assert_eq!(charged_row.overdue, 0, "charged today, late by nothing yet");

    assert_eq!(
        net_of(&f.conn, f.company.id, "Ram Traders", &as_on),
        party.balance,
        "the ledger and the bill-wise sheet say one figure"
    );
}

#[test]
fn the_press_leaves_a_line_in_the_edit_log() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, A_THOUSAND);
    set_rate(&f, "Ram Traders", EIGHTEEN);
    let as_on = day(30);

    let charged = interest::post(&f.conn, &f.company, Some(&as_on)).expect("post");
    assert_eq!(charged.count(), 1);

    let log = editlog::list(&f.conn, f.company.id, None, None, 0).expect("the log");
    let summary = log
        .iter()
        .find(|entry| entry.detail.contains("interest journals"))
        .unwrap_or_else(|| panic!("no line about the sheet: {log:?}"));
    assert_eq!(summary.action, editlog::Action::Created);
    assert_eq!(summary.label, as_on);
    assert!(
        summary.detail.contains("receivable") && summary.detail.contains("payable"),
        "got: {}",
        summary.detail
    );

    // And the voucher wrote its own line, through the one path every voucher posts by.
    let voucher_line = log
        .iter()
        .find(|entry| {
            entry.kind == editlog::Kind::Voucher && entry.label == charged.charges[0].number
        })
        .unwrap_or_else(|| panic!("no line for the voucher: {log:?}"));
    assert!(
        voucher_line.detail.contains("journal"),
        "got: {}",
        voucher_line.detail
    );
}

#[test]
fn the_sheet_posts_on_the_day_the_shop_is_working_on() {
    // A company whose books open thirty days before today, so this test says the same thing
    // whichever day it is run on: `None` means "the day the shop is working on", and the
    // journals are dated that day.
    let today = dates::today();
    let opened = dates::add_days(&today, -30).expect("thirty days before today");
    let dir = tempfile::tempdir().expect("temp dir");
    let conn = db::init(&dir.path().join("today.db")).expect("init db");
    let company = company::create(
        &conn,
        "Today Co",
        &CompanyOptions {
            fiscal_year_start: Some(opened.clone()),
            ..Default::default()
        },
    )
    .expect("create company");

    voucher::sale(
        &conn,
        &company,
        &SaleInput {
            party: "Ram Traders",
            taxable: A_THOUSAND,
            gst_rate_bp: 0,
            date: Some(opened.as_str()),
            ..SaleInput::default()
        },
    )
    .expect("sale");
    ledger::set_credit_terms(&conn, company.id, "Ram Traders", 0, EIGHTEEN).expect("terms");

    let charged = interest::post(&conn, &company, None).expect("post");
    assert_eq!(charged.as_on, today, "the day the shop is working on");
    assert_eq!(charged.count(), 1);
    assert_eq!(charged.receivable(), 1_479, "thirty days late, as ever");
    let journal = voucher::get(&conn, charged.charges[0].voucher_id).expect("the journal");
    assert_eq!(journal.date, today);
}
