//! Bill-wise outstanding: the same money ageing shows, but with a bill's name on it.
//!
//! The books hold no bill-wise reference, so settlement is FIFO: a receipt pays the oldest
//! open bill first. Every test here is that idea in one shape or another -- and the last one
//! proves the sheet still adds up to what the ageing report says, because a shop that trusts
//! one screen will not trust a second one that disagrees with it.

mod common;

use bookself_core::bill_details::{self, BillDetails};
use bookself_core::billwise::{self, BillWise};
use bookself_core::export;
use bookself_core::ledger;
use bookself_core::reports::{self, AgeingSide};
use bookself_core::voucher::{self, JournalInput, PurchaseInput, SaleInput, TransferInput};
use common::{fixture, Fixture, FY_START};

/// A sale on a date, for a party, with no tax so the figures are the figures.
fn sale(f: &Fixture, party: &str, date: &str, taxable: i64) -> i64 {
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
    .expect("sale")
    .voucher
    .id
}

/// A purchase on a date, from a supplier, with no tax.
fn purchase(f: &Fixture, supplier: &str, date: &str, taxable: i64) -> i64 {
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
    .expect("purchase")
    .voucher
    .id
}

/// Money in against a party's account.
fn receipt(f: &Fixture, party: &str, date: &str, amount: i64) {
    voucher::receipt(
        &f.conn,
        &f.company,
        &TransferInput {
            from: party,
            to: "Cash",
            amount,
            date: Some(date),
            narration: "",
            ..TransferInput::default()
        },
    )
    .expect("receipt");
}

/// Money out to a supplier's account.
fn payment(f: &Fixture, supplier: &str, date: &str, amount: i64) {
    voucher::payment(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Cash",
            to: supplier,
            amount,
            date: Some(date),
            narration: "",
            ..TransferInput::default()
        },
    )
    .expect("payment");
}

/// A journal that charges the party without being a bill: a rate difference, a transfer.
fn journal(f: &Fixture, debit: &str, credit: &str, date: &str, amount: i64) {
    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit,
            credit,
            amount,
            date: Some(date),
            narration: "",
            number: None,
        },
    )
    .expect("journal");
}

/// Make sure a ledger is on file, so a transfer can name it.
fn open_ledger(f: &Fixture, name: &str, group: &str) {
    ledger::ensure(&f.conn, f.company.id, name, group, None, None).expect("ledger");
}

/// Credit days on a bill, the way the form writes them.
fn credit_days(f: &Fixture, voucher_id: i64, days: i64) {
    bill_details::save(
        &f.conn,
        voucher_id,
        &BillDetails {
            payment_days: Some(days),
            ..BillDetails::default()
        },
    )
    .expect("details");
}

fn receivable(f: &Fixture, as_on: &str) -> BillWise {
    billwise::billwise(&f.conn, &f.company, AgeingSide::Receivable, Some(as_on)).expect("billwise")
}

fn payable(f: &Fixture, as_on: &str) -> BillWise {
    billwise::billwise(&f.conn, &f.company, AgeingSide::Payable, Some(as_on)).expect("billwise")
}

#[test]
fn a_sale_is_a_bill_with_its_own_number_its_own_date_and_its_own_amount() {
    let f = fixture();
    let id = sale(&f, "Ram Traders", FY_START, 10_000);

    let sheet = receivable(&f, "2026-04-11");
    assert_eq!(sheet.parties.len(), 1);
    let party = &sheet.parties[0];
    assert_eq!(party.party, "Ram Traders");
    assert_eq!(party.bills.len(), 1);

    let bill = &party.bills[0];
    assert_eq!(bill.voucher_id, id);
    assert_eq!(bill.number, "SAL-0001", "the number the shop knows it by");
    assert_eq!(bill.date, FY_START);
    assert_eq!(
        bill.due_date, FY_START,
        "no credit days: due the day it was made"
    );
    assert_eq!(bill.amount, 10_000);
    assert_eq!(bill.settled, 0);
    assert_eq!(bill.balance, 10_000);
    assert_eq!(bill.days, 10);
    assert_eq!(bill.overdue, 10);
    assert!(!bill.on_account);
    assert!(!bill.is_part_paid());
    assert_eq!(party.balance, 10_000);
    assert_eq!(party.overdue, 10_000);
    assert_eq!(sheet.total, 10_000);
}

#[test]
fn credit_days_decide_the_due_date_and_how_late_the_money_is() {
    let f = fixture();
    let id = sale(&f, "Ram Traders", FY_START, 10_000);
    credit_days(&f, id, 21);

    // 29 days after the bill, which is 8 days after the money was due.
    let sheet = receivable(&f, "2026-04-30");
    let bill = &sheet.parties[0].bills[0];
    assert_eq!(bill.due_date, "2026-04-22");
    assert_eq!(bill.days, 29, "the bill's age");
    assert_eq!(bill.overdue, 8, "how late the money is");
    assert_eq!(sheet.parties[0].oldest_overdue, 8);
    assert!(bill.is_overdue());
}

#[test]
fn a_bill_not_yet_due_is_open_but_not_late() {
    let f = fixture();
    let id = sale(&f, "Ram Traders", FY_START, 10_000);
    credit_days(&f, id, 30);

    let sheet = receivable(&f, "2026-04-20");
    let party = &sheet.parties[0];
    assert_eq!(party.bills[0].overdue, 0);
    assert_eq!(party.balance, 10_000, "still open, and still on the sheet");
    assert_eq!(party.overdue, 0, "nothing of it is late");
    assert_eq!(party.oldest_overdue, 0);
    assert!(sheet.chase().is_empty(), "nobody to ring yet");
}

#[test]
fn a_receipt_pays_the_oldest_bill_first_and_only_that_one() {
    let f = fixture();
    sale(&f, "Ram Traders", "2026-04-01", 10_000);
    sale(&f, "Ram Traders", "2026-09-01", 20_000);
    receipt(&f, "Ram Traders", "2026-09-10", 10_000);

    let sheet = receivable(&f, "2026-09-20");
    let party = &sheet.parties[0];
    assert_eq!(party.bills.len(), 1, "only the September bill is open");
    assert_eq!(party.bills[0].amount, 20_000);
    assert_eq!(party.bills[0].balance, 20_000);
    assert_eq!(party.closed, 1, "one bill was cleared");
    assert_eq!(party.balance, 20_000);
}

#[test]
fn a_part_payment_sits_on_the_bill_it_paid_and_leaves_the_next_one_alone() {
    let f = fixture();
    sale(&f, "Ram Traders", "2026-04-01", 10_000);
    sale(&f, "Ram Traders", "2026-09-01", 20_000);
    receipt(&f, "Ram Traders", "2026-09-10", 4_000);

    let sheet = receivable(&f, "2026-09-20");
    let party = &sheet.parties[0];
    assert_eq!(party.bills.len(), 2);

    let april = &party.bills[0];
    assert_eq!(april.amount, 10_000);
    assert_eq!(april.settled, 4_000);
    assert_eq!(april.balance, 6_000);
    assert_eq!(april.settled_on.as_deref(), Some("2026-09-10"));
    assert!(april.is_part_paid());

    let september = &party.bills[1];
    assert_eq!(september.settled, 0);
    assert_eq!(september.balance, 20_000);
    assert_eq!(september.settled_on, None);
    assert_eq!(party.balance, 26_000);
}

#[test]
fn a_round_receipt_carries_on_into_the_next_bill() {
    let f = fixture();
    sale(&f, "Ram Traders", "2026-04-01", 10_000);
    sale(&f, "Ram Traders", "2026-05-01", 6_000);
    // 12,000 against two bills: the first goes, and 2,000 comes off the second.
    receipt(&f, "Ram Traders", "2026-06-01", 12_000);

    let sheet = receivable(&f, "2026-06-10");
    let party = &sheet.parties[0];
    assert_eq!(party.bills.len(), 1);
    assert_eq!(party.bills[0].date, "2026-05-01");
    assert_eq!(party.bills[0].settled, 2_000);
    assert_eq!(party.bills[0].balance, 4_000);
    assert_eq!(party.balance, 4_000);
}

#[test]
fn money_in_before_any_bill_is_an_advance_and_never_a_bill() {
    let f = fixture();
    open_ledger(&f, "Ram Traders", "Sundry Debtors");
    receipt(&f, "Ram Traders", "2026-04-05", 5_000);

    let sheet = receivable(&f, "2026-09-30");
    let party = &sheet.parties[0];
    assert!(party.bills.is_empty(), "an advance is not a bill");
    assert!(party.is_in_advance());
    assert_eq!(party.advance, 5_000);
    assert_eq!(party.balance, -5_000, "the shop is holding their money");
    assert_eq!(sheet.total, -5_000);
    assert!(sheet.chase().is_empty());
}

#[test]
fn an_advance_pays_the_next_bill_without_anybody_asking() {
    let f = fixture();
    open_ledger(&f, "Ram Traders", "Sundry Debtors");
    receipt(&f, "Ram Traders", "2026-04-05", 5_000);
    sale(&f, "Ram Traders", "2026-05-01", 8_000);

    let sheet = receivable(&f, "2026-05-10");
    let party = &sheet.parties[0];
    assert_eq!(party.advance, 0, "the advance was used up");
    assert_eq!(party.bills.len(), 1);
    assert_eq!(party.bills[0].settled, 5_000);
    assert_eq!(party.bills[0].balance, 3_000);
    assert_eq!(party.balance, 3_000);
}

#[test]
fn a_journal_line_charged_to_the_party_is_on_account_not_a_bill() {
    let f = fixture();
    sale(&f, "Ram Traders", "2026-04-01", 10_000);
    journal(&f, "Ram Traders", "Cash", "2026-04-10", 2_000);

    let sheet = receivable(&f, "2026-04-20");
    let party = &sheet.parties[0];
    assert_eq!(party.bills.len(), 2);
    assert!(!party.bills[0].on_account, "the sale is a bill");
    assert!(party.bills[1].on_account, "the journal is not");
    assert_eq!(party.bills[1].amount, 2_000);
    assert_eq!(party.balance, 12_000);
}

#[test]
fn a_cancelled_bill_is_off_the_sheet_like_everywhere_else() {
    let f = fixture();
    let id = sale(&f, "Ram Traders", FY_START, 10_000);
    voucher::cancel(&f.conn, id, "wrong party").expect("cancel");

    let sheet = receivable(&f, "2026-04-11");
    assert!(sheet.is_empty());
    assert_eq!(sheet.total, 0);
}

#[test]
fn the_supplier_side_reads_the_other_way_round() {
    let f = fixture();
    purchase(&f, "Bansal Paper", "2026-04-01", 12_000);
    purchase(&f, "Bansal Paper", "2026-06-01", 7_000);
    payment(&f, "Bansal Paper", "2026-06-10", 12_000);

    let sheet = payable(&f, "2026-06-20");
    let party = &sheet.parties[0];
    assert_eq!(party.party, "Bansal Paper");
    assert_eq!(party.bills.len(), 1, "the April bill was paid");
    assert_eq!(party.bills[0].amount, 7_000);
    assert_eq!(party.bills[0].number, "PUR-0002");
    assert_eq!(party.balance, 7_000, "what the shop owes");
    assert_eq!(sheet.total, 7_000);
    assert!(receivable(&f, "2026-06-20").is_empty(), "not a customer");
}

#[test]
fn the_chase_list_puts_the_longest_late_at_the_top() {
    let f = fixture();
    sale(&f, "Ram Traders", "2026-04-01", 5_000);
    sale(&f, "Shyam Stores", "2026-06-01", 9_000);
    sale(&f, "Gita Hardware", "2026-10-01", 1_000);

    let sheet = receivable(&f, "2026-10-08");
    let chase = sheet.chase();
    let names: Vec<&str> = chase.iter().map(|party| party.party.as_str()).collect();
    assert_eq!(names, vec!["Ram Traders", "Shyam Stores", "Gita Hardware"]);
    assert_eq!(chase[0].oldest_overdue, 190);
    assert_eq!(sheet.overdue, 15_000);
    assert_eq!(sheet.total, 15_000);
}

#[test]
fn what_falls_due_next_week_is_counted_and_the_rest_is_not() {
    let f = fixture();
    let near = sale(&f, "Ram Traders", "2026-10-01", 5_000);
    credit_days(&f, near, 10); // due 2026-10-11
    let far = sale(&f, "Shyam Stores", "2026-10-01", 9_000);
    credit_days(&f, far, 60); // due in December

    let sheet = receivable(&f, "2026-10-08");
    let ram = sheet.bills_of("Ram Traders").expect("Ram");
    assert_eq!(ram.next_due.as_deref(), Some("2026-10-11"));
    assert_eq!(ram.next_due_amount, 5_000);
    assert_eq!(
        sheet.due_next_week, 5_000,
        "the December bill is not this week"
    );
}

#[test]
fn the_sheet_adds_up_to_what_the_ageing_report_says() {
    let f = fixture();
    sale(&f, "Ram Traders", "2026-04-01", 10_000);
    sale(&f, "Ram Traders", "2026-09-01", 20_000);
    receipt(&f, "Ram Traders", "2026-09-10", 10_500);
    sale(&f, "Shyam Stores", "2026-07-15", 3_000);
    purchase(&f, "Bansal Paper", "2026-08-01", 4_000);
    payment(&f, "Bansal Paper", "2026-08-20", 1_000);

    let aged = reports::ageing(
        &f.conn,
        &f.company,
        AgeingSide::Receivable,
        Some("2026-10-01"),
    )
    .expect("ageing");
    let sheet = receivable(&f, "2026-10-01");
    assert_eq!(sheet.total, aged.total, "one figure, two ways of saying it");
    for row in &aged.rows {
        let party = sheet
            .bills_of(&row.party)
            .unwrap_or_else(|| panic!("no bill row for {}", row.party));
        assert_eq!(party.balance, row.total, "party by party, to the paisa");
    }

    let aged_payable =
        reports::ageing(&f.conn, &f.company, AgeingSide::Payable, Some("2026-10-01"))
            .expect("ageing");
    assert_eq!(payable(&f, "2026-10-01").total, aged_payable.total);
}

#[test]
fn the_csv_is_a_spreadsheet_and_the_json_names_itself() {
    let f = fixture();
    let id = sale(&f, "Ram Traders", FY_START, 10_000);
    credit_days(&f, id, 15);
    receipt(&f, "Ram Traders", "2026-04-20", 4_000);
    let sheet = receivable(&f, "2026-04-30");

    let csv = export::billwise_csv(&sheet);
    assert!(
        csv.starts_with(
            "Party,Bill,Date,Due date,Days,Overdue,Amount,Settled,Balance,Settled on,Kind\r\n"
        ),
        "the columns a shop works down"
    );
    assert!(csv.contains("Ram Traders,SAL-0001,2026-04-01,2026-04-16"));
    assert!(
        csv.contains(",100.00,40.00,60.00,2026-04-20,bill"),
        "plain rupees"
    );
    assert!(csv.lines().last().unwrap_or("").starts_with("Total,"));
    assert!(csv.ends_with("\r\n"));

    let json = export::billwise_json(&sheet).expect("json");
    let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
    assert_eq!(value["kind"], "billwise");
    assert_eq!(value["data"]["total"], 6_000, "paise, exact");
    assert_eq!(value["data"]["parties"][0]["bills"][0]["overdue"], 14);
}

#[test]
fn an_empty_book_is_an_empty_sheet_and_says_so_quietly() {
    let f = fixture();
    let sheet = receivable(&f, FY_START);
    assert!(sheet.is_empty());
    assert_eq!(sheet.total, 0);
    assert_eq!(sheet.overdue, 0);
    assert_eq!(sheet.due_next_week, 0);
    assert_eq!(sheet.closed, 0);
    assert!(sheet.parties.is_empty());
    assert!(sheet.bills_of("nobody").is_none());
}

#[test]
fn both_sides_of_the_books_come_back_as_one_sheet() {
    let f = fixture();
    sale(&f, "Ram Traders", FY_START, 10_000);
    purchase(&f, "Sharma Mills", FY_START, 7_500);

    let sheet = billwise::both(&f.conn, &f.company, Some("2026-10-01")).expect("both");
    assert_eq!(sheet.as_on, "2026-10-01");
    assert_eq!(
        sheet.receivable.as_on, sheet.as_on,
        "one day for the page, not one per side"
    );
    assert_eq!(sheet.receivable.side, AgeingSide::Receivable);
    assert_eq!(sheet.payable.side, AgeingSide::Payable);
    assert_eq!(sheet.receivable.total, 10_000, "what is to come in");
    assert_eq!(sheet.payable.total, 7_500, "what is to go out");
    assert!(!sheet.is_empty());
}

#[test]
fn an_empty_pair_of_books_is_an_empty_page() {
    let f = fixture();
    let sheet = billwise::both(&f.conn, &f.company, None).expect("both");
    assert!(sheet.is_empty());
    assert_eq!(sheet.receivable.total, 0);
    assert_eq!(sheet.payable.total, 0);
}

#[test]
fn the_report_kind_is_the_same_sheet_the_engine_draws() {
    let f = fixture();
    let id = sale(&f, "Ram Traders", FY_START, 10_000);
    credit_days(&f, id, 15);
    purchase(&f, "Sharma Mills", FY_START, 7_500);

    let request = export::ReportRequest {
        kind: export::ReportKind::BillWise,
        date_to: Some("2026-10-01"),
        ..Default::default()
    };
    let report = export::build(&f.conn, &f.company, &request).expect("built");
    assert_eq!(report.kind(), "bill_wise");
    assert_eq!(
        report.file_name("2026-10-01", "csv"),
        "bill_wise-2026-10-01.csv"
    );

    let csv = report.to_csv();
    assert!(
        csv.starts_with(
            "Party,Bill,Date,Due date,Days,Overdue,Amount,Settled,Balance,Settled on,Kind\r\n"
        ),
        "the same eleven columns as the single side"
    );
    assert!(
        csv.contains(",receivable\r\n") && csv.contains(",payable\r\n"),
        "each side is named over its own rows"
    );
    assert!(
        csv.contains("Ram Traders,SAL-0001,2026-04-01,2026-04-16"),
        "the due date reaches the file"
    );
    assert_eq!(csv.matches("Total,").count(), 2, "one total per side");
    assert!(csv.ends_with("\r\n"));

    let json = report.to_json().expect("json");
    let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
    assert_eq!(value["kind"], "bill_wise");
    assert_eq!(value["data"]["receivable"]["total"], 10_000);
    assert_eq!(value["data"]["payable"]["total"], 7_500);
}
