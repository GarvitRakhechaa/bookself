//! Export is a contract: a spreadsheet must read the numbers as numbers, and a
//! machine must be able to read the JSON back without guessing.
//!
//! What must hold:
//! 1. CSV has one header row, one row per line of the report, RFC 4180 quoting.
//! 2. CSV amounts are plain decimals — no `₹`, no `1,23,456.78` grouping.
//! 3. JSON carries the exact integer paise and never loses a row.
//! 4. The JSON envelope names the report, so a consumer knows what it has.

mod common;

use bookself_core::export::Report;
use bookself_core::money;
use bookself_core::reports;
use bookself_core::voucher::{self, JournalInput};
use common::{fixture, seed_demo, FY_START};

#[test]
fn format_plain_has_no_symbol_and_no_grouping() {
    assert_eq!(money::format_plain(0), "0.00");
    assert_eq!(money::format_plain(5), "0.05");
    assert_eq!(money::format_plain(-5), "-0.05");
    assert_eq!(money::format_plain(118_000), "1180.00");
    assert_eq!(money::format_plain(123_456_789), "1234567.89");
}

#[test]
fn trial_balance_csv_has_a_header_and_a_total_row() {
    let f = fixture();
    seed_demo(&f);
    let tb = reports::trial_balance(&f.conn, f.company.id, None).expect("tb");
    let rows = tb.rows.len();
    let csv = Report::TrialBalance(tb).to_csv();

    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "Ledger,Group,Nature,Debit,Credit");
    assert_eq!(lines.len(), rows + 2, "header + one row per ledger + total");
    assert!(lines.last().expect("total row").starts_with("Total,,"));
    assert!(csv.contains("Sales A/c,Sales Accounts,income,0.00,35000.00"));
}

#[test]
fn csv_amounts_stay_plain_decimals() {
    let f = fixture();
    seed_demo(&f);
    let tb = reports::trial_balance(&f.conn, f.company.id, None).expect("tb");
    let csv = Report::TrialBalance(tb).to_csv();

    assert!(csv.contains("35000.00"));
    assert!(!csv.contains('₹'), "no currency symbol in CSV");
    assert!(
        !csv.contains("35,000.00"),
        "no Indian digit grouping in CSV"
    );
}

#[test]
fn day_book_csv_has_one_row_per_entry_line() {
    let f = fixture();
    seed_demo(&f);
    let day = reports::day_book(&f.conn, f.company.id, Some(FY_START)).expect("day book");
    let entry_lines: usize = day.iter().map(|v| v.entries.len()).sum();
    let vouchers = day.len();

    let csv = Report::DayBook(day).to_csv();
    let lines: Vec<&str> = csv.lines().collect();

    assert_eq!(
        lines[0],
        "Date,Voucher,Type,Ledger,Debit,Credit,Narration,Currency"
    );
    assert_eq!(lines.len(), entry_lines + 1, "header + every entry line");
    assert!(entry_lines > vouchers, "the demo has multi-line vouchers");

    // Each line carries exactly one side.
    for line in &lines[1..] {
        let cells: Vec<&str> = line.split(',').collect();
        assert!(
            cells[4].is_empty() != cells[5].is_empty(),
            "exactly one of debit/credit is filled: {line}"
        );
    }
}

#[test]
fn csv_quotes_fields_that_need_it() {
    let f = fixture();
    seed_demo(&f);
    voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Rent",
            credit: "Bank",
            amount: 100_000,
            date: Some(FY_START),
            narration: "goods, \"special\" offer",
            number: None,
        },
    )
    .expect("journal");

    let day = reports::day_book(&f.conn, f.company.id, Some(FY_START)).expect("day book");
    let csv = Report::DayBook(day).to_csv();

    assert!(
        csv.contains("\"goods, \"\"special\"\" offer\""),
        "commas and quotes are escaped the RFC 4180 way"
    );
}

#[test]
fn json_envelope_names_the_report_and_keeps_paise() {
    let f = fixture();
    seed_demo(&f);
    let tb = reports::trial_balance(&f.conn, f.company.id, None).expect("tb");
    let expected_debit = tb.total_debit;
    let expected_rows = tb.rows.len();

    let json = Report::TrialBalance(tb).to_json().expect("json");
    let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");

    assert_eq!(value["kind"], "trial_balance");
    assert_eq!(
        value["data"]["total_debit"].as_i64(),
        Some(expected_debit),
        "amounts stay integer paise, not floats"
    );
    assert_eq!(
        value["data"]["rows"].as_array().expect("rows").len(),
        expected_rows
    );
}

#[test]
fn json_day_book_round_trips_the_vouchers() {
    let f = fixture();
    seed_demo(&f);
    let day = reports::day_book(&f.conn, f.company.id, Some(FY_START)).expect("day book");
    let count = day.len();

    let json = Report::DayBook(day).to_json().expect("json");
    let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");

    assert_eq!(value["kind"], "day_book");
    let vouchers = value["data"].as_array().expect("array of vouchers");
    assert_eq!(vouchers.len(), count);
    assert!(
        vouchers[0]["cancelled_at"].is_null(),
        "a live voucher exports a null cancellation timestamp"
    );
    assert!(vouchers[0]["entries"].is_array());
}

#[test]
fn gst_summary_csv_states_the_net_payable() {
    let f = fixture();
    seed_demo(&f);
    let gst = reports::gst_summary(&f.conn, &f.company, None, None).expect("gst");
    let csv = Report::GstSummary(gst).to_csv();

    assert_eq!(csv.lines().next(), Some("Section,Ledger,Group,Amount"));
    assert!(csv.contains("Total output,,,6300.00"));
    assert!(csv.contains("Total input,,,3600.00"));
    assert!(csv.contains("Net payable,,,2700.00"));
}

#[test]
fn balance_sheet_csv_totals_match_the_report() {
    let f = fixture();
    seed_demo(&f);
    let sheet = reports::balance_sheet(&f.conn, &f.company, Some(FY_START)).expect("bs");
    let assets = money::format_plain(sheet.total_assets);
    let liabilities = money::format_plain(sheet.total_liabilities);
    let profit = money::format_plain(sheet.profit);
    assert!(
        sheet.balanced(),
        "the fixture must produce a balancing sheet"
    );

    let csv = Report::BalanceSheet(sheet).to_csv();
    assert!(csv.contains(&format!("Total assets,,,{assets}")));
    assert!(csv.contains(&format!("Total liabilities,,,{liabilities}")));
    assert!(csv.contains(&format!("Profit for the period,,,{profit}")));
}

#[test]
fn ledger_statement_csv_frames_the_opening_and_closing_balance() {
    let f = fixture();
    seed_demo(&f);
    let statement =
        reports::ledger_statement(&f.conn, f.company.id, "Ram Traders", None, None).expect("stmt");
    let opening = money::format_plain(statement.opening);
    let closing = money::format_plain(statement.closing);
    let rows = statement.rows.len();

    let csv = Report::LedgerStatement(statement).to_csv();
    let lines: Vec<&str> = csv.lines().collect();

    assert_eq!(
        lines[0],
        "Date,Voucher,Particulars,Debit,Credit,Balance,Currency"
    );
    assert_eq!(lines.len(), rows + 3, "header, opening, rows, closing");
    assert!(lines[1].contains("Opening balance"));
    assert!(lines[1].contains(&opening));
    assert!(lines.last().expect("closing").contains(&closing));
    assert!(lines.last().expect("closing").contains("Closing balance"));
    // Every row carries the currency column, and a rupee voucher leaves it empty.
    for line in &lines[2..lines.len() - 1] {
        assert!(
            line.ends_with(','),
            "a rupee row ends in an empty cell: {line}"
        );
    }
}

#[test]
fn every_report_kind_has_a_stable_name() {
    let f = fixture();
    seed_demo(&f);
    let day = reports::day_book(&f.conn, f.company.id, Some(FY_START)).expect("day book");
    let tb = reports::trial_balance(&f.conn, f.company.id, None).expect("tb");
    let pnl = reports::profit_and_loss(&f.conn, &f.company, None, None).expect("pnl");
    let gst = reports::gst_summary(&f.conn, &f.company, None, None).expect("gst");
    let sheet = reports::balance_sheet(&f.conn, &f.company, Some(FY_START)).expect("bs");
    let statement =
        reports::ledger_statement(&f.conn, f.company.id, "Ram Traders", None, None).expect("stmt");

    assert_eq!(Report::TrialBalance(tb).kind(), "trial_balance");
    assert_eq!(Report::DayBook(day).kind(), "day_book");
    assert_eq!(Report::ProfitAndLoss(pnl).kind(), "profit_and_loss");
    assert_eq!(Report::GstSummary(gst).kind(), "gst_summary");
    assert_eq!(Report::BalanceSheet(sheet).kind(), "balance_sheet");
    assert_eq!(
        Report::LedgerStatement(statement).kind(),
        "ledger_statement"
    );
}
