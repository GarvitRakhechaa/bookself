//! Cash flow: where the money came from and where it went.
//!
//! Every test here recomputes the figures from the vouchers it posted instead of
//! trusting the engine, and every one of them ends by checking the same promise: the
//! opening balance plus the three sections is the closing balance. A statement that does
//! not reconcile is worse than no statement at all.

mod common;

use bookself_core::chart;
use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::ledger::{self, NewLedger};
use bookself_core::reports::{self, CashClass};
use bookself_core::voucher::{self, JournalInput, SaleInput, TransferInput};
use common::{fixture, Fixture, FY_START, LATER};

/// Cash and bank as the ledgers themselves state it, straight from the trial balance.
fn cash_and_bank(f: &Fixture, as_of: &str) -> i64 {
    reports::ledger_balances(&f.conn, f.company.id, None, Some(as_of), true)
        .expect("balances")
        .iter()
        .filter(|balance| {
            balance.group_name == chart::GROUP_CASH || balance.group_name == chart::GROUP_BANK
        })
        .map(|balance| balance.net())
        .sum()
}

fn new_ledger(f: &Fixture, name: &str, group: &str) {
    ledger::create(&f.conn, f.company.id, &NewLedger::new(name, group)).expect("ledger");
}

/// One of each kind of money movement, all inside the financial year:
///
/// * 50,000 of capital paid into the bank          -> financing in
/// * 12,000 of furniture bought by cheque           -> investing out
/// * a 1,180 sale on credit, then the 1,180 received -> operating in
/// * 150 of rent paid from the cash box             -> operating out
/// * 200 moved from the bank to the cash box        -> not a cash flow at all
fn a_year_of_money() -> Fixture {
    let f = fixture();
    new_ledger(&f, "Furniture", "Fixed Assets");
    new_ledger(&f, "Rent", "Indirect Expenses");

    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Bank",
            credit: "Capital",
            amount: 5_000_000,
            date: Some(FY_START),
            narration: "capital",
            number: None,
        },
    )
    .expect("capital");

    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");

    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Furniture",
            credit: "Bank",
            amount: 1_200_000,
            date: Some(LATER),
            narration: "furniture",
            number: None,
        },
    )
    .expect("furniture");

    voucher::receipt(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Ram Traders",
            to: "Bank",
            amount: 118_000,
            date: Some(LATER),
            narration: "received",
            number: None,
        },
    )
    .expect("receipt");

    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Rent",
            credit: "Cash",
            amount: 15_000,
            date: Some(LATER),
            narration: "rent",
            number: None,
        },
    )
    .expect("rent");

    voucher::contra(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Bank",
            to: "Cash",
            amount: 20_000,
            date: Some(LATER),
            narration: "to the cash box",
            number: None,
        },
    )
    .expect("contra");

    f
}

#[test]
fn a_year_of_money_lands_in_the_right_sections() {
    let f = a_year_of_money();
    let flow = reports::cash_flow(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("flow");

    // Nothing was in the books the day before the year started.
    assert_eq!(flow.opening, 0);

    // The trading cycle: 1,180 received from the debtor less 150 of rent.
    assert_eq!(flow.total_for(CashClass::Operating), 103_000);
    assert_eq!(flow.total_for(CashClass::Investing), -1_200_000);
    assert_eq!(flow.total_for(CashClass::Financing), 5_000_000);
    assert_eq!(flow.net_change, 3_903_000);
    assert_eq!(flow.closing, 3_903_000);

    let operating = &flow.sections[0];
    assert_eq!(operating.class, CashClass::Operating);
    assert_eq!(operating.items.len(), 2);
    assert_eq!(operating.items[0].ledger, "Ram Traders");
    assert_eq!(operating.items[0].group, chart::GROUP_DEBTORS);
    assert_eq!(operating.items[0].amount, 118_000);
    assert_eq!(operating.items[1].ledger, "Rent");
    assert_eq!(operating.items[1].amount, -15_000);

    assert_eq!(flow.sections[1].items[0].ledger, "Furniture");
    assert_eq!(flow.sections[1].items[0].group, "Fixed Assets");
    assert_eq!(flow.sections[2].items[0].ledger, "Capital");
    assert_eq!(flow.sections[2].items[0].group, "Capital Account");
}

#[test]
fn the_statement_reconciles_with_the_cash_and_bank_ledgers() {
    let f = a_year_of_money();
    let flow = reports::cash_flow(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("flow");

    assert!(flow.reconciles());
    // The closing figure is not a promise the statement makes to itself: it is what the
    // cash and bank ledgers say, read off the trial balance.
    assert_eq!(flow.closing, cash_and_bank(&f, LATER));
    assert_eq!(flow.closing, 3_903_000);
}

#[test]
fn a_contra_is_not_a_cash_flow() {
    let f = fixture();
    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Bank",
            credit: "Capital",
            amount: 1_000_000,
            date: Some(FY_START),
            narration: "capital",
            number: None,
        },
    )
    .expect("capital");
    voucher::contra(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Bank",
            to: "Cash",
            amount: 300_000,
            date: Some(FY_START),
            narration: "cash box",
            number: None,
        },
    )
    .expect("contra");

    let flow = reports::cash_flow(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("flow");

    // Money moving between two pockets of the same pocket is a move, not a flow.
    assert!(flow.sections[0].items.is_empty());
    assert!(flow.sections[1].items.is_empty());
    assert_eq!(flow.total_for(CashClass::Financing), 1_000_000);
    assert_eq!(flow.closing, 1_000_000);
    assert_eq!(flow.closing, cash_and_bank(&f, LATER));
    assert!(flow.reconciles());
}

#[test]
fn investing_is_not_financing_even_though_both_move_the_bank() {
    let f = fixture();
    new_ledger(&f, "Fixed Deposit", "Investments");
    new_ledger(&f, "SBI Loan", "Loans (Liability)");

    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Bank",
            credit: "SBI Loan",
            amount: 2_000_000,
            date: Some(FY_START),
            narration: "loan taken",
            number: None,
        },
    )
    .expect("loan");
    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Fixed Deposit",
            credit: "Bank",
            amount: 500_000,
            date: Some(FY_START),
            narration: "fd placed",
            number: None,
        },
    )
    .expect("fd");

    let flow = reports::cash_flow(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("flow");

    assert_eq!(flow.total_for(CashClass::Financing), 2_000_000);
    assert_eq!(flow.total_for(CashClass::Investing), -500_000);
    assert_eq!(flow.total_for(CashClass::Operating), 0);
    assert_eq!(flow.closing, 1_500_000);
    assert!(flow.reconciles());
}

#[test]
fn the_opening_balance_is_the_cash_before_the_period() {
    let f = fixture();
    new_ledger(&f, "Rent", "Indirect Expenses");
    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Bank",
            credit: "Capital",
            amount: 1_000_000,
            date: Some(FY_START),
            narration: "capital",
            number: None,
        },
    )
    .expect("capital");
    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Rent",
            credit: "Bank",
            amount: 100_000,
            date: Some("2026-06-01"),
            narration: "rent",
            number: None,
        },
    )
    .expect("rent");

    // A window that starts long after the money came in: the year's earlier movements are
    // the opening balance now, not a section of this statement.
    let flow = reports::cash_flow(&f.conn, &f.company, Some("2026-12-01"), Some("2026-12-31"))
        .expect("flow");

    assert_eq!(flow.period_start, "2026-12-01");
    assert_eq!(flow.period_end, "2026-12-31");
    assert_eq!(flow.opening, 900_000);
    assert_eq!(flow.net_change, 0);
    assert_eq!(flow.closing, 900_000);
    assert_eq!(flow.closing, cash_and_bank(&f, "2026-12-31"));
    assert!(flow.reconciles());
}

#[test]
fn an_empty_company_still_has_three_sections() {
    let f = fixture();
    // A blank box means "the year so far", the same rule the other reports follow.
    let flow = reports::cash_flow(&f.conn, &f.company, Some(""), Some("")).expect("flow");

    assert_eq!(flow.period_start, FY_START);
    assert_eq!(flow.sections.len(), 3);
    assert_eq!(
        flow.sections.iter().map(|s| s.class).collect::<Vec<_>>(),
        vec![
            CashClass::Operating,
            CashClass::Investing,
            CashClass::Financing
        ]
    );
    assert!(flow.sections.iter().all(|section| section.total == 0));
    assert_eq!(flow.opening, 0);
    assert_eq!(flow.net_change, 0);
    assert_eq!(flow.closing, 0);
    assert!(flow.reconciles());
}

#[test]
fn the_cash_flow_exports_like_every_other_report() {
    let f = a_year_of_money();
    let flow = reports::cash_flow(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("flow");

    let csv = Report::CashFlow(flow.clone()).to_csv();
    let first = csv.lines().next().expect("header");
    assert_eq!(first, "Section,Particulars,Group,Amount");
    assert!(csv.contains("Operating activities,Ram Traders,Sundry Debtors,1180.00"));
    assert!(csv.contains("Operating activities,Total,,1030.00"));
    assert!(csv.contains("Investing activities,Furniture,Fixed Assets,-12000.00"));
    assert!(csv.contains("Financing activities,Total,,50000.00"));
    assert!(csv.contains("Opening,Cash and bank at the start,,0.00"));
    assert!(csv.contains("Net change,Money in less money out,,39030.00"));
    assert!(csv.contains("Closing,Cash and bank at the end,,39030.00"));

    let json = Report::CashFlow(flow.clone()).to_json().expect("json");
    assert!(json.contains("\"kind\": \"cash_flow\""));
    assert!(json.contains("\"class\": \"operating\""));
    assert!(json.contains("\"opening\": 0"));
    assert!(json.contains("\"closing\": 3903000"));

    // The seam: the window and the terminal ask for the same report by name.
    assert_eq!(ReportKind::parse("cash_flow"), Some(ReportKind::CashFlow));
    assert_eq!(ReportKind::CashFlow.name(), "cash_flow");
    // The file name comes from the report, not from the kind: the kind names the report,
    // the report owns the bytes that get written.
    assert_eq!(
        Report::CashFlow(flow.clone()).file_name("2026-12-15", "csv"),
        "cash_flow-2026-12-15.csv"
    );
    let built = export::build(
        &f.conn,
        &f.company,
        &ReportRequest {
            kind: ReportKind::CashFlow,
            date_from: Some(FY_START),
            date_to: Some(LATER),
            ledger: None,
            item: None,
            group: None,
            portal_json: None,
        },
    )
    .expect("build");
    match built {
        Report::CashFlow(other) => assert_eq!(other.closing, flow.closing),
        other => panic!("built the wrong report: {}", other.kind()),
    }
}
