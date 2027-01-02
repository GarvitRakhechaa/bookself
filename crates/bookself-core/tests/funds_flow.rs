//! Funds flow: the sources and uses of working capital.
//!
//! The statement rests on one identity -- sources less applications is the change in
//! working capital -- so every test here recomputes the two sides from the vouchers it
//! posted and then asks the statement to balance against the balance sheet, not against
//! itself.
//!
//! Funds are working capital: cash, bank, debtors, stock, advances, creditors, duties,
//! provisions and the bank overdraft. Capital, borrowings, fixed assets and investments
//! are the long-term accounts that move it, and the period's profit is the source no
//! voucher mentions.

mod common;

use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::ledger::{self, NewLedger};
use bookself_core::reports;
use bookself_core::voucher::{self, JournalInput, SaleInput};
use common::{fixture, Fixture, FY_START, LATER};

/// Working capital computed the long way round, from the trial balance and a group list
/// written out here, so the engine's own [`reports::working_capital`] is not the only
/// thing that knows what the phrase means.
fn working_capital_by_hand(f: &Fixture, as_of: &str) -> i64 {
    let rows = [
        "Cash-in-Hand",
        "Bank Accounts",
        "Sundry Debtors",
        "Stock-in-Hand",
        "Loans & Advances (Asset)",
        "Sundry Creditors",
        "Duties & Taxes",
        "Provisions",
        "Bank OD A/c",
    ];
    let total: i64 = reports::ledger_balances(&f.conn, f.company.id, None, Some(as_of), true)
        .expect("balances")
        .iter()
        .filter(|balance| rows.contains(&balance.group_name.as_str()))
        .map(|balance| balance.net())
        .sum();
    total
}

fn new_ledger(f: &Fixture, name: &str, group: &str) {
    ledger::create(&f.conn, f.company.id, &NewLedger::new(name, group)).expect("ledger");
}

fn journal(f: &Fixture, debit: &str, credit: &str, amount: i64, date: &str) {
    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit,
            credit,
            amount,
            date: Some(date),
            narration: "funds",
            number: None,
        },
    )
    .expect("journal");
}

/// 50,000 of capital in, 12,000 of furniture out, a 1,000 sale on credit and 150 of rent
/// paid from the cash box. Profit for the year is therefore 850.
fn a_year_of_funds() -> Fixture {
    let f = fixture();
    new_ledger(&f, "Furniture", "Fixed Assets");
    new_ledger(&f, "Rent", "Indirect Expenses");

    journal(&f, "Bank", "Capital", 5_000_000, FY_START);
    journal(&f, "Furniture", "Bank", 1_200_000, LATER);
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(LATER),
            ..Default::default()
        },
    )
    .expect("sale");
    journal(&f, "Rent", "Cash", 15_000, LATER);

    f
}

#[test]
fn sources_and_uses_of_working_capital_add_up_by_hand() {
    let f = a_year_of_funds();
    let flow = reports::funds_flow(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("flow");

    // Nothing was in the books before the year opened.
    assert_eq!(flow.opening_working_capital, 0);

    // Trading brought in 1,000 less 150 of rent.
    assert_eq!(flow.profit, 85_000);

    assert_eq!(flow.sources.len(), 1);
    assert_eq!(flow.sources[0].ledger, "Capital");
    assert_eq!(flow.sources[0].group, "Capital Account");
    assert_eq!(flow.sources[0].amount, 5_000_000);

    assert_eq!(flow.applications.len(), 1);
    assert_eq!(flow.applications[0].ledger, "Furniture");
    assert_eq!(flow.applications[0].group, "Fixed Assets");
    assert_eq!(flow.applications[0].amount, -1_200_000);

    assert_eq!(flow.total_sources, 5_085_000);
    assert_eq!(flow.total_applications, 1_200_000);
    assert_eq!(flow.net_change, 3_885_000);
    assert_eq!(flow.closing_working_capital, 3_885_000);
}

#[test]
fn the_change_in_working_capital_is_what_the_two_sides_explain() {
    let f = a_year_of_funds();
    let flow = reports::funds_flow(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("flow");

    assert!(flow.reconciles());
    // Not the engine's own word for it: the closing figure is what the short-term
    // accounts say when read one by one off the trial balance.
    assert_eq!(
        flow.closing_working_capital,
        working_capital_by_hand(&f, LATER)
    );
    assert_eq!(
        flow.opening_working_capital,
        working_capital_by_hand(&f, "2026-03-31")
    );
    // 38,000 bank, 1,180 debtors, 180 of GST owed, 150 owed to nobody but the cash box.
    assert_eq!(
        flow.closing_working_capital,
        3_800_000 + 118_000 - 18_000 - 15_000
    );
}

#[test]
fn a_loan_taken_is_a_source_because_its_side_of_the_entry_is_a_credit() {
    let f = fixture();
    new_ledger(&f, "SBI Loan", "Loans (Liability)");

    journal(&f, "Bank", "SBI Loan", 2_000_000, FY_START);
    journal(&f, "SBI Loan", "Bank", 500_000, LATER);

    let flow = reports::funds_flow(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("flow");

    // Net movement on the loan: 20,000 in, 5,000 back out, so 15,000 of funds.
    assert_eq!(flow.sources.len(), 1);
    assert_eq!(flow.sources[0].ledger, "SBI Loan");
    assert_eq!(flow.sources[0].amount, 1_500_000);
    assert!(flow.applications.is_empty());
    assert_eq!(flow.profit, 0);
    assert_eq!(flow.total_sources, 1_500_000);
    assert_eq!(flow.net_change, 1_500_000);
    assert!(flow.reconciles());
    assert_eq!(
        flow.closing_working_capital,
        working_capital_by_hand(&f, LATER)
    );

    // And the other direction: a repayment with nothing drawn in this window is an
    // application, not a negative source.
    let g = fixture();
    new_ledger(&g, "SBI Loan", "Loans (Liability)");
    journal(&g, "SBI Loan", "Bank", 300_000, LATER);

    let repaid =
        reports::funds_flow(&g.conn, &g.company, Some(FY_START), Some(LATER)).expect("flow");
    assert!(repaid.sources.is_empty());
    assert_eq!(repaid.applications.len(), 1);
    assert_eq!(repaid.applications[0].ledger, "SBI Loan");
    assert_eq!(repaid.applications[0].amount, -300_000);
    assert_eq!(repaid.total_sources, 0);
    assert_eq!(repaid.total_applications, 300_000);
    assert_eq!(repaid.net_change, -300_000);
    assert!(repaid.reconciles());
    assert_eq!(
        repaid.closing_working_capital,
        working_capital_by_hand(&g, LATER)
    );
}

#[test]
fn a_fixed_asset_sold_is_a_source_because_its_side_of_the_entry_is_a_credit() {
    let f = fixture();
    new_ledger(&f, "Old Machine", "Fixed Assets");

    // Sold for 10,000: the bank is debited, the asset credited, and a credit on a
    // long-term account is money coming in -- no special case for "sale".
    journal(&f, "Bank", "Old Machine", 1_000_000, LATER);

    let flow = reports::funds_flow(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("flow");

    assert_eq!(flow.sources.len(), 1);
    assert_eq!(flow.sources[0].ledger, "Old Machine");
    assert_eq!(flow.sources[0].amount, 1_000_000);
    assert!(flow.applications.is_empty());
    assert_eq!(flow.net_change, 1_000_000);
    assert!(flow.reconciles());
}

#[test]
fn the_opening_working_capital_is_what_the_year_had_already_built() {
    let f = fixture();
    journal(&f, "Bank", "Capital", 1_000_000, FY_START);

    // A window that starts in December: everything before it is the opening figure, not
    // a source of this statement.
    let flow = reports::funds_flow(&f.conn, &f.company, Some("2026-12-01"), Some("2026-12-31"))
        .expect("flow");

    assert_eq!(flow.period_start, "2026-12-01");
    assert_eq!(flow.period_end, "2026-12-31");
    assert_eq!(flow.opening_working_capital, 1_000_000);
    assert!(flow.sources.is_empty());
    assert!(flow.applications.is_empty());
    assert_eq!(flow.profit, 0);
    assert_eq!(flow.net_change, 0);
    assert_eq!(flow.closing_working_capital, 1_000_000);
    assert!(flow.reconciles());
}

#[test]
fn an_empty_company_has_no_sources_and_no_uses() {
    let f = fixture();
    // A blank box means "the year so far", the same rule the other reports follow.
    let flow = reports::funds_flow(&f.conn, &f.company, Some(""), Some("")).expect("flow");

    assert_eq!(flow.period_start, FY_START);
    assert!(flow.sources.is_empty());
    assert!(flow.applications.is_empty());
    assert_eq!(flow.profit, 0);
    assert_eq!(flow.total_sources, 0);
    assert_eq!(flow.total_applications, 0);
    assert_eq!(flow.opening_working_capital, 0);
    assert_eq!(flow.closing_working_capital, 0);
    assert!(flow.reconciles());
}

#[test]
fn the_funds_flow_exports_like_every_other_report() {
    let f = a_year_of_funds();
    let flow = reports::funds_flow(&f.conn, &f.company, Some(FY_START), Some(LATER)).expect("flow");

    let csv = Report::FundsFlow(flow.clone()).to_csv();
    assert_eq!(
        csv.lines().next().expect("header"),
        "Side,Particulars,Group,Amount"
    );
    assert!(csv.contains("Opening,Working capital at the start,,0.00"));
    assert!(csv.contains("Source,Profit for the period,,850.00"));
    assert!(csv.contains("Source,Capital,Capital Account,50000.00"));
    assert!(csv.contains("Source,Total sources,,50850.00"));
    assert!(csv.contains("Application,Furniture,Fixed Assets,-12000.00"));
    assert!(csv.contains("Application,Total applications,,12000.00"));
    assert!(csv.contains("Net change,Sources less applications,,38850.00"));
    assert!(csv.contains("Closing,Working capital at the end,,38850.00"));

    let json = Report::FundsFlow(flow.clone()).to_json().expect("json");
    assert!(json.contains("\"kind\": \"funds_flow\""));
    assert!(json.contains("\"profit\": 85000"));
    assert!(json.contains("\"closing_working_capital\": 3885000"));
    assert!(json.contains("\"total_applications\": 1200000"));

    // The seam: the window and the terminal ask for the same report by name.
    assert_eq!(ReportKind::parse("funds_flow"), Some(ReportKind::FundsFlow));
    assert_eq!(ReportKind::FundsFlow.name(), "funds_flow");
    assert_eq!(
        Report::FundsFlow(flow.clone()).file_name("2026-12-15", "csv"),
        "funds_flow-2026-12-15.csv"
    );
    let built = export::build(
        &f.conn,
        &f.company,
        &ReportRequest {
            kind: ReportKind::FundsFlow,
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
        Report::FundsFlow(other) => assert_eq!(other.net_change, flow.net_change),
        other => panic!("built the wrong report: {}", other.kind()),
    }
}
