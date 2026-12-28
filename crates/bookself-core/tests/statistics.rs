//! Statistics: what the shop did, counted.
//!
//! What must hold:
//! 1. One row per kind that did something, in the order the voucher screens list them, and
//!    nothing for a kind that was never used.
//! 2. The counts and the rupees are the books' own: the same walk answers both, so they cannot
//!    disagree, and `amount()` is the sum of what the live vouchers moved.
//! 3. A cancelled voucher is counted as cancelled and nothing else -- not work that stands, so
//!    not on the days, not in the lines, not in the rupees. Same rule as a register.
//! 4. The masters are counted for the shop, not for the month: a window does not change them.
//! 5. A document is counted -- the paper was pushed -- and moves no rupees.
//! 6. The busiest day is a day, and a tie goes to the earlier one.
//! 7. The counts reach the window and the file through the same `Report` seam as every other
//!    report, under its own name (`statistics`).

mod common;

use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::items::{self, NewItem};
use bookself_core::ledger::{self, NewLedger};
use bookself_core::models::VoucherType;
use bookself_core::reports;
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, DocumentInput, SaleInput, VoucherFilter};
use common::{fixture, seed_demo, Fixture, FY_START, LATER};

/// The first live voucher of a type -- the fixture posts at most one of each kind.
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

/// Post a sale of `taxable` paise to Ram Traders on `date`.
fn sale_on(f: &Fixture, taxable: i64, date: &str) -> i64 {
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable,
            gst_rate_bp: 1800,
            date: Some(date),
            narration: "Goods sold on credit",
            ..Default::default()
        },
    )
    .expect("sale")
    .voucher
    .id
}

/// One item on the shelf, so a document has goods to name.
fn an_item(f: &Fixture) -> i64 {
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
    .expect("item")
    .id
}

/// Every ledger line the live vouchers wrote, counted the long way round.
fn live_lines(f: &Fixture) -> usize {
    let vouchers = voucher::list(
        &f.conn,
        f.company.id,
        &VoucherFilter {
            include_cancelled: true,
            ..Default::default()
        },
    )
    .expect("list vouchers");
    vouchers
        .iter()
        .filter(|voucher| !voucher.is_cancelled())
        .map(|voucher| voucher.entries.len())
        .sum()
}

#[test]
fn a_seeded_shop_counts_itself() {
    let f = fixture();
    seed_demo(&f);

    let stats = reports::statistics(&f.conn, f.company.id, None, None).expect("statistics");
    assert_eq!(stats.live, 7, "the demo posts seven vouchers");
    assert_eq!(stats.cancelled, 0);
    assert_eq!(stats.total(), 7);
    assert_eq!(stats.amount(), 65_290_000, "the demo's debit side");
    assert_eq!(stats.entries, live_lines(&f));
    assert_eq!(stats.days_worked, 1, "every voucher is on the first day");
    assert_eq!(stats.first_day.as_deref(), Some(FY_START));
    assert_eq!(stats.last_day.as_deref(), Some(FY_START));

    // One row per kind that did something, in the voucher screens' order.
    let kinds: Vec<VoucherType> = stats.kinds.iter().map(|tally| tally.kind).collect();
    assert_eq!(
        kinds,
        vec![
            VoucherType::Sale,
            VoucherType::Purchase,
            VoucherType::Payment,
            VoucherType::Receipt,
            VoucherType::Contra,
            VoucherType::Journal,
        ],
        "a kind nobody used has no row"
    );

    let amount_of = |kind: VoucherType| {
        stats
            .kinds
            .iter()
            .find(|tally| tally.kind == kind)
            .expect("a row for the kind")
            .amount
    };
    assert_eq!(amount_of(VoucherType::Sale), 4_130_000, "35,000.00 + 18%");
    assert_eq!(
        amount_of(VoucherType::Purchase),
        2_360_000,
        "20,000.00 + 18%"
    );
    assert_eq!(amount_of(VoucherType::Payment), 1_000_000);
    assert_eq!(amount_of(VoucherType::Receipt), 2_000_000);
    assert_eq!(amount_of(VoucherType::Contra), 5_000_000);
    assert_eq!(
        amount_of(VoucherType::Journal),
        50_800_000,
        "capital + rent"
    );

    let busiest = stats.busiest.expect("a busiest day");
    assert_eq!(busiest.date, FY_START);
    assert_eq!(busiest.vouchers, 7);
    assert_eq!(busiest.amount, 65_290_000);
}

#[test]
fn a_cancelled_voucher_is_counted_and_not_added() {
    let f = fixture();
    seed_demo(&f);
    let sale = first_voucher(&f, VoucherType::Sale);
    voucher::cancel(&f.conn, sale, "duplicate bill").expect("cancel");

    let stats = reports::statistics(&f.conn, f.company.id, None, None).expect("statistics");
    assert_eq!(stats.live, 6);
    assert_eq!(stats.cancelled, 1);
    assert_eq!(
        stats.total(),
        7,
        "the void is still a voucher that was written"
    );
    assert_eq!(stats.amount(), 61_160_000, "the sale's 41,300.00 comes out");
    assert_eq!(stats.entries, live_lines(&f), "a void writes no lines");

    let sale_row = stats
        .kinds
        .iter()
        .find(|tally| tally.kind == VoucherType::Sale)
        .expect("the sale keeps its row");
    assert_eq!(sale_row.live, 0);
    assert_eq!(sale_row.cancelled, 1);
    assert_eq!(sale_row.amount, 0, "a void moves no rupees");

    let busiest = stats.busiest.expect("a busiest day");
    assert_eq!(
        busiest.vouchers, 6,
        "a cancelled voucher is not work that stands"
    );
    assert_eq!(busiest.amount, 61_160_000);
}

#[test]
fn the_window_narrows_the_count_and_not_the_masters() {
    let f = fixture();
    seed_demo(&f);
    sale_on(&f, 100_000, LATER);

    let all = reports::statistics(&f.conn, f.company.id, None, None).expect("statistics");
    assert_eq!(all.live, 8);
    assert_eq!(all.days_worked, 2);
    assert_eq!(all.first_day.as_deref(), Some(FY_START));
    assert_eq!(all.last_day.as_deref(), Some(LATER));

    let later =
        reports::statistics(&f.conn, f.company.id, Some(LATER), Some(LATER)).expect("statistics");
    assert_eq!(later.live, 1);
    assert_eq!(later.amount(), 118_000, "1,000.00 + 18% GST");
    assert_eq!(later.days_worked, 1);
    assert_eq!(later.first_day.as_deref(), Some(LATER));
    assert_eq!(later.last_day.as_deref(), Some(LATER));
    assert_eq!(later.kinds.len(), 1, "only the sale did anything that day");
    assert_eq!(later.kinds[0].kind, VoucherType::Sale);

    // The masters are the shop's, not the month's.
    assert_eq!(later.ledgers, all.ledgers);
    assert_eq!(later.groups, all.groups);
    assert_eq!(later.items, all.items);
}

#[test]
fn an_empty_file_still_counts_its_masters() {
    let f = fixture();

    let stats = reports::statistics(&f.conn, f.company.id, None, None).expect("statistics");
    assert!(stats.is_empty());
    assert_eq!(stats.live, 0);
    assert_eq!(stats.cancelled, 0);
    assert_eq!(stats.kinds.len(), 0, "a kind nobody used has no row");
    assert_eq!(stats.amount(), 0);
    assert_eq!(stats.entries, 0);
    assert_eq!(stats.days_worked, 0);
    assert!(stats.first_day.is_none() && stats.last_day.is_none());
    assert!(stats.busiest.is_none());
    assert!(stats.ledgers > 0, "a fresh company comes with its chart");
    assert!(stats.groups > 0);

    // A ledger moves the count; a retired item moves the retired count.
    ledger::create(
        &f.conn,
        f.company.id,
        &NewLedger::new("Freight", "Direct Expenses"),
    )
    .expect("ledger");
    assert_eq!(
        reports::statistics(&f.conn, f.company.id, None, None)
            .expect("statistics")
            .ledgers,
        stats.ledgers + 1
    );

    let item = an_item(&f);
    let counted = reports::statistics(&f.conn, f.company.id, None, None).expect("statistics");
    assert_eq!(counted.items, 1);
    assert_eq!(counted.retired_items, 0);

    items::update(
        &f.conn,
        item,
        &items::ItemUpdate {
            is_active: Some(false),
            ..Default::default()
        },
    )
    .expect("retire");
    let retired = reports::statistics(&f.conn, f.company.id, None, None).expect("statistics");
    assert_eq!(retired.items, 1, "a retired item is still on the master");
    assert_eq!(retired.retired_items, 1);
}

#[test]
fn a_document_is_counted_and_moves_no_rupees() {
    let f = fixture();
    seed_demo(&f);
    an_item(&f);

    voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::SalesOrder,
            party: "Ram Traders",
            date: Some(LATER),
            narration: "Sugar for the shop",
            number: None,
        },
        &[NewLine::new("Sugar 1kg", 2_000, 4_500)],
    )
    .expect("order");

    let stats = reports::statistics(&f.conn, f.company.id, None, None).expect("statistics");
    assert_eq!(stats.live, 8, "the paper was pushed, so it is counted");
    let order = stats
        .kinds
        .iter()
        .find(|tally| tally.kind == VoucherType::SalesOrder)
        .expect("a document has a row too");
    assert_eq!(order.live, 1);
    assert_eq!(order.cancelled, 0);
    assert_eq!(order.amount, 0, "an order moves no money");
    assert_eq!(
        stats.amount(),
        65_290_000,
        "and adds nothing to the rupees the shop moved"
    );
    assert_eq!(stats.days_worked, 2, "it did happen on a day");
}

#[test]
fn a_tie_for_the_busiest_day_goes_to_the_earlier_one() {
    let f = fixture();
    sale_on(&f, 100_000, LATER);
    sale_on(&f, 100_000, FY_START);

    let stats = reports::statistics(&f.conn, f.company.id, None, None).expect("statistics");
    assert_eq!(stats.days_worked, 2);
    let busiest = stats.busiest.expect("a busiest day");
    assert_eq!(
        busiest.date, FY_START,
        "one voucher each: the earlier day wins"
    );
    assert_eq!(busiest.vouchers, 1);
    assert_eq!(busiest.amount, 118_000);

    // A second voucher on the later day settles it the other way.
    sale_on(&f, 100_000, LATER);
    let stats = reports::statistics(&f.conn, f.company.id, None, None).expect("statistics");
    let busiest = stats.busiest.expect("a busiest day");
    assert_eq!(busiest.date, LATER);
    assert_eq!(busiest.vouchers, 2);
    assert_eq!(busiest.amount, 236_000);
}

#[test]
fn the_counts_are_a_report_like_any_other() {
    let f = fixture();
    seed_demo(&f);

    assert_eq!(ReportKind::Statistics.name(), "statistics");
    assert_eq!(
        ReportKind::parse("statistics"),
        Some(ReportKind::Statistics),
        "the picker reads it back"
    );

    let request = ReportRequest {
        kind: ReportKind::Statistics,
        ..Default::default()
    };
    let report = export::build(&f.conn, &f.company, &request).expect("statistics report");
    assert_eq!(report.kind(), "statistics");
    match &report {
        Report::Statistics(stats) => assert_eq!(stats.live, 7),
        other => panic!("asked for statistics, got {}", other.kind()),
    }

    let csv = report.to_csv();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "Section,Name,On,Live,Cancelled,Amount");
    assert!(csv.contains("Masters,Ledgers,,"), "{csv}");
    assert!(csv.contains("Vouchers,sale,,1,0,41300.00"), "{csv}");
    assert!(csv.contains("Vouchers,journal,,2,0,508000.00"), "{csv}");
    assert!(csv.contains("Totals,Live,,7,,"), "{csv}");
    assert!(csv.contains("Totals,Days worked,,1,,"), "{csv}");
    assert!(
        csv.contains("Totals,Busiest day,2026-04-01,7,,652900.00"),
        "{csv}"
    );
    assert!(csv.contains("Totals,First day,2026-04-01,,,"), "{csv}");

    let json = report.to_json().expect("json");
    assert!(json.contains("statistics"), "{json}");
    assert!(json.contains("busiest"), "{json}");
}
