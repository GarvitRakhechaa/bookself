//! `bookself-preview` — the books in a terminal, before the window exists.
//!
//! Run it and it will create a throwaway set of demo books under the OS temp folder,
//! post the same week of vouchers the engine tests use, print the trial balance, the
//! P&L and the GST summary, and leave two CSV files next to the database.
//!
//! It never touches your real books: the file lives in `%TEMP%\bookself-preview`
//! unless `BOOKSELF_PREVIEW_DIR` says otherwise. Delete that folder for a clean slate.
//!
//! ```text
//! cargo run -p bookself-app
//! ```

use bookself_app::i18n::{Key, Lang};
use bookself_app::preview;
use bookself_core::export::Report;
use bookself_core::voucher::{self, JournalInput, PurchaseInput, SaleInput, TransferInput};
use bookself_core::{company, db, ledger, money, reports, CompanyOptions};
use std::error::Error;
use std::path::PathBuf;

const DEMO_COMPANY: &str = "Demo Traders";
const FY_START: &str = "2026-04-01";

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let lang = Lang::default();
    let dir = preview_dir();
    std::fs::create_dir_all(&dir)?;
    let db_path = dir.join("books.db");
    let conn = db::init(&db_path)?;

    let known = company::list(&conn)?
        .into_iter()
        .find(|candidate| candidate.name == DEMO_COMPANY);
    let company = match known {
        Some(company) => company,
        None => company::create(
            &conn,
            DEMO_COMPANY,
            &CompanyOptions {
                fiscal_year_start: Some(FY_START.to_string()),
                state_code: Some("08".to_string()),
                ..Default::default()
            },
        )?,
    };

    let first_run = voucher::count(&conn, company.id)? == 0;
    if first_run {
        // The figures the engine tests assert against, so the output can be checked
        // by hand: income 35,000, expense 28,000, GST out 6,300, GST in 3,600.
        for (name, group) in [
            ("Ram Traders", "Sundry Debtors"),
            ("Shyam Supplies", "Sundry Creditors"),
            ("Rent", "Indirect Expenses"),
        ] {
            // A half-seeded file should still open, so "already exists" is not fatal.
            let _ = ledger::create(&conn, company.id, &ledger::NewLedger::new(name, group));
        }

        voucher::journal(
            &conn,
            &company,
            &JournalInput {
                debit: "Cash",
                credit: "Capital",
                amount: money::parse_amount("500000")?,
                date: Some(FY_START),
                narration: "Opening capital introduced",
                number: None,
            },
        )?;

        voucher::purchase(
            &conn,
            &company,
            &PurchaseInput {
                supplier: "Shyam Supplies",
                taxable: money::parse_amount("20000")?,
                gst_rate_bp: 1800,
                date: Some(FY_START),
                narration: "Goods purchased on credit",
                ..Default::default()
            },
        )?;

        voucher::sale(
            &conn,
            &company,
            &SaleInput {
                party: "Ram Traders",
                taxable: money::parse_amount("35000")?,
                gst_rate_bp: 1800,
                date: Some(FY_START),
                narration: "Goods sold on credit",
                ..Default::default()
            },
        )?;

        voucher::receipt(
            &conn,
            &company,
            &TransferInput {
                from: "Ram Traders",
                to: "Bank",
                amount: money::parse_amount("20000")?,
                date: Some(FY_START),
                narration: "Part payment received",
                number: None,
            },
        )?;

        voucher::payment(
            &conn,
            &company,
            &TransferInput {
                from: "Bank",
                to: "Shyam Supplies",
                amount: money::parse_amount("10000")?,
                date: Some(FY_START),
                narration: "Part payment to supplier",
                number: None,
            },
        )?;

        voucher::journal(
            &conn,
            &company,
            &JournalInput {
                debit: "Rent",
                credit: "Bank",
                amount: money::parse_amount("8000")?,
                date: Some(FY_START),
                narration: "Shop rent for the month",
                number: None,
            },
        )?;
    }

    let trial_balance = reports::trial_balance(&conn, company.id, None)?;
    let profit_and_loss = reports::profit_and_loss(&conn, &company, None, None)?;
    let gst_summary = reports::gst_summary(&conn, &company, None, None)?;

    println!(
        "{}",
        preview::heading(lang.t(Key::PreviewHeading), &company.name)
    );
    println!("{} {}", lang.t(Key::BooksFile), db_path.display());
    println!(
        "{}",
        if first_run {
            lang.t(Key::FirstRun)
        } else {
            lang.t(Key::Reopened)
        }
    );
    println!("{}", lang.t(Key::AmountInInr));
    println!();

    println!(
        "{}",
        preview::heading(lang.report("trial_balance"), &company.name)
    );
    println!("{}", preview::trial_balance(lang, &trial_balance));
    println!();

    println!(
        "{}",
        preview::heading(lang.report("profit_and_loss"), &company.name)
    );
    println!("{}", preview::profit_and_loss(lang, &profit_and_loss));
    println!();

    println!(
        "{}",
        preview::heading(lang.report("gst_summary"), &company.name)
    );
    println!("{}", preview::gst_summary(lang, &gst_summary));
    println!();

    let trial_balance_csv = dir.join("trial_balance.csv");
    std::fs::write(
        &trial_balance_csv,
        Report::TrialBalance(trial_balance).to_csv(),
    )?;
    println!(
        "{} {}",
        lang.t(Key::CsvWritten),
        trial_balance_csv.display()
    );

    let profit_and_loss_csv = dir.join("profit_and_loss.csv");
    std::fs::write(
        &profit_and_loss_csv,
        Report::ProfitAndLoss(profit_and_loss).to_csv(),
    )?;
    println!(
        "{} {}",
        lang.t(Key::CsvWritten),
        profit_and_loss_csv.display()
    );

    Ok(())
}

/// Where the throwaway books live. A real install uses `appdirs::data_dir()`; the
/// preview keeps its file in temp so it can never be mistaken for real books.
fn preview_dir() -> PathBuf {
    match std::env::var_os("BOOKSELF_PREVIEW_DIR") {
        Some(value) => PathBuf::from(value),
        None => std::env::temp_dir().join("bookself-preview"),
    }
}
