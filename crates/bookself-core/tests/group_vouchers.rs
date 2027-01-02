//! Group vouchers: every voucher that touched one group.
//!
//! A register holds one kind of voucher; this holds one branch of the chart. What must hold:
//! 1. A group counts **itself and everything under it** -- Current Assets holds the cash box, the
//!    bank and every debtor -- and it names the branch it counted.
//! 2. A voucher is on the list **once**, however many of its legs landed on the branch.
//! 3. A cancelled voucher is on the list, marked, and out of the total: the register's rule.
//! 4. The window moves the vouchers and not the masters.
//! 5. A blank group and an unknown group are refused in words; a group nobody has posted to is
//!    an empty list and not an error.
//! 6. A document posts no legs, so it is on no group's list -- the same reason it is on no trial
//!    balance.
//! 7. The report reaches the window and the file through `export::build`, with its own name.

mod common;

use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::items::{self, NewItem};
use bookself_core::reports::{self, GroupVouchers};
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, DocumentInput, TransferInput, VoucherFilter};
use bookself_core::VoucherType;
use common::{fixture, seed_demo, Fixture, FY_START, LATER};

/// One group's vouchers, over one window.
fn of(f: &Fixture, group: &str, from: Option<&str>, to: Option<&str>) -> GroupVouchers {
    reports::group_vouchers(&f.conn, f.company.id, group, from, to).expect("group vouchers")
}

#[test]
fn a_group_holds_its_own_vouchers_and_everything_under_it() {
    let f = fixture();
    seed_demo(&f);

    let assets = of(&f, "Current Assets", None, None);
    assert_eq!(assets.name(), "group_vouchers");
    assert_eq!(assets.group, "Current Assets");
    assert_eq!(assets.nature, "asset");
    assert_eq!(assets.groups, 6, "the group and the five hanging under it");
    assert_eq!(
        assets.ledgers, 3,
        "Cash, Bank and Ram Traders hang on the branch"
    );
    assert_eq!(
        assets.count(),
        6,
        "six of the fixture's seven vouchers touch it"
    );
    assert_eq!(
        assets.total, 62_930_000,
        "capital 5,00,000 + sale 41,300 + receipt 20,000 + payment 10,000 + contra 50,000 + rent 8,000"
    );
    assert_eq!(assets.live(), 6);
    assert_eq!(assets.cancelled_count, 0);
    assert!(
        assets.from.is_none() && assets.to.is_none(),
        "no window given"
    );

    // The purchase never came near it: its legs are the creditor, the tax and the purchase
    // account, which sit on the other side of the chart.
    let creditors = of(&f, "Sundry Creditors", None, None);
    assert_eq!(creditors.total, 3_360_000, "the purchase and the payment");
    assert!(
        assets
            .rows
            .iter()
            .all(|row| row.number != creditors.rows[0].number),
        "the purchase is on the creditor's list, not on the assets'"
    );

    // A leaf is its own branch: the cash box holds two vouchers and no children.
    let cash = of(&f, "Cash-in-Hand", None, None);
    assert_eq!(cash.groups, 1);
    assert_eq!(cash.ledgers, 1);
    assert_eq!(cash.count(), 2, "the capital journal and the contra");
    assert_eq!(cash.total, 55_000_000);
}

#[test]
fn a_voucher_with_two_legs_on_the_branch_is_on_the_list_once() {
    let f = fixture();
    seed_demo(&f);
    let before = of(&f, "Current Assets", None, None);

    // Cash into the bank: one voucher, and both of its legs land on Current Assets.
    let posted = voucher::contra(
        &f.conn,
        &f.company,
        &TransferInput {
            from: "Cash",
            to: "Bank",
            amount: 1_000_000,
            date: Some(FY_START),
            narration: "More cash into the bank",
            number: None,
        },
    )
    .expect("contra");

    let after = of(&f, "Current Assets", None, None);
    assert_eq!(
        after.count(),
        before.count() + 1,
        "one line, not one for each leg"
    );
    assert_eq!(
        after
            .rows
            .iter()
            .filter(|row| row.number == posted.voucher.number)
            .count(),
        1,
        "the contra is on the list once"
    );
    assert_eq!(
        after.total,
        before.total + 1_000_000,
        "and its money is counted once"
    );
}

#[test]
fn a_cancelled_voucher_stays_on_the_list_and_out_of_the_total() {
    let f = fixture();
    seed_demo(&f);
    let before = of(&f, "Sundry Debtors", None, None);
    assert_eq!(before.total, 6_130_000, "the sale and the receipt");

    let sales = voucher::list(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            kind: Some(VoucherType::Sale),
            date_from: None,
            date_to: None,
            limit: None,
            include_cancelled: true,
        },
    )
    .expect("list");
    voucher::cancel(&f.conn, sales[0].id, "the party returned the goods").expect("cancel");

    let after = of(&f, "Sundry Debtors", None, None);
    assert_eq!(after.count(), 2, "the void is still on the list");
    assert_eq!(after.cancelled_count, 1);
    assert_eq!(after.live(), 1);
    assert_eq!(after.total, 2_000_000, "only the receipt still stands");
    assert_eq!(after.rows[0].amount, 4_130_000, "the void keeps its figure");
    assert!(after.rows[0].cancelled);
}

#[test]
fn a_leaf_group_holds_only_its_own_ledgers() {
    let f = fixture();
    seed_demo(&f);

    let debtors = of(&f, "Sundry Debtors", None, None);
    assert_eq!(debtors.groups, 1, "a leaf has no branch below it");
    assert_eq!(debtors.ledgers, 1);
    assert_eq!(debtors.count(), 2);
    assert_eq!(debtors.total, 6_130_000);

    // The name is matched the way a shopkeeper types it, and the report says it back the way the
    // chart spells it.
    let typed = of(&f, "  sundry debtors ", None, None);
    assert_eq!(typed.group, "Sundry Debtors");
    assert_eq!(typed.total, debtors.total);
}

#[test]
fn a_group_nobody_has_posted_to_is_empty_and_not_an_error() {
    let f = fixture();
    seed_demo(&f);

    let investments = of(&f, "Investments", None, None);
    assert!(investments.is_empty());
    assert_eq!(investments.count(), 0);
    assert_eq!(investments.total, 0);
    assert_eq!(investments.ledgers, 0, "nothing hangs on it");
    assert_eq!(investments.groups, 1, "and it is still a branch of one");
    assert_eq!(investments.nature, "asset");
}

#[test]
fn the_window_moves_the_vouchers_and_not_the_masters() {
    let f = fixture();
    seed_demo(&f);

    let all = of(&f, "Current Assets", None, None);
    let first_day = of(&f, "Current Assets", Some(FY_START), Some(FY_START));
    assert_eq!(
        first_day.count(),
        all.count(),
        "every seeded voucher was written on the first day"
    );

    let december = of(&f, "Current Assets", Some(LATER), Some(LATER));
    assert!(december.is_empty(), "nothing was written in December");
    assert_eq!(december.total, 0);
    assert_eq!(
        december.ledgers, all.ledgers,
        "a master is not dated, so the window does not move it"
    );
    assert_eq!(december.groups, all.groups);
}

#[test]
fn a_blank_group_is_refused_and_so_is_one_that_does_not_exist() {
    let f = fixture();
    seed_demo(&f);

    for blank in ["", "   "] {
        let error = reports::group_vouchers(&f.conn, f.company.id, blank, None, None)
            .expect_err("no group named");
        assert!(error.to_string().contains("pick a group"), "{error}");
    }

    let unknown = reports::group_vouchers(&f.conn, f.company.id, "Nonsense", None, None)
        .expect_err("not a group");
    assert!(
        unknown.to_string().contains("no group called Nonsense"),
        "{unknown}"
    );

    // The same refusal through the seam the window uses, so the screen cannot ask for a report
    // the engine will not answer.
    let seam = export::build(
        &f.conn,
        &f.company,
        &ReportRequest {
            kind: ReportKind::GroupVouchers,
            ..Default::default()
        },
    )
    .expect_err("no group asked for");
    assert!(seam.to_string().contains("pick a group"), "{seam}");
}

#[test]
fn a_document_posts_no_legs_and_is_on_no_group() {
    let f = fixture();
    seed_demo(&f);
    items::create(
        &f.conn,
        f.company.id,
        &NewItem {
            unit: "kg",
            hsn: Some("1701"),
            gst_rate_bp: 1800,
            opening_qty: 100_000,
            opening_rate: 4_500,
            ..NewItem::new("Sugar 1kg")
        },
    )
    .expect("item");
    let order = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::SalesOrder,
            party: "Ram Traders",
            date: Some(FY_START),
            narration: "Sugar for the shop",
            number: None,
        },
        &[NewLine::new("Sugar 1kg", 2_000, 4_500)],
    )
    .expect("order");

    let debtors = of(&f, "Sundry Debtors", None, None);
    assert_eq!(debtors.count(), 2, "an order is not a voucher with legs");
    assert_eq!(debtors.total, 6_130_000);
    assert!(
        debtors
            .rows
            .iter()
            .all(|row| row.number != order.voucher.number),
        "an order carries goods, not money, so no group holds it"
    );
}

#[test]
fn the_group_report_reaches_the_window_and_the_file() {
    let f = fixture();
    seed_demo(&f);

    assert_eq!(ReportKind::GroupVouchers.name(), "group_vouchers");
    assert_eq!(
        ReportKind::parse("group_vouchers"),
        Some(ReportKind::GroupVouchers),
        "the picker reads it back"
    );
    // The tripwire: a report kind is added on purpose, one milestone at a time, and this number
    // moving is how a new one is noticed. 28 was m130's count (stock ageing and movement);
    // m131 added the margin sheet and the challan-against-bill sheet, and the stock journal
    // register took the list to 31. The monthly profit-and-loss columns took it to 32,
    // and the GSTR-2B reconciliation took it to 33.
    assert_eq!(ReportKind::ALL.len(), 33, "the report list grew by one");
    assert_eq!(
        ReportKind::GroupVouchers.register(),
        None,
        "it is not a register: a register is one kind of voucher"
    );

    let request = ReportRequest {
        kind: ReportKind::GroupVouchers,
        group: Some("Current Assets"),
        date_from: Some(FY_START),
        date_to: Some(LATER),
        ..Default::default()
    };
    let report = export::build(&f.conn, &f.company, &request).expect("report");
    assert_eq!(report.kind(), "group_vouchers");
    let group = match &report {
        Report::GroupVouchers(group) => group,
        other => panic!("asked for group vouchers, got {}", other.kind()),
    };
    assert_eq!(group.total, 62_930_000);
    assert_eq!(group.group, "Current Assets");

    let csv = report.to_csv();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines[0], "Date,Voucher,Particulars,Narration,Amount,Status",
        "the columns the screen draws, and no others"
    );
    assert!(csv.contains("Total,,6 live of 6,,629300.00,"), "{csv}");
    assert!(
        csv.contains("Group,,Current Assets (3 ledgers under 6 groups)"),
        "a file on its own says which branch it was read off: {csv}"
    );

    assert_eq!(
        report.file_name("2026-12-26", "csv"),
        "group_vouchers-2026-12-26.csv"
    );
    let json = report.to_json().expect("json");
    assert!(json.contains("\"kind\": \"group_vouchers\""), "{json}");
    assert!(
        json.contains("\"total\": 62930000"),
        "paise, with no rounding step in between: {json}"
    );
}
