//! The party-wise sale and purchase register (m115): who bought, how many bills, how much.
//!
//! The figure on a party's row has to be the money that party's bills moved, and the rows have to
//! add up to the total at the foot -- so what is held here is the arithmetic, the cancelled bill
//! that is on the list and out of the money, the window, and the bill that names no party at all.

mod common;

use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::models::{Side, VoucherType};
use bookself_core::voucher::{self, Line, NewVoucher, SaleInput};
use bookself_core::{ledger, money};
use common::{fixture, seed_demo, Fixture, LATER};

/// The sale register read party by party, over the whole book.
fn sales(
    f: &Fixture,
    from: Option<&str>,
    to: Option<&str>,
) -> bookself_core::reports::PartyRegister {
    bookself_core::reports::party_register(&f.conn, f.company.id, VoucherType::Sale, from, to)
        .expect("the party-wise sale register")
}

#[test]
fn a_sale_register_party_wise_totals_the_party() {
    let f = fixture();
    seed_demo(&f);

    let register = sales(&f, None, None);
    assert_eq!(register.rows.len(), 1, "one debtor, one row: {register:?}");
    let row = &register.rows[0];
    assert_eq!(row.party, "Ram Traders");
    assert_eq!(row.vouchers, 1);
    assert_eq!(row.cancelled, 0);
    // 35,000 of goods and 18% GST on them, which is what the bill came to.
    assert_eq!(row.amount, 4_130_000, "35,000 + 6,300 GST in paise");
    assert_eq!(register.total, row.amount, "the foot is the rows added up");
    assert_eq!(register.unattributed, 0, "every sale here named a party");
}

#[test]
fn a_cancelled_bill_is_on_the_party_row_and_out_of_the_money() {
    let f = fixture();
    seed_demo(&f);

    let posted = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: money::parse_amount("12000").unwrap(),
            gst_rate_bp: 1800,
            date: Some(LATER),
            narration: "Goods sold on credit",
            ..Default::default()
        },
    )
    .expect("sale");

    let before = sales(&f, None, None);
    let row = before
        .rows
        .iter()
        .find(|row| row.party == "Ram Traders")
        .expect("the party");
    assert_eq!(row.vouchers, 2);
    assert_eq!(before.count(), 2);

    voucher::cancel(&f.conn, posted.voucher.id, "wrong party").expect("cancel");

    let after = sales(&f, None, None);
    let row = after
        .rows
        .iter()
        .find(|row| row.party == "Ram Traders")
        .expect("the party is still there");
    assert_eq!(row.vouchers, 1, "a cancelled bill is not a live bill");
    assert_eq!(row.cancelled, 1, "and it is still on the list");
    assert_eq!(row.amount, 4_130_000, "the money it moved came back out");
    assert_eq!(after.total, 4_130_000, "so did the foot");
    assert_eq!(after.count(), 2, "the count still says two bills");
}

#[test]
fn the_window_narrows_the_party_wise_register() {
    let f = fixture();
    seed_demo(&f);
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: money::parse_amount("1000").unwrap(),
            gst_rate_bp: 1800,
            date: Some(LATER),
            narration: "Goods sold on credit",
            ..Default::default()
        },
    )
    .expect("sale");

    let whole = sales(&f, None, None);
    assert_eq!(whole.rows[0].vouchers, 2);

    let later = sales(&f, Some(LATER), Some(LATER));
    assert_eq!(later.rows[0].vouchers, 1, "only the bill written that day");
    assert_eq!(later.total, 118_000, "1,000 + 180 GST");
}

#[test]
fn a_bill_that_names_no_party_is_counted_and_not_dropped() {
    let f = fixture();
    seed_demo(&f);

    // A sale written against cash instead of a debtor: money moved, no party did. The kind's own
    // register has it; the party-wise one cannot file it under anybody, so it says so.
    let cash = ledger::get(&f.conn, f.company.id, "Cash").expect("cash ledger");
    let counterpart = ledger::list(&f.conn, f.company.id, Some("Sales Accounts"))
        .expect("the sales accounts")
        .into_iter()
        .next()
        .expect("a sales account");
    voucher::post(
        &f.conn,
        &f.company,
        &NewVoucher {
            kind: VoucherType::Sale,
            date: Some(LATER),
            narration: "Cash sale",
            number: None,
            lines: vec![
                Line {
                    ledger_id: cash.id,
                    side: Side::Debit,
                    amount: 5_000,
                },
                Line {
                    ledger_id: counterpart.id,
                    side: Side::Credit,
                    amount: 5_000,
                },
            ],
        },
    )
    .expect("the cash sale");

    let register = sales(&f, None, None);
    assert_eq!(
        register.unattributed, 1,
        "the cash sale is counted as having no party: {register:?}"
    );
    assert_eq!(
        register.rows.len(),
        1,
        "and it did not invent a party for it"
    );
    let credited: i64 = register.rows.iter().map(|row| row.amount).sum();
    assert_eq!(credited, register.total);
    assert_eq!(register.total, 4_130_000, "the cash sale is in no row");
}

#[test]
fn the_party_wise_register_is_a_report_like_any_other() {
    let f = fixture();
    seed_demo(&f);

    let request = ReportRequest {
        kind: ReportKind::RegisterSaleByParty,
        date_from: None,
        date_to: None,
        ..Default::default()
    };
    let report: Report = export::build(&f.conn, &f.company, &request).expect("the report");
    assert_eq!(report.kind(), "sale_register_by_party");

    let csv = report.to_csv();
    assert!(
        csv.starts_with("Party,Bills,Cancelled,Amount"),
        "got: {csv}"
    );
    assert!(csv.contains("Ram Traders"), "got: {csv}");
    assert!(csv.contains("Total"), "got: {csv}");

    let json = report.to_json().expect("the json");
    assert!(json.contains("\"total\""), "got: {json}");

    // And the purchase side is the same report with the other column of the chart.
    let purchases = ReportRequest {
        kind: ReportKind::RegisterPurchaseByParty,
        ..Default::default()
    };
    let report = export::build(&f.conn, &f.company, &purchases).expect("the purchase report");
    assert_eq!(report.kind(), "purchase_register_by_party");
    assert!(report.to_csv().contains("Shyam Supplies"));
}

#[test]
fn a_kind_with_no_party_is_refused() {
    let f = fixture();
    seed_demo(&f);

    let refused = bookself_core::reports::party_register(
        &f.conn,
        f.company.id,
        VoucherType::Payment,
        None,
        None,
    );
    assert!(refused.is_err(), "a payment names no party to group by");
}
