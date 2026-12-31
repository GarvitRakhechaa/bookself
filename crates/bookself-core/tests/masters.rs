//! Ledger masters can be corrected, but the books never lose history.
//!
//! What must hold:
//! 1. A rename is safe — entries point at the ledger id, so every report follows.
//! 2. A group change that would move a used ledger between the P&L and the balance
//!    sheet is refused; the honest fix is a journal voucher.
//! 3. A ledger with entries cannot be deleted, and cancelling a voucher does not
//!    change that: the audit trail keeps the lines.

mod common;

use bookself_core::models::VoucherType;
use bookself_core::voucher::{self, SaleInput, TransferInput, VoucherFilter};
use bookself_core::{ledger, reports, BookselfError};
use common::{fixture, seed_demo, Fixture, FY_START};

fn ledger_id(f: &Fixture, name: &str) -> i64 {
    ledger::get(&f.conn, f.company.id, name)
        .expect("ledger exists")
        .id
}

fn receivable_total(f: &Fixture) -> i64 {
    reports::snapshot(&f.conn, &f.company)
        .expect("snapshot")
        .receivables
}

#[test]
fn renaming_a_ledger_keeps_its_entries_and_reports() {
    let f = fixture();
    seed_demo(&f);
    let before = receivable_total(&f);
    let id = ledger_id(&f, "Ram Traders");

    let updated = ledger::update(
        &f.conn,
        id,
        &ledger::LedgerUpdate {
            name: Some("Ram Traders & Sons"),
            ..Default::default()
        },
    )
    .expect("rename");

    assert_eq!(updated.name, "Ram Traders & Sons");
    assert_eq!(updated.id, id, "the id never changes, so entries follow");

    // The voucher lines now read the new name, and the figures are untouched.
    let sale = voucher::list(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            kind: Some(VoucherType::Sale),
            ..Default::default()
        },
    )
    .expect("list")
    .into_iter()
    .next()
    .expect("seeded sale");
    assert!(sale
        .entries
        .iter()
        .any(|e| e.ledger_name == "Ram Traders & Sons"));

    assert_eq!(receivable_total(&f), before);
    let tb = reports::trial_balance(&f.conn, f.company.id, None).expect("tb");
    assert!(tb.balanced());
}

#[test]
fn renaming_onto_an_existing_name_is_refused() {
    let f = fixture();
    seed_demo(&f);
    let id = ledger_id(&f, "Cash");

    // "Rent" already exists; the clash is case-insensitive, like every lookup.
    let err = ledger::update(
        &f.conn,
        id,
        &ledger::LedgerUpdate {
            name: Some("  rent  "),
            ..Default::default()
        },
    )
    .expect_err("duplicate name must be refused");
    assert!(matches!(err, BookselfError::Duplicate(_)), "{err}");
    assert_eq!(ledger::get_by_id(&f.conn, id).expect("ledger").name, "Cash");
}

#[test]
fn changing_the_case_of_a_name_is_allowed() {
    let f = fixture();
    seed_demo(&f);
    let id = ledger_id(&f, "Cash");

    let updated = ledger::update(
        &f.conn,
        id,
        &ledger::LedgerUpdate {
            name: Some("CASH"),
            ..Default::default()
        },
    )
    .expect("case change");
    assert_eq!(updated.name, "CASH");
}

#[test]
fn an_empty_name_is_refused() {
    let f = fixture();
    seed_demo(&f);
    let id = ledger_id(&f, "Cash");

    let err = ledger::update(
        &f.conn,
        id,
        &ledger::LedgerUpdate {
            name: Some("   "),
            ..Default::default()
        },
    )
    .expect_err("blank name must be refused");
    assert!(matches!(err, BookselfError::Validation(_)), "{err}");
}

#[test]
fn an_opening_balance_correction_reaches_the_trial_balance() {
    let f = fixture();
    seed_demo(&f);
    let id = ledger_id(&f, "Rent");

    ledger::update(
        &f.conn,
        id,
        &ledger::LedgerUpdate {
            opening: Some(500_000),
            ..Default::default()
        },
    )
    .expect("opening balance");

    let balances =
        reports::ledger_balances(&f.conn, f.company.id, None, None, true).expect("balances");
    let rent = balances
        .iter()
        .find(|b| b.ledger_id == id)
        .expect("rent row");
    assert_eq!(rent.opening, 500_000);

    // An opening balance alone only fills one side of the books: the trial balance is
    // out by exactly that amount until the matching entry exists. That is honest, not
    // a bug — the point is that the correction reaches every report.
    let tb = reports::trial_balance(&f.conn, f.company.id, None).expect("tb");
    assert_eq!(tb.total_debit - tb.total_credit, 500_000);
}

#[test]
fn a_group_change_within_the_same_nature_is_allowed() {
    let f = fixture();
    seed_demo(&f);
    // Ram Traders is a debtor (asset) and has a sale against it.
    let id = ledger_id(&f, "Ram Traders");

    let updated = ledger::update(
        &f.conn,
        id,
        &ledger::LedgerUpdate {
            group: Some("Cash-in-Hand"),
            ..Default::default()
        },
    )
    .expect("asset to asset is fine");

    assert_eq!(updated.group_name, "Cash-in-Hand");
    assert_eq!(updated.nature, "asset");
    assert!(!updated.is_bank, "only Bank Accounts sets the bank flag");
}

#[test]
fn a_group_change_across_natures_is_refused_once_the_ledger_is_used() {
    let f = fixture();
    seed_demo(&f);
    let id = ledger_id(&f, "Ram Traders");

    let err = ledger::update(
        &f.conn,
        id,
        &ledger::LedgerUpdate {
            group: Some("Sundry Creditors"),
            ..Default::default()
        },
    )
    .expect_err("asset to liability on a used ledger must be refused");
    assert!(matches!(err, BookselfError::Validation(_)), "{err}");
    assert!(err.to_string().contains("would shift"), "{err}");

    let unchanged = ledger::get_by_id(&f.conn, id).expect("ledger");
    assert_eq!(unchanged.group_name, "Sundry Debtors");
    assert_eq!(unchanged.nature, "asset");
}

#[test]
fn an_unused_ledger_may_change_nature() {
    let f = fixture();
    let created = ledger::create(
        &f.conn,
        f.company.id,
        &ledger::NewLedger::new("Petty Cash", "Cash-in-Hand"),
    )
    .expect("create");

    let updated = ledger::update(
        &f.conn,
        created.id,
        &ledger::LedgerUpdate {
            group: Some("Indirect Expenses"),
            ..Default::default()
        },
    )
    .expect("no entries, so a nature change is harmless");

    assert_eq!(updated.nature, "expense");
    assert_eq!(ledger::entry_count(&f.conn, created.id).expect("count"), 0);
}

#[test]
fn gstin_and_state_code_can_be_set_and_cleared() {
    let f = fixture();
    let created = ledger::create(
        &f.conn,
        f.company.id,
        &ledger::NewLedger::new("Gupta Traders", "Sundry Debtors"),
    )
    .expect("create");

    let set = ledger::update(
        &f.conn,
        created.id,
        &ledger::LedgerUpdate {
            gstin: Some("08ABCDE1234F1Z5"),
            state_code: Some("08"),
            ..Default::default()
        },
    )
    .expect("set");
    assert_eq!(set.gstin.as_deref(), Some("08ABCDE1234F1Z5"));
    assert_eq!(set.state_code.as_deref(), Some("08"));

    // An empty string means "clear this field"; None would have left it alone.
    let cleared = ledger::update(
        &f.conn,
        created.id,
        &ledger::LedgerUpdate {
            gstin: Some(""),
            state_code: Some("   "),
            ..Default::default()
        },
    )
    .expect("clear");
    assert_eq!(cleared.gstin, None);
    assert_eq!(cleared.state_code, None);
}

#[test]
fn deleting_a_ledger_with_entries_is_refused() {
    let f = fixture();
    seed_demo(&f);
    let id = ledger_id(&f, "Ram Traders");

    let err = ledger::delete(&f.conn, id).expect_err("used ledger must not delete");
    assert!(matches!(err, BookselfError::Validation(_)), "{err}");
    assert!(err.to_string().contains("cannot be deleted"), "{err}");
    assert!(ledger::entry_count(&f.conn, id).expect("count") > 0);
}

#[test]
fn cancelling_a_voucher_does_not_make_its_ledger_deletable() {
    let f = fixture();
    let sale = voucher::sale(
        &f.conn,
        &f.company,
        &voucher::SaleInput {
            party: "Ram Traders",
            taxable: 100_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..Default::default()
        },
    )
    .expect("sale");

    let id = ledger_id(&f, "Ram Traders");
    let before = ledger::entry_count(&f.conn, id).expect("count");

    voucher::cancel(&f.conn, sale.voucher.id, "entered by mistake").expect("cancel");

    // The lines are still there: that is the whole point of cancelling instead of
    // deleting, so the ledger stays protected.
    assert_eq!(ledger::entry_count(&f.conn, id).expect("count"), before);
    assert!(ledger::delete(&f.conn, id).is_err());
}

#[test]
fn an_unused_ledger_can_be_deleted() {
    let f = fixture();
    let created = ledger::create(
        &f.conn,
        f.company.id,
        &ledger::NewLedger::new("Typo Ledger", "Sundry Debtors"),
    )
    .expect("create");
    assert!(ledger::find(&f.conn, f.company.id, "Typo Ledger")
        .expect("find")
        .is_some());

    ledger::delete(&f.conn, created.id).expect("delete");

    assert!(ledger::find(&f.conn, f.company.id, "Typo Ledger")
        .expect("find")
        .is_none());
    let err = ledger::get_by_id(&f.conn, created.id).expect_err("gone");
    assert!(matches!(err, BookselfError::NotFound(_)), "{err}");
}

#[test]
fn deleting_an_unknown_ledger_is_not_found() {
    let f = fixture();
    let err = ledger::delete(&f.conn, 9_999).expect_err("unknown id");
    assert!(matches!(err, BookselfError::NotFound(_)), "{err}");
}

#[test]
fn a_receipt_keeps_working_after_the_party_is_renamed() {
    let f = fixture();
    let id = ledger::create(
        &f.conn,
        f.company.id,
        &ledger::NewLedger::new("Ram Traders", "Sundry Debtors"),
    )
    .expect("create party")
    .id;

    ledger::update(
        &f.conn,
        id,
        &ledger::LedgerUpdate {
            name: Some("Ram Traders & Sons"),
            ..Default::default()
        },
    )
    .expect("rename");

    // Posting by the new name must find the same ledger, not create a second one.
    voucher::receipt(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Ram Traders & Sons",
            to: "Bank",
            amount: 50_000,
            date: Some(FY_START),
            narration: "Part payment received",
            ..Default::default()
        },
    )
    .expect("receipt against the renamed party");

    let ledgers = ledger::list(&f.conn, f.company.id, None).expect("list");
    let matching = ledgers
        .iter()
        .filter(|l| l.name.starts_with("Ram Traders"))
        .count();
    assert_eq!(matching, 1, "no duplicate party was created");
}

/// The limit a shop sets on a party is read for the first time here (m113 wrote the column and
/// nothing read it). Three things must hold: a party with no limit is never warned, a bill that
/// crosses the limit still posts and says where the account stood, and a bill inside the limit
/// says nothing at all -- a warning that fires on every bill is a warning nobody reads.
#[test]
fn a_party_with_no_limit_is_never_warned() {
    let f = fixture();
    seed_demo(&f);

    let posted = voucher::sale(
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

    assert!(
        !posted
            .notes
            .iter()
            .any(|note| note.contains("credit limit")),
        "a party with no limit set was warned: {:?}",
        posted.notes
    );
}

#[test]
fn a_bill_that_crosses_the_limit_posts_and_says_so() {
    let f = fixture();
    seed_demo(&f);
    let before = receivable_total(&f);
    // One paisa of limit: whatever the demo books already hold, this bill is over it.
    ledger::set_credit_terms(&f.conn, f.company.id, "Ram Traders", 1, 0).expect("terms");

    let posted = voucher::sale(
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

    let warning = posted
        .notes
        .iter()
        .find(|note| note.contains("credit limit"))
        .unwrap_or_else(|| panic!("no warning on a party over its limit: {:?}", posted.notes));
    assert!(warning.contains("Ram Traders"), "{warning}");
    assert!(warning.contains("after it"), "{warning}");
    // The bill is in the books: a limit is a warning, not a refusal from the engine.
    assert!(receivable_total(&f) > before);
}

#[test]
fn a_bill_inside_the_limit_says_nothing() {
    let f = fixture();
    seed_demo(&f);
    // Ten crore of limit: nothing the demo books hold, and nothing this bill adds, crosses it.
    ledger::set_credit_terms(&f.conn, f.company.id, "Ram Traders", 10_000_000_000, 1800)
        .expect("terms");

    let posted = voucher::sale(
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

    assert!(
        !posted
            .notes
            .iter()
            .any(|note| note.contains("credit limit")),
        "a bill inside the limit was warned about: {:?}",
        posted.notes
    );
}
