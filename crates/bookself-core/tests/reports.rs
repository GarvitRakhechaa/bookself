//! Reports must agree with each other. The trial balance is the referee.

mod common;

use bookself_core::reports;
use common::{fixture, seed_demo, FY_START, LATER};

#[test]
fn trial_balance_tallies_after_a_single_sale() {
    let f = fixture();
    bookself_core::voucher::sale(
        &f.conn,
        &f.company,
        &bookself_core::voucher::SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    let tb = reports::trial_balance(&f.conn, f.company.id, None).unwrap();
    assert!(tb.balanced());
    assert_eq!(tb.total_debit, 118_000);
    assert_eq!(tb.total_credit, 118_000);
}

#[test]
fn demo_trial_balance_tallies() {
    let f = fixture();
    seed_demo(&f);
    let tb = reports::trial_balance(&f.conn, f.company.id, None).unwrap();
    assert!(
        tb.balanced(),
        "debits {} credits {}",
        tb.total_debit,
        tb.total_credit
    );
}

#[test]
fn demo_profit_and_loss_matches_hand_math() {
    let f = fixture();
    seed_demo(&f);
    let pnl = reports::profit_and_loss(&f.conn, &f.company, None, None).unwrap();

    // Sales 35,000 · purchases 20,000 · rent 8,000 => profit 7,000
    assert_eq!(pnl.total_income, 3_500_000);
    assert_eq!(pnl.total_expense, 2_800_000);
    assert_eq!(pnl.profit(), 700_000);
    assert!(pnl.is_profit());
    assert_eq!(pnl.period_start, FY_START);
}

#[test]
fn demo_balance_sheet_balances() {
    let f = fixture();
    seed_demo(&f);
    let bs = reports::balance_sheet(&f.conn, &f.company, None).unwrap();
    assert!(
        bs.balanced(),
        "assets {} vs liabilities {} + profit {}",
        bs.total_assets,
        bs.total_liabilities,
        bs.profit
    );
    assert_eq!(bs.profit, 700_000);
}

#[test]
fn demo_gst_summary_net_payable() {
    let f = fixture();
    seed_demo(&f);
    let gst = reports::gst_summary(&f.conn, &f.company, None, None).unwrap();

    // output 18% of 35,000 = 6,300 · input 18% of 20,000 = 3,600
    assert_eq!(gst.total_output, 630_000);
    assert_eq!(gst.total_input, 360_000);
    assert_eq!(gst.net_payable(), 270_000);
}

#[test]
fn gst_summary_without_entries_is_an_error() {
    let f = fixture();
    let err = reports::gst_summary(&f.conn, &f.company, None, None).unwrap_err();
    assert!(err.to_string().contains("no GST entries"));
}

#[test]
fn ledger_statement_running_balance() {
    let f = fixture();
    bookself_core::voucher::sale(
        &f.conn,
        &f.company,
        &bookself_core::voucher::SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();
    bookself_core::voucher::receipt(
        &f.conn,
        &f.company,
        &bookself_core::voucher::TransferInput {
            from: "Ram Traders",
            to: "Bank",
            amount: 50_000,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();

    let statement =
        reports::ledger_statement(&f.conn, f.company.id, "Ram Traders", None, None).unwrap();
    assert_eq!(statement.opening, 0);
    assert_eq!(statement.rows.len(), 2);
    assert_eq!(statement.rows[0].debit, 118_000);
    assert_eq!(statement.rows[1].credit, 50_000);
    assert_eq!(statement.closing, 68_000);
    assert_eq!(statement.rows[1].running, 68_000);
    assert!(statement.rows[1].particulars.contains("Bank"));
}

#[test]
fn ledger_statement_respects_the_date_window() {
    let f = fixture();
    bookself_core::voucher::sale(
        &f.conn,
        &f.company,
        &bookself_core::voucher::SaleInput {
            party: "Ram Traders",
            taxable: 10_000,
            gst_rate_bp: 0,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();
    bookself_core::voucher::sale(
        &f.conn,
        &f.company,
        &bookself_core::voucher::SaleInput {
            party: "Ram Traders",
            taxable: 20_000,
            gst_rate_bp: 0,
            date: Some(LATER),
            ..Default::default()
        },
    )
    .unwrap();

    let window =
        reports::ledger_statement(&f.conn, f.company.id, "Ram Traders", Some(LATER), None).unwrap();
    assert_eq!(window.opening, 10_000, "opening carries the earlier sale");
    assert_eq!(window.rows.len(), 1);
    assert_eq!(window.closing, 30_000);
}

#[test]
fn day_book_returns_vouchers_for_the_date() {
    let f = fixture();
    seed_demo(&f);
    let vouchers = reports::day_book(&f.conn, f.company.id, Some(FY_START)).unwrap();
    assert_eq!(
        vouchers.len(),
        7,
        "demo seeds all vouchers on the FY start date"
    );
}

#[test]
fn snapshot_figures_for_the_dashboard() {
    let f = fixture();
    seed_demo(&f);
    let snap = reports::snapshot(&f.conn, &f.company).unwrap();

    assert!(snap.trial_balance_ok);
    assert_eq!(snap.vouchers, 7);
    assert_eq!(snap.payables, 1_360_000); // 23,600 - 10,000 paid
    assert_eq!(snap.receivables, 2_130_000); // 41,300 - 20,000 received
    assert_eq!(snap.cash_and_bank, 50_200_000); // cash 4,42,000 + bank 60,000
                                                // A shop that has never settled a bill in another currency has no forex figure to show.
    assert_eq!(snap.exchange_difference, None);
}

#[test]
fn side_label_reports_dr_and_cr() {
    assert_eq!(reports::side_label(500), ("Dr", 500));
    assert_eq!(reports::side_label(-500), ("Cr", 500));
}

#[test]
fn period_columns_split_the_year_into_months_that_add_up() {
    let f = fixture();
    bookself_core::voucher::sale(
        &f.conn,
        &f.company,
        &bookself_core::voucher::SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .unwrap();
    bookself_core::voucher::sale(
        &f.conn,
        &f.company,
        &bookself_core::voucher::SaleInput {
            party: "Ram Traders",
            taxable: 50_000,
            gst_rate_bp: 1800,
            date: Some("2026-05-10"),
            ..Default::default()
        },
    )
    .unwrap();
    bookself_core::voucher::purchase(
        &f.conn,
        &f.company,
        &bookself_core::voucher::PurchaseInput {
            supplier: "Shyam Suppliers",
            taxable: 40_000,
            gst_rate_bp: 1800,
            date: Some("2026-04-15"),
            ..Default::default()
        },
    )
    .unwrap();

    let report = reports::period_columns(&f.conn, &f.company, None, None).unwrap();
    assert_eq!(report.periods.len(), 12);
    assert_eq!(report.periods[0].label, "2026-04");
    assert_eq!(report.periods[11].label, "2027-03");
    assert_eq!(report.period_start, FY_START);

    let sales = report
        .income
        .iter()
        .find(|row| row.name == "Sales A/c")
        .expect("a sales row");
    assert_eq!(sales.amounts[0], 100_000);
    assert_eq!(sales.amounts[1], 50_000);
    assert_eq!(sales.amounts[2], 0);
    assert_eq!(sales.total, 150_000);
    assert_eq!(report.total_income[0], 100_000);
    assert_eq!(report.total_income[1], 50_000);
    assert_eq!(report.grand_income, 150_000);
    assert_eq!(report.grand_expense, 40_000);
    assert_eq!(report.period_profit(0), 60_000);
    assert_eq!(report.profit(), 110_000);

    // The columns are the whole-period statement at a narrower width.
    let whole = reports::profit_and_loss(&f.conn, &f.company, None, None).unwrap();
    assert_eq!(report.grand_income, whole.total_income);
    assert_eq!(report.grand_expense, whole.total_expense);
}

#[test]
fn period_columns_refuse_a_decade_and_a_backwards_stretch() {
    let f = fixture();
    let decade = reports::period_columns(&f.conn, &f.company, Some(FY_START), Some("2036-03-31"));
    assert!(decade.is_err());
    let backwards =
        reports::period_columns(&f.conn, &f.company, Some("2026-05-01"), Some(FY_START));
    assert!(backwards.is_err());
}
