//! Cancellation is the only way to take back a wrong voucher — there is no delete.
//!
//! What must hold:
//! 1. The voucher row survives (audit trail) and records who-when-why.
//! 2. Every report ignores it, so the figures return to what they were before posting.
//! 3. Cancelling is one-way and one-shot; a second attempt is a plain error.
//! 4. A books file written before cancellation existed still opens (schema v2 -> v3).

mod common;

use bookself_core::models::VoucherType;
use bookself_core::voucher::{self, SaleInput, TransferInput, VoucherFilter};
use bookself_core::{db, reports, BookselfError};
use common::{fixture, seed_demo, Fixture, FY_START};

/// The first live voucher of a type — the fixture posts at most one of each.
fn first_voucher(f: &Fixture, kind: VoucherType) -> i64 {
    let filter = VoucherFilter {
        kind: Some(kind),
        ..Default::default()
    };
    voucher::list(&f.conn, f.company.id, &filter)
        .expect("list vouchers")
        .first()
        .expect("a voucher of that type")
        .id
}

fn sale_and_receipt(f: &Fixture) -> (i64, i64) {
    let sale = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            narration: "Goods sold on credit",
            ..Default::default()
        },
    )
    .expect("sale");
    let receipt = voucher::receipt(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Ram Traders",
            to: "Bank",
            amount: 50_000,
            date: Some(FY_START),
            narration: "Part payment received",
            ..Default::default()
        },
    )
    .expect("receipt");
    (sale.voucher.id, receipt.voucher.id)
}

#[test]
fn cancelling_a_sale_takes_its_amounts_out_of_the_trial_balance() {
    let f = fixture();
    let (sale, _) = sale_and_receipt(&f);

    let before = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");
    assert!(before.balanced());
    assert_eq!(before.total_debit, 118_000, "sale 1,000.00 + 18% GST");

    voucher::cancel(&f.conn, sale, "wrong party — re-entered as Shyam Traders").expect("cancel");

    let after = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");
    assert!(after.balanced(), "cancelling must not unbalance the books");
    // The receipt still stands (Dr Bank 500), so only the sale's 1,180.00 disappears.
    assert_eq!(
        after.total_debit, 50_000,
        "trial balance counts the live vouchers only"
    );
}

#[test]
fn cancelled_purchase_restores_profit_and_loss() {
    let f = fixture();
    seed_demo(&f);

    let pnl = reports::profit_and_loss(&f.conn, &f.company, None, None).expect("p&l");
    assert_eq!(pnl.total_income, 3_500_000);
    assert_eq!(pnl.total_expense, 2_800_000);
    assert_eq!(pnl.profit(), 700_000);

    let purchase = first_voucher(&f, VoucherType::Purchase);
    voucher::cancel(&f.conn, purchase, "duplicate bill from Shyam Supplies").expect("cancel");

    let pnl = reports::profit_and_loss(&f.conn, &f.company, None, None).expect("p&l");
    assert_eq!(pnl.total_income, 3_500_000, "income is untouched");
    assert_eq!(pnl.total_expense, 800_000, "only the 8,000 rent remains");
    assert_eq!(pnl.profit(), 2_700_000);
}

#[test]
fn cancelled_voucher_disappears_from_the_day_book() {
    let f = fixture();
    seed_demo(&f);

    let before = reports::day_book(&f.conn, f.company.id, Some(FY_START)).expect("day book");
    assert_eq!(
        before.len(),
        7,
        "demo seeds seven vouchers on the FY start date"
    );

    let sale = first_voucher(&f, VoucherType::Sale);
    voucher::cancel(&f.conn, sale, "entered twice").expect("cancel");

    let after = reports::day_book(&f.conn, f.company.id, Some(FY_START)).expect("day book");
    assert_eq!(after.len(), 6);
    assert!(
        after.iter().all(|v| v.id != sale),
        "the cancelled voucher is not part of the day's business"
    );
}

#[test]
fn cancelled_voucher_disappears_from_the_ledger_statement() {
    let f = fixture();
    let (sale, _) = sale_and_receipt(&f);

    let before =
        reports::ledger_statement(&f.conn, f.company.id, "Ram Traders", None, None).expect("stmt");
    assert_eq!(before.rows.len(), 2);
    assert_eq!(before.closing, 68_000, "1,180.00 less 500.00 received");

    voucher::cancel(&f.conn, sale, "wrong party").expect("cancel");

    let after =
        reports::ledger_statement(&f.conn, f.company.id, "Ram Traders", None, None).expect("stmt");
    assert_eq!(after.rows.len(), 1, "only the receipt is left");
    assert_eq!(after.rows[0].credit, 50_000);
    // The party now carries a credit balance: they paid against an invoice we voided.
    assert_eq!(after.closing, -50_000);
}

#[test]
fn cancelled_sale_takes_its_gst_out_of_the_summary() {
    let f = fixture();
    seed_demo(&f);

    let gst = reports::gst_summary(&f.conn, &f.company, None, None).expect("gst");
    assert_eq!(gst.total_output, 630_000);
    assert_eq!(gst.total_input, 360_000);
    assert_eq!(gst.net_payable(), 270_000);

    let sale = first_voucher(&f, VoucherType::Sale);
    voucher::cancel(&f.conn, sale, "customer cancelled the order").expect("cancel");

    let gst = reports::gst_summary(&f.conn, &f.company, None, None).expect("gst");
    assert_eq!(gst.total_output, 0, "no output tax on a voided sale");
    assert_eq!(gst.total_input, 360_000, "input credit is unaffected");
    assert_eq!(gst.net_payable(), -360_000, "credit carried forward");
}

#[test]
fn cancelled_sale_rolls_back_the_dashboard_snapshot() {
    let f = fixture();
    seed_demo(&f);

    let before = reports::snapshot(&f.conn, &f.company).expect("snapshot");
    assert_eq!(before.vouchers, 7);
    assert_eq!(before.receivables, 2_130_000);
    assert!(before.trial_balance_ok);

    let sale = first_voucher(&f, VoucherType::Sale);
    voucher::cancel(&f.conn, sale, "wrong party").expect("cancel");

    let after = reports::snapshot(&f.conn, &f.company).expect("snapshot");
    assert_eq!(after.vouchers, 6, "the dashboard counts live vouchers");
    // The 41,300.00 sale is voided but the 20,000.00 receipt stays, so the party
    // carries a 20,000.00 credit balance — exactly what the books should show.
    assert_eq!(after.receivables, -2_000_000);
    assert_eq!(
        after.cash_and_bank, 50_200_000,
        "cash and bank are untouched"
    );
    assert!(after.trial_balance_ok);
}

#[test]
fn cancelling_twice_is_an_error_and_keeps_the_first_reason() {
    let f = fixture();
    let (sale, _) = sale_and_receipt(&f);

    voucher::cancel(&f.conn, sale, "entered twice").expect("first cancel");

    let err = voucher::cancel(&f.conn, sale, "second thoughts that should not overwrite")
        .expect_err("a cancelled voucher cannot be cancelled again");
    assert!(matches!(err, BookselfError::Validation(_)), "{err}");
    assert!(err.to_string().contains("already cancelled"), "{err}");

    let cancelled = voucher::cancelled(&f.conn, f.company.id).expect("cancelled list");
    assert_eq!(cancelled.len(), 1);
    assert_eq!(
        cancelled[0].cancel_reason_text(),
        "entered twice",
        "the audit trail keeps the original reason"
    );
}

#[test]
fn a_blank_reason_is_rejected() {
    let f = fixture();
    let (sale, _) = sale_and_receipt(&f);

    for reason in ["", "   ", "\t\n"] {
        let err = voucher::cancel(&f.conn, sale, reason).expect_err("reason is mandatory");
        assert!(matches!(err, BookselfError::Validation(_)), "{err}");
        assert!(err.to_string().contains("reason"), "{err}");
    }

    let still_live = voucher::list(&f.conn, f.company.id, &VoucherFilter::default())
        .expect("list")
        .into_iter()
        .find(|v| v.id == sale)
        .expect("the voucher is still there");
    assert!(
        !still_live.is_cancelled(),
        "a rejected cancel changes nothing"
    );
}

#[test]
fn cancelling_an_unknown_voucher_is_not_found() {
    let f = fixture();
    let err = voucher::cancel(&f.conn, 9_999, "does not exist").expect_err("unknown id");
    assert!(matches!(err, BookselfError::NotFound(_)), "{err}");
}

#[test]
fn the_audit_trail_keeps_the_cancelled_voucher() {
    let f = fixture();
    seed_demo(&f);
    let sale = first_voucher(&f, VoucherType::Sale);

    voucher::cancel_at(
        &f.conn,
        sale,
        "  wrong party, re-entered as Shyam Traders  ",
        "2026-12-26T10:15:00Z",
    )
    .expect("cancel");

    let cancelled = voucher::cancelled(&f.conn, f.company.id).expect("cancelled list");
    assert_eq!(cancelled.len(), 1);
    let voided = &cancelled[0];
    assert_eq!(voided.id, sale);
    assert!(voided.is_cancelled());
    assert_eq!(voided.cancelled_at.as_deref(), Some("2026-12-26T10:15:00Z"));
    assert_eq!(
        voided.cancel_reason_text(),
        "wrong party, re-entered as Shyam Traders",
        "the reason is trimmed, never empty"
    );
    assert!(
        !voided.entries.is_empty(),
        "the entry lines stay for the audit trail"
    );
    assert_eq!(
        voided.total(),
        4_130_000,
        "the voided voucher still reads as it was"
    );

    assert_eq!(voucher::count(&f.conn, f.company.id).expect("count"), 6);
    assert_eq!(
        voucher::count_cancelled(&f.conn, f.company.id).expect("count cancelled"),
        1
    );
}

#[test]
fn cancelling_one_voucher_leaves_the_others_alone() {
    let f = fixture();
    seed_demo(&f);
    let purchase = first_voucher(&f, VoucherType::Purchase);
    let sale = first_voucher(&f, VoucherType::Sale);

    voucher::cancel(&f.conn, purchase, "duplicate bill").expect("cancel");

    let live = voucher::list(&f.conn, f.company.id, &VoucherFilter::default()).expect("list");
    assert_eq!(live.len(), 6);
    assert!(live.iter().any(|v| v.id == sale), "the sale is still live");
    assert!(live.iter().all(|v| v.id != purchase));

    let everything = voucher::list(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            include_cancelled: true,
            ..Default::default()
        },
    )
    .expect("list with cancelled");
    assert_eq!(everything.len(), 7, "include_cancelled shows the whole day");
    assert_eq!(
        everything.iter().filter(|v| v.is_cancelled()).count(),
        1,
        "exactly one voucher is marked"
    );

    let tb = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");
    assert!(tb.balanced());
}

#[test]
fn a_v2_books_file_gains_the_cancellation_columns() {
    // A file written by v0.2.x: the voucher table predates cancellation.
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("old-books.db");
    {
        let conn = rusqlite::Connection::open(&path).expect("open raw db");
        conn.execute_batch(
            "CREATE TABLE company (
                 id                INTEGER PRIMARY KEY,
                 name              TEXT    NOT NULL UNIQUE,
                 fiscal_year_start TEXT    NOT NULL,
                 base_currency     TEXT    NOT NULL DEFAULT 'INR',
                 gstin             TEXT,
                 state_code        TEXT,
                 created_at        TEXT    NOT NULL
             );
             CREATE TABLE voucher (
                 id           INTEGER PRIMARY KEY,
                 company_id   INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
                 voucher_type TEXT    NOT NULL,
                 number       TEXT    NOT NULL,
                 date         TEXT    NOT NULL,
                 narration    TEXT    NOT NULL DEFAULT '',
                 created_at   TEXT    NOT NULL,
                 UNIQUE (company_id, voucher_type, number)
             );
             INSERT INTO company (name, fiscal_year_start, created_at)
                 VALUES ('Old Books', '2026-04-01', '2026-04-01T09:00:00Z');
             INSERT INTO voucher (company_id, voucher_type, number, date, narration, created_at)
                 VALUES (1, 'journal', 'JV-1', '2026-04-01', 'kept', '2026-04-01T09:00:00Z');
             PRAGMA user_version = 2;",
        )
        .expect("write v2 schema");
    }

    let conn = db::init(&path).expect("v2 file must open");
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("user_version");
    // A v2 file is carried forward to whatever version is current, not just to
    // the one that added cancellation.
    assert_eq!(version, db::SCHEMA_VERSION);

    let mut stmt = conn
        .prepare("PRAGMA table_info(voucher)")
        .expect("table_info");
    let columns: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .expect("columns")
        .collect::<rusqlite::Result<Vec<_>>>()
        .expect("column names");
    assert!(columns.iter().any(|c| c == "cancelled_at"), "{columns:?}");
    assert!(columns.iter().any(|c| c == "cancel_reason"), "{columns:?}");

    // The old rows survive and read as live.
    let numbers: Vec<String> = conn
        .prepare("SELECT number FROM voucher")
        .expect("select")
        .query_map([], |row| row.get::<_, String>(0))
        .expect("rows")
        .collect::<rusqlite::Result<Vec<_>>>()
        .expect("numbers");
    assert_eq!(numbers, vec!["JV-1".to_string()]);

    // Re-opening must be a no-op, not a second ALTER TABLE.
    drop(stmt);
    db::init(&path).expect("second init is idempotent");
}
