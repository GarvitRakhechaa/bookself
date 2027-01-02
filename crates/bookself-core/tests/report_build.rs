//! One request, one report: the seam both the window and the terminal use.
//!
//! The rule this file protects: a report built from a request must be the same report
//! the individual `reports::` function produces, with the dates landing where the
//! caller asked for them.

mod common;

use bookself_core::models::VoucherType;
use bookself_core::voucher::{self, SaleInput};
use bookself_core::{export, reports};
use common::{fixture, Fixture, FY_START, LATER};

fn sale(f: &Fixture, party: &str, taxable: i64, date: &str) {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party,
            taxable,
            gst_rate_bp: 1800,
            date: Some(date),
            narration: "report",
            ..Default::default()
        },
    )
    .expect("sale");
}

fn build(f: &Fixture, request: &export::ReportRequest<'_>) -> export::Report {
    export::build(&f.conn, &f.company, request).expect("report")
}

/// One item, so the item ledger has something to be about.
fn an_item(f: &Fixture, name: &str) {
    bookself_core::items::create(
        &f.conn,
        f.company.id,
        &bookself_core::items::NewItem::new(name),
    )
    .expect("item");
}

#[test]
fn every_kind_has_a_name_and_parses_back() {
    for kind in export::ReportKind::ALL {
        let name = kind.name();
        assert_eq!(name, name.trim(), "{name:?} has padding");
        assert_eq!(
            export::ReportKind::parse(name),
            Some(kind),
            "{name:?} does not parse back"
        );
    }
    assert_eq!(
        export::ReportKind::parse("  GST_SUMMARY "),
        Some(export::ReportKind::GstSummary)
    );
    assert_eq!(export::ReportKind::parse("no_such_report"), None);
    assert_eq!(
        export::ReportKind::default(),
        export::ReportKind::TrialBalance
    );
}

#[test]
fn a_request_builds_the_report_it_names() {
    let f = fixture();
    common::seed_demo(&f);
    an_item(&f, "Rice");

    for kind in export::ReportKind::ALL {
        let request = export::ReportRequest {
            kind,
            ledger: Some("Cash"),
            item: Some("Rice"),
            group: Some("Sundry Debtors"),
            portal_json: (kind == export::ReportKind::GstReconciliation)
                .then_some(r#"{"gstin": "08ABCDE1234F1Z5", "fp": "042026", "b2b": []}"#),
            ..Default::default()
        };
        let report = build(&f, &request);

        assert_eq!(
            report.kind(),
            kind.name(),
            "{kind:?} built the wrong report"
        );
        assert!(!report.to_csv().is_empty(), "{kind:?} produced no CSV");
        assert!(
            report.to_json().expect("json").contains(kind.name()),
            "{kind:?} lost its kind in the JSON envelope"
        );
    }
}

#[test]
fn the_ledger_statement_needs_a_ledger() {
    let f = fixture();
    common::seed_demo(&f);

    let blank = export::build(
        &f.conn,
        &f.company,
        &export::ReportRequest {
            kind: export::ReportKind::LedgerStatement,
            ledger: None,
            ..Default::default()
        },
    )
    .expect_err("no ledger");
    assert!(
        matches!(blank, bookself_core::BookselfError::Validation(_)),
        "{blank}"
    );

    let spaces = export::build(
        &f.conn,
        &f.company,
        &export::ReportRequest {
            kind: export::ReportKind::LedgerStatement,
            ledger: Some("   "),
            ..Default::default()
        },
    )
    .expect_err("blank ledger");
    assert!(
        matches!(spaces, bookself_core::BookselfError::Validation(_)),
        "{spaces}"
    );
}

#[test]
fn the_dates_reach_the_report() {
    let f = fixture();
    sale(&f, "Ram Traders", 100_000, LATER);

    let pnl = build(
        &f,
        &export::ReportRequest {
            kind: export::ReportKind::ProfitAndLoss,
            date_from: Some(FY_START),
            date_to: Some(LATER),
            ..Default::default()
        },
    );
    let export::Report::ProfitAndLoss(pnl) = pnl else {
        panic!("not a profit and loss report");
    };
    assert_eq!(pnl.period_start, FY_START);
    assert_eq!(pnl.period_end, LATER);

    // The trial balance reads `to` as "as of", and `from` is not its business.
    let trial = build(
        &f,
        &export::ReportRequest {
            kind: export::ReportKind::TrialBalance,
            date_from: Some(LATER),
            date_to: Some(FY_START),
            ..Default::default()
        },
    );
    let export::Report::TrialBalance(trial) = trial else {
        panic!("not a trial balance");
    };
    assert!(trial.balanced());
    assert_eq!(
        trial.total_debit, 0,
        "an as-of date before the sale leaves the books empty"
    );
}

#[test]
fn the_day_book_builds_for_the_given_day() {
    let f = fixture();
    sale(&f, "Ram Traders", 100_000, FY_START);
    sale(&f, "Ram Traders", 50_000, LATER);

    let report = build(
        &f,
        &export::ReportRequest {
            kind: export::ReportKind::DayBook,
            date_from: Some(LATER),
            ..Default::default()
        },
    );
    let export::Report::DayBook(vouchers) = report else {
        panic!("not a day book");
    };
    assert_eq!(vouchers.len(), 1);
    assert_eq!(vouchers[0].voucher_type, VoucherType::Sale);
    assert_eq!(vouchers[0].date, LATER);
    assert_eq!(vouchers[0].total(), 59_000);
}

#[test]
fn a_file_name_carries_the_kind_and_the_date() {
    let f = fixture();
    let report = build(&f, &export::ReportRequest::default());
    assert_eq!(
        report.file_name("2026-12-26", "csv"),
        "trial_balance-2026-12-26.csv"
    );
    assert_eq!(
        report.file_name(" 2026-12-26 ", "json"),
        "trial_balance-2026-12-26.json"
    );
}

#[test]
fn a_built_report_matches_the_direct_call() {
    let f = fixture();
    common::seed_demo(&f);

    let direct = reports::trial_balance(&f.conn, f.company.id, None).expect("direct");
    let built = build(
        &f,
        &export::ReportRequest {
            kind: export::ReportKind::TrialBalance,
            ..Default::default()
        },
    );
    let export::Report::TrialBalance(built) = built else {
        panic!("not a trial balance");
    };

    assert_eq!(built.total_debit, direct.total_debit);
    assert_eq!(built.total_credit, direct.total_credit);
    assert_eq!(
        built.rows.len(),
        direct.rows.len(),
        "same ledgers, same order"
    );
}

#[test]
fn an_empty_company_reports_the_engine_rule() {
    let f = fixture();

    // Empty books are a normal state: the day after a company is created, every screen
    // still has to draw. The one documented exception is the GST summary, which the
    // engine refuses rather than report a meaningless zero.
    // An item is a master, not a voucher: the shop has something to sell before it has
    // sold anything, so the item ledger answers with an empty statement.
    an_item(&f, "Rice");
    for kind in export::ReportKind::ALL {
        let request = export::ReportRequest {
            kind,
            ledger: Some("Cash"),
            item: Some("Rice"),
            group: Some("Sundry Debtors"),
            portal_json: (kind == export::ReportKind::GstReconciliation)
                .then_some(r#"{"gstin": "08ABCDE1234F1Z5", "fp": "042026", "b2b": []}"#),
            ..Default::default()
        };
        match export::build(&f.conn, &f.company, &request) {
            Ok(report) => assert!(!report.to_csv().is_empty(), "{kind:?} produced no CSV"),
            Err(error) => assert_eq!(
                kind,
                export::ReportKind::GstSummary,
                "{kind:?} failed on empty books: {error}"
            ),
        }
    }
}

#[test]
fn the_item_ledger_needs_an_item() {
    let f = fixture();
    an_item(&f, "Rice");

    let blank = export::build(
        &f.conn,
        &f.company,
        &export::ReportRequest {
            kind: export::ReportKind::ItemLedger,
            ..Default::default()
        },
    )
    .expect_err("no item");
    assert!(
        matches!(blank, bookself_core::BookselfError::Validation(_)),
        "{blank}"
    );

    let spaces = export::build(
        &f.conn,
        &f.company,
        &export::ReportRequest {
            kind: export::ReportKind::ItemLedger,
            item: Some("   "),
            ..Default::default()
        },
    )
    .expect_err("blank item");
    assert!(
        matches!(spaces, bookself_core::BookselfError::Validation(_)),
        "{spaces}"
    );
}

#[test]
fn the_stock_reports_export_like_the_others() {
    let f = fixture();
    common::seed_demo(&f);
    an_item(&f, "Rice");

    let summary = build(
        &f,
        &export::ReportRequest {
            kind: export::ReportKind::StockSummary,
            ..Default::default()
        },
    );
    assert_eq!(summary.kind(), "stock_summary");
    assert!(summary
        .to_csv()
        .starts_with("Item,Unit,HSN,GST %,Opening,In,Out,Closing,Reorder,Rate,Value\r\n"));
    assert!(summary.to_csv().contains("\r\nTotal,"));
    assert!(summary
        .to_json()
        .expect("json")
        .contains("\"kind\": \"stock_summary\""));

    let ledger = build(
        &f,
        &export::ReportRequest {
            kind: export::ReportKind::ItemLedger,
            item: Some("Rice"),
            ..Default::default()
        },
    );
    assert_eq!(ledger.kind(), "item_ledger");
    assert!(ledger.to_csv().starts_with("Date,Voucher,Type,Narration"));
    assert!(ledger
        .to_json()
        .expect("json")
        .contains("\"kind\": \"item_ledger\""));
    assert_eq!(
        ledger.file_name("2026-12-26", "csv"),
        "item_ledger-2026-12-26.csv"
    );
}
