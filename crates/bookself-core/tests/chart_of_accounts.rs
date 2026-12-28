//! The chart of accounts: the tree, the totals, and the two promises it makes.
//!
//! A chart of accounts is the shape of the books, not the money in them -- so it shows a
//! group with nothing under it and a ledger with nothing in it. What it must never do is
//! disagree with the trial balance, and that is what most of this file is about.

// The figures here are written the way a shop says them -- 1_00_000 is one lakh -- so the
// grouping is 2-2-3, not the three-at-a-time that clippy's rule expects.
#![allow(clippy::inconsistent_digit_grouping)]

mod common;

use bookself_core::coa::{self, Chart};
use bookself_core::ledger::{self, NewLedger};
use bookself_core::reports;
use bookself_core::voucher::{self, SaleInput, TransferInput};
use common::{fixture, Fixture, FY_START};
use rusqlite::Connection;

/// A sale with no tax, for a party, so the figures below are the figures.
fn sale(f: &Fixture, party: &str, date: &str, taxable: i64) {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party,
            taxable,
            gst_rate_bp: 0,
            date: Some(date),
            ..SaleInput::default()
        },
    )
    .expect("sale");
}

/// A sale with 18% GST, the way a shop actually writes one.
fn taxed_sale(f: &Fixture, party: &str, date: &str, taxable: i64) {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party,
            taxable,
            gst_rate_bp: 1800,
            date: Some(date),
            ..SaleInput::default()
        },
    )
    .expect("taxed sale");
}

/// The chart as on every day the books hold.
fn chart(f: &Fixture) -> Chart {
    coa::chart(&f.conn, f.company.id, None).expect("chart")
}

fn node<'a>(chart: &'a Chart, name: &str) -> &'a coa::Node {
    chart
        .group(name)
        .unwrap_or_else(|| panic!("no group called {name}"))
}

#[test]
fn a_new_company_comes_with_the_whole_tree_and_every_ledger_on_it() {
    let f = fixture();
    let chart = chart(&f);

    // The twenty-one standard groups Tally seeds, none of them left out because it is empty.
    assert_eq!(chart.nodes.len(), 21);
    assert_eq!(chart.ledger_count, 12);
    assert_eq!(chart.total_debit, 0);
    assert_eq!(chart.total_credit, 0);
    assert!(chart.balanced());

    // Parents before their children, children one step in: the order the screen draws.
    let order: Vec<(&str, usize)> = chart
        .nodes
        .iter()
        .take(7)
        .map(|node| (node.group.as_str(), node.depth))
        .collect();
    assert_eq!(
        order,
        vec![
            ("Capital Account", 0),
            ("Loans (Liability)", 0),
            ("Current Liabilities", 0),
            ("Duties & Taxes", 1),
            ("Provisions", 1),
            ("Sundry Creditors", 1),
            ("Bank OD A/c", 1),
        ]
    );

    // Cash is filed under a child of Current Assets, which is two steps down from the top.
    assert_eq!(node(&chart, "Current Assets").depth, 0);
    assert!(node(&chart, "Current Assets").has_children);
    let cash_in_hand = node(&chart, "Cash-in-Hand");
    assert_eq!(cash_in_hand.depth, 1);
    assert_eq!(cash_in_hand.nature, "asset");
    let cash: Vec<&str> = cash_in_hand
        .ledgers
        .iter()
        .map(|account| account.name.as_str())
        .collect();
    assert_eq!(cash, vec!["Cash"]);
    assert_eq!(cash_in_hand.ledgers[0].net, 0);
    assert_eq!(cash_in_hand.ledgers[0].side(), "");

    // A group nobody has filed anything under is still a heading on the chart.
    let investments = node(&chart, "Investments");
    assert!(investments.is_empty());
    assert!(!investments.can_fold());
}

#[test]
fn a_group_stands_at_whatever_hangs_below_it() {
    let f = fixture();
    taxed_sale(&f, "Ramesh Traders", "2026-12-01", 1_00_000);
    let chart = chart(&f);

    // The party's ledger arrives under Sundry Debtors: 1,18,000 Dr, tax included.
    let debtors = node(&chart, "Sundry Debtors");
    assert_eq!(debtors.ledgers.len(), 1);
    assert_eq!(debtors.ledgers[0].name, "Ramesh Traders");
    assert_eq!(debtors.ledgers[0].net, 1_18_000);
    assert_eq!(debtors.ledgers[0].side(), "Dr");
    assert_eq!(debtors.total_debit, 1_18_000);

    // Its parent carries it: Current Assets is the debtors plus the cash and the bank, which
    // are empty, so it is the same figure.
    let current = node(&chart, "Current Assets");
    assert_eq!(current.own_debit, 0);
    assert_eq!(current.total_debit, 1_18_000);
    assert_eq!(current.ledger_count, 3);

    // The other side of the same bill: sales 1,00,000 Cr and the two taxes 9,000 each.
    let sales = node(&chart, "Sales Accounts");
    assert_eq!(sales.total_credit, 1_00_000);
    assert_eq!(sales.nature, "income");
    let duties = node(&chart, "Duties & Taxes");
    assert_eq!(duties.total_credit, 18_000);
    assert_eq!(duties.ledger_count, 6);
    assert_eq!(duties.ledgers.len(), 6);
    // Only the two output ledgers of an intra-state bill carry a figure; the rest are there
    // because a chart of accounts is the shape of the books, not the money in them.
    assert_eq!(
        duties
            .ledgers
            .iter()
            .filter(|account| account.net != 0)
            .count(),
        2
    );
}

#[test]
fn the_chart_and_the_trial_balance_read_the_same_books() {
    // The figure the chart prints at the foot and the figure the trial balance prints at the
    // foot are one figure. If they ever part, one of the two screens is lying.
    let f = fixture();
    taxed_sale(&f, "Ramesh Traders", "2026-12-01", 1_00_000);
    sale(&f, "Suresh Traders", "2026-12-02", 25_000);
    voucher::receipt(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Ramesh Traders",
            to: "Cash",
            amount: 50_000,
            date: Some("2026-12-03"),
            narration: "on account",
            ..TransferInput::default()
        },
    )
    .expect("receipt");

    let chart = chart(&f);
    let trial_balance = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");
    assert_eq!(chart.total_debit, trial_balance.total_debit);
    assert_eq!(chart.total_credit, trial_balance.total_credit);
    assert!(chart.balanced());
    assert!(trial_balance.balanced());
}

#[test]
fn a_ledger_with_nothing_in_it_is_on_the_chart_and_not_on_the_trial_balance() {
    let f = fixture();
    ledger::create(
        &f.conn,
        f.company.id,
        &NewLedger::new("Site Advance", "Loans & Advances (Asset)"),
    )
    .expect("ledger");

    let chart = chart(&f);
    let advances = node(&chart, "Loans & Advances (Asset)");
    assert_eq!(advances.ledgers.len(), 1);
    assert_eq!(advances.ledgers[0].name, "Site Advance");
    assert_eq!(advances.ledgers[0].net, 0);
    assert_eq!(chart.ledger_count, 13);

    let trial_balance = reports::trial_balance(&f.conn, f.company.id, None).expect("trial balance");
    assert!(
        trial_balance.rows.is_empty(),
        "a balance of zero is no row on the trial balance"
    );
}

#[test]
fn as_on_leaves_a_later_voucher_out_of_the_tree() {
    let f = fixture();
    taxed_sale(&f, "Ramesh Traders", "2026-12-01", 1_00_000);

    let before = coa::chart(&f.conn, f.company.id, Some("2026-11-30")).expect("chart");
    assert_eq!(node(&before, "Sundry Debtors").total_debit, 0);
    // The party's ledger exists on the earlier day -- it is filed under the group the moment
    // the bill is written -- it simply has nothing in it yet. That is the chart of accounts
    // and the trial balance in one line: the ledger is on the chart, the balance is not.
    assert_eq!(node(&before, "Sundry Debtors").ledger_count, 1);
    assert_eq!(node(&before, "Sundry Debtors").ledgers[0].net, 0);
    assert_eq!(before.total_debit, 0);

    let after = coa::chart(&f.conn, f.company.id, Some("2026-12-01")).expect("chart");
    assert_eq!(node(&after, "Sundry Debtors").total_debit, 1_18_000);
}

#[test]
fn a_cancelled_voucher_is_not_in_the_tree() {
    let f = fixture();
    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ramesh Traders",
            taxable: 1_00_000,
            gst_rate_bp: 1800,
            date: Some("2026-12-01"),
            ..SaleInput::default()
        },
    )
    .expect("sale");
    assert_eq!(node(&chart(&f), "Sundry Debtors").total_debit, 1_18_000);

    voucher::cancel(&f.conn, posted.voucher.id, "typed twice").expect("cancel");
    let chart = chart(&f);
    assert_eq!(node(&chart, "Sundry Debtors").total_debit, 0);
    assert_eq!(chart.total_debit, 0);
    assert!(chart.balanced());
}

#[test]
fn the_ledgers_under_a_group_are_read_in_alphabetical_order() {
    let f = fixture();
    // Three parties, posted out of order on purpose: the screen must not show them in the
    // order the bank statement happened to arrive.
    sale(&f, "Zeta Traders", "2026-12-01", 10_000);
    sale(&f, "Alpha Traders", "2026-12-02", 20_000);
    sale(&f, "Mehta Brothers", "2026-12-03", 30_000);

    let chart = chart(&f);
    let names: Vec<&str> = node(&chart, "Sundry Debtors")
        .ledgers
        .iter()
        .map(|account| account.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec!["Alpha Traders", "Mehta Brothers", "Zeta Traders"]
    );
}

#[test]
fn one_shop_s_chart_is_not_another_shop_s() {
    let f = fixture();
    sale(&f, "Ramesh Traders", "2026-12-01", 40_000);

    let other = bookself_core::company::create(
        &f.conn,
        "Second Shop",
        &bookself_core::CompanyOptions {
            fiscal_year_start: Some(FY_START.to_string()),
            ..Default::default()
        },
    )
    .expect("second company");

    let mine = chart(&f);
    let theirs = coa::chart(&f.conn, other.id, None).expect("their chart");
    assert_eq!(node(&mine, "Sundry Debtors").total_debit, 40_000);
    assert_eq!(node(&theirs, "Sundry Debtors").total_debit, 0);
    assert_eq!(theirs.ledger_count, 12);
    assert_eq!(mine.ledger_count, 13);
}

#[test]
fn a_group_the_shop_added_below_a_standard_one_is_drawn_under_it() {
    // The tree is the database's, not a list in the code: a child group the shop made is a
    // child on the chart too, and its figures roll up into its parent.
    let f = fixture();
    let groups = coa::groups(&f.conn, f.company.id).expect("groups");
    let parent = groups
        .iter()
        .find(|group| group.name == "Current Assets")
        .expect("current assets");
    let conn: &Connection = &f.conn;
    conn.execute(
        "INSERT INTO account_group (company_id, name, parent_id, nature) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![f.company.id, "Advances to Staff", parent.id, "asset"],
    )
    .expect("group");

    ledger::create(
        &f.conn,
        f.company.id,
        &NewLedger {
            name: "Ravi (salary advance)",
            group: "Advances to Staff",
            opening: 15_000,
            gstin: None,
            state_code: None,
        },
    )
    .expect("ledger");

    let chart = chart(&f);
    let staff = node(&chart, "Advances to Staff");
    assert_eq!(staff.depth, 1);
    assert_eq!(staff.total_debit, 15_000);
    let parent_node = node(&chart, "Current Assets");
    assert_eq!(parent_node.total_debit, 15_000);
    // Cash, Bank and the advance: the count runs down the whole branch, not one group.
    assert_eq!(parent_node.ledger_count, 3);
    assert_eq!(chart.ledger_count, 13);
}
