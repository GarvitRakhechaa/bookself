//! Shared test fixture: a throwaway database with one company, plus a small
//! dataset whose expected totals the report tests assert against.

#![allow(dead_code)]

use bookself_core::models::Company;
use bookself_core::voucher::{self, JournalInput, PurchaseInput, SaleInput, TransferInput};
use bookself_core::{company, db, money, CompanyOptions};
use rusqlite::Connection;
use tempfile::TempDir;

pub const FY_START: &str = "2026-04-01";
pub const LATER: &str = "2026-12-15";

pub struct Fixture {
    pub dir: TempDir,
    pub conn: Connection,
    pub company: Company,
}

/// Fresh database + company ("Test Traders", Rajasthan, state code 08).
pub fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let conn = db::init(&dir.path().join("test.db")).expect("init db");
    let company = company::create(
        &conn,
        "Test Traders",
        &CompanyOptions {
            fiscal_year_start: Some(FY_START.to_string()),
            gstin: Some("08ABCDE1234F1Z5".to_string()),
            state_code: Some("08".to_string()),
        },
    )
    .expect("create company");

    Fixture { dir, conn, company }
}

/// A company whose state code is unset, for the warning paths.
pub fn fixture_without_state() -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let conn = db::init(&dir.path().join("test.db")).expect("init db");
    let company = company::create(
        &conn,
        "No State Co",
        &CompanyOptions {
            fiscal_year_start: Some(FY_START.to_string()),
            ..Default::default()
        },
    )
    .expect("create company");
    Fixture { dir, conn, company }
}

/// Seven vouchers covering capital, purchase, sale, receipt, payment, contra, rent.
///
/// Expected figures asserted in `reports.rs`:
/// income 35,000 · expense 28,000 · profit 7,000 · GST out 6,300 · GST in 3,600.
pub fn seed_demo(f: &Fixture) {
    let conn = &f.conn;
    let company = &f.company;

    voucher::journal(
        conn,
        company,
        &JournalInput {
            debit: "Cash",
            credit: "Capital",
            amount: money::parse_amount("500000").unwrap(),
            date: Some(FY_START),
            narration: "Opening capital introduced",
            number: None,
        },
    )
    .expect("capital journal");

    bookself_core::ledger::create(
        conn,
        company.id,
        &bookself_core::ledger::NewLedger::new("Rent", "Indirect Expenses"),
    )
    .expect("rent ledger");
    bookself_core::ledger::create(
        conn,
        company.id,
        &{
            let mut l = bookself_core::ledger::NewLedger::new("Ram Traders", "Sundry Debtors");
            l.state_code = Some("08");
            l
        },
    )
    .expect("debtor ledger");
    bookself_core::ledger::create(
        conn,
        company.id,
        &{
            let mut l = bookself_core::ledger::NewLedger::new("Shyam Supplies", "Sundry Creditors");
            l.state_code = Some("08");
            l
        },
    )
    .expect("creditor ledger");

    voucher::purchase(
        conn,
        company,
        &PurchaseInput {
            supplier: "Shyam Supplies",
            taxable: money::parse_amount("20000").unwrap(),
            gst_rate_bp: 1800,
            date: Some(FY_START),
            narration: "Goods purchased on credit",
            ..Default::default()
        },
    )
    .expect("purchase");

    voucher::sale(
        conn,
        company,
        &SaleInput {
            party: "Ram Traders",
            taxable: money::parse_amount("35000").unwrap(),
            gst_rate_bp: 1800,
            date: Some(FY_START),
            narration: "Goods sold on credit",
            ..Default::default()
        },
    )
    .expect("sale");

    voucher::receipt(
        conn,
        company,
        &TransferInput {
            from: "Ram Traders",
            to: "Bank",
            amount: money::parse_amount("20000").unwrap(),
            date: Some(FY_START),
            narration: "Part payment received",
            number: None,
        },
    )
    .expect("receipt");

    voucher::payment(
        conn,
        company,
        &TransferInput {
            from: "Bank",
            to: "Shyam Supplies",
            amount: money::parse_amount("10000").unwrap(),
            date: Some(FY_START),
            narration: "Part payment to supplier",
            number: None,
        },
    )
    .expect("payment");

    voucher::contra(
        conn,
        company,
        &TransferInput {
            from: "Cash",
            to: "Bank",
            amount: money::parse_amount("50000").unwrap(),
            date: Some(FY_START),
            narration: "Cash deposited into bank",
            number: None,
        },
    )
    .expect("contra");

    voucher::journal(
        conn,
        company,
        &JournalInput {
            debit: "Rent",
            credit: "Bank",
            amount: money::parse_amount("8000").unwrap(),
            date: Some(FY_START),
            narration: "Office rent",
            number: None,
        },
    )
    .expect("rent journal");
}
