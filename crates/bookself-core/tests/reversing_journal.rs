//! The reversing journal: an entry and its own opposite, dated the day it is taken back.
//!
//! What must hold:
//! 1. A reversing journal writes **two** live vouchers -- the entry, and its own opposite -- and
//!    the reversal names the entry it takes back, so the pair is a link and not a sentence.
//! 2. The reversal is dated the day it was asked for, and the books read it there: the figures
//!    move on the entry's day and are back where they started on the reversal's.
//! 3. Its number comes from its **own series** (`RJ-`), so a reversal and a journal never eat
//!    each other's numbers.
//! 4. The two-legs rule is untouched: two different ledgers, an amount above zero, both sides
//!    equal -- and a refusal writes nothing at all.
//! 5. A reversal needs a date and a reason; the date cannot be before the entry, and it has to
//!    sit inside the financial year like any other voucher.
//! 6. A reversed entry cannot be cancelled on its own: the pair is the record. Cancel the
//!    reversal first and the entry stands again.
//! 7. A books file from before this column opens, gains it, and reads its old vouchers as
//!    "not a reversal".

mod common;

use bookself_core::db;
use bookself_core::models::Side;
use bookself_core::reports::{self, TrialBalance};
use bookself_core::voucher::{self, JournalInput, ReversingInput};
use bookself_core::{company, models::VoucherType, CompanyOptions};
use common::{fixture, Fixture, FY_START, LATER};

/// One reversing journal on the default chart: cash in, capital out, taken back on `on`.
fn reversing(f: &Fixture, amount: i64, day: &str, on: &str, reason: &str) -> voucher::Reversed {
    voucher::reversing_journal(
        &f.conn,
        &f.company,
        &ReversingInput {
            debit: "Cash",
            credit: "Capital",
            amount,
            date: Some(day),
            narration: "Capital brought in",
            reversal_date: on,
            reason,
            number: None,
        },
    )
    .expect("reversing journal")
}

/// How many vouchers the books hold, cancelled ones included.
fn count(f: &Fixture) -> i64 {
    f.conn
        .query_row("SELECT COUNT(*) FROM voucher", [], |row| row.get(0))
        .expect("count")
}

/// One ledger's signed net out of a trial balance: positive is a debit.
fn net(trial: &TrialBalance, name: &str) -> i64 {
    trial
        .rows
        .iter()
        .find(|row| row.name == name)
        .map(|row| row.net())
        .unwrap_or(0)
}

#[test]
fn a_reversing_journal_posts_the_entry_and_its_own_opposite() {
    let f = fixture();
    let reversed = reversing(&f, 100_000, FY_START, LATER, "posted in the wrong books");

    // Two vouchers, both live, one day apart as asked.
    assert_eq!(reversed.original.date, FY_START);
    assert_eq!(reversed.reversal.date, LATER);
    assert!(!reversed.original.is_cancelled());
    assert!(!reversed.reversal.is_cancelled());
    assert_eq!(reversed.original.total(), 100_000);
    assert_eq!(reversed.reversal.total(), 100_000);

    // The pair points one way: the reversal knows the entry, the entry does not hold a list.
    assert_eq!(reversed.original.number, "JRN-0001");
    assert_eq!(reversed.reversal.number, "RJ-0001");
    assert_eq!(reversed.reversal.reversal_of, Some(reversed.original.id));
    assert!(reversed.original.reversal_of.is_none());
    assert!(reversed.reversal.is_reversal());
    assert!(!reversed.original.is_reversal());
    assert_eq!(
        reversed.reversal.narration,
        "Reversal of JRN-0001: posted in the wrong books"
    );

    // And the legs are the entry's, the other way round.
    let original: Vec<(String, Side)> = reversed
        .original
        .entries
        .iter()
        .map(|entry| (entry.ledger_name.clone(), entry.side))
        .collect();
    let back: Vec<(String, Side)> = reversed
        .reversal
        .entries
        .iter()
        .map(|entry| (entry.ledger_name.clone(), entry.side))
        .collect();
    assert_eq!(
        original,
        vec![
            ("Cash".to_string(), Side::Debit),
            ("Capital".to_string(), Side::Credit)
        ]
    );
    assert_eq!(
        back,
        vec![
            ("Capital".to_string(), Side::Debit),
            ("Cash".to_string(), Side::Credit)
        ]
    );

    // Asking the books from the other end finds the same pair.
    let found = voucher::reversed_by(&f.conn, reversed.original.id)
        .expect("look up")
        .expect("a reversal");
    assert_eq!(found.id, reversed.reversal.id);
    assert!(
        voucher::reversed_by(&f.conn, reversed.reversal.id)
            .expect("look up")
            .is_none(),
        "a reversal is not itself reversed"
    );
    assert!(reversed.notes.len() >= 2, "{:?}", reversed.notes);
}

#[test]
fn the_reversal_has_its_own_number_series() {
    let f = fixture();
    let first = reversing(&f, 100_000, FY_START, LATER, "first mistake");
    let second = reversing(&f, 50_000, FY_START, LATER, "second mistake");

    assert_eq!(first.original.number, "JRN-0001");
    assert_eq!(first.reversal.number, "RJ-0001");
    assert_eq!(second.original.number, "JRN-0002");
    assert_eq!(second.reversal.number, "RJ-0002");

    // A plain journal posted between them carries on the journal series, untouched.
    let plain = voucher::journal(
        &f.conn,
        &f.company,
        &JournalInput {
            debit: "Cash",
            credit: "Capital",
            amount: 25_000,
            date: Some(FY_START),
            narration: "An ordinary entry",
            number: None,
        },
    )
    .expect("journal");
    assert_eq!(
        plain.voucher.number, "JRN-0003",
        "a reversal must not eat a journal's number"
    );
}

#[test]
fn the_books_are_back_where_they_started_on_the_reversal_date() {
    let f = fixture();
    reversing(&f, 100_000, FY_START, LATER, "wrong books");

    // On the entry's day the money has moved.
    let moved =
        reports::trial_balance(&f.conn, f.company.id, Some(FY_START)).expect("trial balance");
    assert_eq!(net(&moved, "Cash"), 100_000);
    assert_eq!(net(&moved, "Capital"), -100_000);
    assert!(moved.balanced());

    // On the reversal's day both entries are in the books, so nothing has moved at all.
    let back = reports::trial_balance(&f.conn, f.company.id, Some(LATER)).expect("trial balance");
    assert_eq!(net(&back, "Cash"), 0, "the reversal put the cash back");
    assert_eq!(net(&back, "Capital"), 0);
    assert!(back.balanced());

    // The ledger statement tells the same story in two lines, on two days.
    let statement =
        reports::ledger_statement(&f.conn, f.company.id, "Cash", None, None).expect("statement");
    let dates: Vec<&str> = statement.rows.iter().map(|row| row.date.as_str()).collect();
    assert_eq!(dates, vec![FY_START, LATER]);
}

#[test]
fn a_reversal_needs_a_reason() {
    let f = fixture();
    for blank in ["", "   "] {
        let error = voucher::reversing_journal(
            &f.conn,
            &f.company,
            &ReversingInput {
                debit: "Cash",
                credit: "Capital",
                amount: 100_000,
                date: Some(FY_START),
                narration: "Capital brought in",
                reversal_date: LATER,
                reason: blank,
                number: None,
            },
        )
        .expect_err("no reason");
        assert!(error.to_string().contains("needs a reason"), "{error}");
    }
    assert_eq!(count(&f), 0, "a refusal writes nothing at all");
}

#[test]
fn the_reversal_date_cannot_be_before_the_entry() {
    let f = fixture();

    let early = voucher::reversing_journal(
        &f.conn,
        &f.company,
        &ReversingInput {
            debit: "Cash",
            credit: "Capital",
            amount: 100_000,
            date: Some(LATER),
            narration: "Capital brought in",
            reversal_date: FY_START,
            reason: "wrong books",
            number: None,
        },
    )
    .expect_err("earlier reversal");
    assert!(
        early.to_string().contains("before the entry it reverses"),
        "{early}"
    );

    let empty = voucher::reversing_journal(
        &f.conn,
        &f.company,
        &ReversingInput {
            debit: "Cash",
            credit: "Capital",
            amount: 100_000,
            date: Some(FY_START),
            narration: "Capital brought in",
            reversal_date: "  ",
            reason: "wrong books",
            number: None,
        },
    )
    .expect_err("no reversal date");
    assert!(empty.to_string().contains("pick the day"), "{empty}");

    // The reversal is a voucher of this year, not of the next one.
    let outside = voucher::reversing_journal(
        &f.conn,
        &f.company,
        &ReversingInput {
            debit: "Cash",
            credit: "Capital",
            amount: 100_000,
            date: Some(FY_START),
            narration: "Capital brought in",
            reversal_date: "2027-06-01",
            reason: "wrong books",
            number: None,
        },
    )
    .expect_err("outside the year");
    assert!(
        outside.to_string().contains("outside the financial year"),
        "{outside}"
    );

    assert_eq!(count(&f), 0);
}

#[test]
fn the_two_legs_rule_is_untouched() {
    let f = fixture();

    let same = voucher::reversing_journal(
        &f.conn,
        &f.company,
        &ReversingInput {
            debit: "Cash",
            credit: "Cash",
            amount: 100_000,
            date: Some(FY_START),
            narration: "Capital brought in",
            reversal_date: LATER,
            reason: "wrong books",
            number: None,
        },
    )
    .expect_err("same ledger twice");
    assert!(same.to_string().contains("must be different"), "{same}");

    let zero = voucher::reversing_journal(
        &f.conn,
        &f.company,
        &ReversingInput {
            debit: "Cash",
            credit: "Capital",
            amount: 0,
            date: Some(FY_START),
            narration: "Capital brought in",
            reversal_date: LATER,
            reason: "wrong books",
            number: None,
        },
    )
    .expect_err("no amount");
    assert!(zero.to_string().contains("greater than zero"), "{zero}");

    let unknown = voucher::reversing_journal(
        &f.conn,
        &f.company,
        &ReversingInput {
            debit: "Nowhere",
            credit: "Capital",
            amount: 100_000,
            date: Some(FY_START),
            narration: "Capital brought in",
            reversal_date: LATER,
            reason: "wrong books",
            number: None,
        },
    )
    .expect_err("unknown ledger");
    assert!(
        unknown.to_string().to_lowercase().contains("nowhere"),
        "{unknown}"
    );

    assert_eq!(count(&f), 0, "every refusal wrote nothing");
}

#[test]
fn a_reversed_entry_cannot_be_cancelled_until_its_reversal_is() {
    let f = fixture();
    let reversed = reversing(&f, 100_000, FY_START, LATER, "wrong books");

    let refused =
        voucher::cancel(&f.conn, reversed.original.id, "wrong entry").expect_err("reversed");
    assert!(
        refused.to_string().contains("is reversed by RJ-0001"),
        "the refusal names the way back: {refused}"
    );
    let still = voucher::reversed_by(&f.conn, reversed.original.id)
        .expect("look up")
        .expect("a reversal");
    assert!(!still.is_cancelled(), "a refusal changes nothing");

    // Cancel the reversal, and the entry stands there cancellable again.
    voucher::cancel(
        &f.conn,
        reversed.reversal.id,
        "the correction was not needed",
    )
    .expect("cancel");
    voucher::cancel(&f.conn, reversed.original.id, "wrong entry").expect("now it can go");

    let after = voucher::reversed_by(&f.conn, reversed.original.id)
        .expect("look up")
        .expect("the reversal is still on file");
    assert!(after.is_cancelled(), "a cancelled correction keeps its row");
}

#[test]
fn the_pair_reads_like_two_journals_on_the_register() {
    let f = fixture();
    reversing(&f, 100_000, FY_START, LATER, "wrong books");

    let register = reports::register(&f.conn, f.company.id, VoucherType::Journal, None, None)
        .expect("register");
    assert_eq!(register.count(), 2, "the entry and its reversal");
    assert_eq!(register.live(), 2, "both stand: nothing is cancelled");
    assert_eq!(
        register.total, 200_000,
        "the register adds up both sides of the pair"
    );
    assert_eq!(register.rows[0].date, FY_START);
    assert_eq!(register.rows[1].date, LATER);
    assert!(
        register.rows[1]
            .narration
            .starts_with("Reversal of JRN-0001"),
        "{}",
        register.rows[1].narration
    );
}

#[test]
fn a_books_file_from_before_the_reversal_opens_and_gains_its_column() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("books.db");
    let conn = db::init(&path).expect("books");

    // Wind the file back to look like a v13 books file: no `reversal_of`.
    if conn
        .execute_batch("ALTER TABLE voucher DROP COLUMN reversal_of")
        .is_err()
    {
        // An older SQLite refuses to drop a column that carries a foreign key, so the table is
        // rebuilt the way a v13 file has it instead.
        conn.execute_batch(
            "PRAGMA foreign_keys = OFF;
             CREATE TABLE voucher_v13 AS SELECT id, company_id, voucher_type, number, date,
                    narration, created_at, cancelled_at, cancel_reason, discount_paise,
                    round_off_paise, party, billed_as, currency, fx_rate_micro, fx_total
             FROM voucher;
             DROP TABLE voucher;
             ALTER TABLE voucher_v13 RENAME TO voucher;",
        )
        .expect("wind back by rebuilding");
    }
    conn.execute_batch("PRAGMA user_version = 13;")
        .expect("wind back the version");
    drop(conn);

    let conn = db::init(&path).expect("reopen");
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("version");
    assert_eq!(version, db::SCHEMA_VERSION);
    let carried: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('voucher') WHERE name = 'reversal_of'",
            [],
            |row| row.get(0),
        )
        .expect("table_info");
    assert_eq!(carried, 1, "the carried-forward file has the column");

    // An entry written before the file knew about reversals reads as "not a reversal".
    let shop = company::create(&conn, "Old Shop", &CompanyOptions::default()).expect("company");
    let old = voucher::journal(
        &conn,
        &shop,
        &JournalInput {
            debit: "Cash",
            credit: "Capital",
            amount: 50_000,
            date: None,
            narration: "posted before there were reversals",
            number: None,
        },
    )
    .expect("journal");
    assert!(old.voucher.reversal_of.is_none());
    assert!(!old.voucher.is_reversal());
}
