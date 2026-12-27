//! Bank statements: the CSV a bank hands you, matched against one ledger.
//!
//! The files here are shaped like the ones Indian banks actually export -- an HDFC-style
//! preamble above the header, quoted narrations with commas inside, `1,234.56` amounts,
//! `Dr`/`Cr` markers, and dates as `dd/mm/yyyy`. The book side is posted through the engine,
//! so the reconciliation is checked against real vouchers and a real ledger statement.

mod common;

use bookself_core::bank_statement::{self, BankStatement};
use bookself_core::ledger::{self, NewLedger};
use bookself_core::voucher::{self, TransferInput};
use common::fixture;

/// A file with the preamble and header a real export carries.
const HDFC: &str = "\
Statement of Account
Account No: 50100123456789
From 01/12/2026 To 31/12/2026

Date,Narration,Chq/Ref No,Value Date,Withdrawal Amt,Deposit Amt,Closing Balance
01/12/2026,\"UPI/RAM TRADERS, JAIPUR\",UPI4471,01/12/2026,,5000.00,5000.00
05/12/2026,CHEQUE PAID 112233,112233,05/12/2026,1200.00,,3800.00
20/12/2026,BANK CHARGES,,20/12/2026,59.00,,3741.00
";

/// The same money, but from a bank that gives one amount column and a Dr/Cr marker.
const SINGLE_COLUMN: &str = "\
Txn Date,Description,Amount,Dr/Cr,Balance
01/12/2026,UPI/RAM TRADERS,5000.00,Cr,5000.00
05/12/2026,CHQ 112233,1200.00,Dr,3800.00
";

fn ledger_of(f: &common::Fixture, name: &str, group: &str) {
    ledger::create(&f.conn, f.company.id, &NewLedger::new(name, group)).expect("ledger");
}

/// Books holding the two receipts and one cheque that the files above talk about.
fn books() -> common::Fixture {
    let f = fixture();
    ledger_of(&f, "Ram Traders", "Sundry Debtors");
    ledger_of(&f, "Rent", "Indirect Expenses");

    // 5,000 in from a customer on the 1st, exactly as the bank saw it.
    voucher::receipt(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Ram Traders",
            to: "Bank",
            amount: 500_000,
            date: Some("2026-12-01"),
            narration: "UPI from Ram Traders",
            number: None,
        },
    )
    .expect("receipt");

    // A cheque written on the 3rd that the bank cleared on the 5th.
    voucher::payment(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Bank",
            to: "Rent",
            amount: 120_000,
            date: Some("2026-12-03"),
            narration: "cheque 112233",
            number: None,
        },
    )
    .expect("payment");
    f
}

#[test]
fn a_statement_reads_through_its_preamble_and_its_quoted_narrations() {
    let statement = BankStatement::parse(HDFC).expect("parse");

    assert_eq!(statement.lines.len(), 3);
    assert_eq!(statement.lines[0].date, "2026-12-01");
    assert_eq!(statement.lines[0].narration, "UPI/RAM TRADERS, JAIPUR");
    assert_eq!(statement.lines[0].amount, 500_000, "money in is positive");
    assert_eq!(statement.lines[1].amount, -120_000, "money out is negative");
    assert_eq!(statement.lines[2].amount, -5_900);

    // The last balance in the file is what the bank says the account holds.
    assert_eq!(statement.closing_balance, Some(374_100));
    assert_eq!(
        statement.period(),
        Some(("2026-12-01".to_string(), "2026-12-20".to_string()))
    );

    // 5,000 came in; 1,200 and 59 went out.
    assert_eq!(statement.totals(), (500_000, 125_900));
}

#[test]
fn a_single_amount_column_uses_its_dr_cr_marker() {
    let statement = BankStatement::parse(SINGLE_COLUMN).expect("parse");

    assert_eq!(statement.lines.len(), 2);
    assert_eq!(statement.lines[0].amount, 500_000, "Cr is money in");
    assert_eq!(statement.lines[1].amount, -120_000, "Dr is money out");
    assert_eq!(statement.lines[1].narration, "CHQ 112233");
}

#[test]
fn a_file_without_a_date_or_an_amount_is_refused_with_a_reason() {
    let no_date =
        BankStatement::parse("Narration,Amount\nSOMETHING,500.00\n").expect_err("no date column");
    assert!(no_date.to_string().contains("date"), "{no_date}");

    let no_amount =
        BankStatement::parse("Date,Narration\n01/12/2026,SOMETHING\n").expect_err("no amount");
    assert!(no_amount.to_string().contains("date"), "{no_amount}");

    let header_only =
        BankStatement::parse("Date,Narration,Withdrawal Amt,Deposit Amt\n01/12/2026,opening,,,\n")
            .expect_err("no line with an amount");
    assert!(header_only.to_string().contains("no line"), "{header_only}");

    assert!(BankStatement::parse("").is_err());
}

#[test]
fn the_two_sides_are_matched_by_amount_and_a_three_day_window() {
    let f = books();
    let statement = BankStatement::parse(HDFC).expect("parse");

    let result =
        bank_statement::reconcile(&f.conn, f.company.id, "Bank", &statement, 3).expect("reconcile");

    // The receipt is on the same day; the cheque was written on the 3rd and cleared on the
    // 5th, which is two days inside the window.
    assert_eq!(result.counts(), (2, 1, 0));
    assert_eq!(result.matched[0].gap_days, 0);
    assert_eq!(result.matched[1].gap_days, 2);
    assert_eq!(result.matched[1].book.voucher, "PMT-0001");

    // What only the bank has is the thing the bookkeeper still has to post.
    assert_eq!(result.only_in_statement.len(), 1);
    assert_eq!(result.only_in_statement[0].narration, "BANK CHARGES");
    assert_eq!(result.only_in_statement[0].amount, -5_900);

    // And that charge is exactly why the two sides disagree.
    assert_eq!(result.book_closing, 380_000);
    assert_eq!(result.statement_closing, Some(374_100));
    assert_eq!(
        result.difference(),
        Some(-5_900),
        "the bank is 59 ahead of you"
    );
}

#[test]
fn a_cheque_in_the_post_is_books_only_and_explains_the_difference() {
    let f = books();
    // Written on the 4th, posted at once, but the bank had not seen it by the 5th.
    voucher::payment(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Bank",
            to: "Rent",
            amount: 200_000,
            date: Some("2026-12-04"),
            narration: "cheque in the post",
            number: None,
        },
    )
    .expect("payment");

    // A file that stops on the day of the cheque: the bank charge has not happened yet.
    let file = HDFC.replace("20/12/2026,BANK CHARGES,,20/12/2026,59.00,,3741.00", "");
    let statement = BankStatement::parse(&file).expect("parse");
    let result =
        bank_statement::reconcile(&f.conn, f.company.id, "Bank", &statement, 3).expect("reconcile");

    assert_eq!(result.counts(), (2, 0, 1));
    assert_eq!(result.only_in_books.len(), 1);
    assert_eq!(result.only_in_books[0].amount, -200_000);
    assert!(
        !result.only_in_books[0].particulars.is_empty(),
        "names the other side"
    );

    // Books have paid 2,000 the bank has not; that is the whole of the gap.
    assert_eq!(result.book_closing, 180_000);
    assert_eq!(result.statement_closing, Some(380_000));
    assert_eq!(result.difference(), Some(200_000));
}

#[test]
fn a_line_outside_the_window_is_not_forced_into_a_match() {
    let f = books();
    let statement = BankStatement::parse(HDFC).expect("parse");
    // Zero tolerance: only the same-day receipt survives.
    let strict =
        bank_statement::reconcile(&f.conn, f.company.id, "Bank", &statement, 0).expect("reconcile");

    assert_eq!(strict.counts(), (1, 2, 1));
    assert_eq!(strict.only_in_books[0].amount, -120_000);
}

#[test]
fn a_gap_of_exactly_the_window_still_matches() {
    let f = books();
    // The bank shows the cheque on the 6th; the books wrote it on the 3rd.
    let file = "\
Date,Narration,Withdrawal Amt,Deposit Amt,Closing Balance
01/12/2026,UPI/RAM TRADERS,,5000.00,5000.00
06/12/2026,CHEQUE PAID 112233,1200.00,,3800.00
";
    let statement = BankStatement::parse(file).expect("parse");

    // Three days is inside a three day window, and outside a two day one.
    let inside =
        bank_statement::reconcile(&f.conn, f.company.id, "Bank", &statement, 3).expect("reconcile");
    assert_eq!(inside.counts(), (2, 0, 0));
    assert_eq!(inside.matched[1].gap_days, 3);

    let outside =
        bank_statement::reconcile(&f.conn, f.company.id, "Bank", &statement, 2).expect("reconcile");
    assert_eq!(outside.counts(), (1, 1, 1));
}

#[test]
fn a_cheque_of_the_same_amount_clears_only_one_book_line() {
    let f = books();
    ledger_of(&f, "Wages", "Direct Expenses");
    // Two payments of the same amount on the same day...
    for narration in ["wages one", "wages two"] {
        voucher::payment(
            &f.conn,
            &f.company,
            &TransferInput {
                from: "Bank",
                to: "Wages",
                amount: 50_000,
                date: Some("2026-12-10"),
                narration,
                number: None,
            },
        )
        .expect("payment");
    }
    // ...but the bank shows only one of them leaving.
    let file = "\
Date,Narration,Withdrawal Amt,Deposit Amt,Closing Balance
01/12/2026,UPI/RAM TRADERS,,5000.00,5000.00
05/12/2026,CHEQUE PAID 112233,1200.00,,3800.00
10/12/2026,CHEQUE PAID 900010,500.00,,3300.00
";
    let statement = BankStatement::parse(file).expect("parse");
    let result =
        bank_statement::reconcile(&f.conn, f.company.id, "Bank", &statement, 3).expect("reconcile");

    // Two statement lines cannot both eat the same 500 rupee book line.
    assert_eq!(result.counts(), (3, 0, 1));
    assert_eq!(result.only_in_books.len(), 1);
    assert_eq!(result.only_in_books[0].amount, -50_000);
}

#[test]
fn the_reconciliation_names_the_ledger_and_the_period_it_covered() {
    let f = books();
    let statement = BankStatement::parse(SINGLE_COLUMN).expect("parse");
    let result =
        bank_statement::reconcile(&f.conn, f.company.id, "Bank", &statement, 3).expect("reconcile");

    assert_eq!(result.ledger_name, "Bank");
    assert_eq!(result.period_start.as_deref(), Some("2026-12-01"));
    assert_eq!(result.period_end.as_deref(), Some("2026-12-05"));

    // Bank closing 3,800 and book closing 3,800: the two agree to the paisa.
    assert_eq!(result.book_closing, 380_000);
    assert_eq!(result.difference(), Some(0));

    // A ledger the books do not have is an engine error, not an empty reconciliation.
    assert!(
        bank_statement::reconcile(&f.conn, f.company.id, "No Such Bank", &statement, 3).is_err()
    );

    // A file with no lines has no period and no closing balance to compare against.
    let empty = BankStatement::default();
    assert_eq!(empty.period(), None);
    assert_eq!(empty.closing_balance, None);
}
