//! A register: one kind of voucher, one window, one total.
//!
//! What must hold:
//! 1. A register holds **one** kind of voucher and nothing else, oldest first.
//! 2. The total is the total of the vouchers that still stand.
//! 3. A cancelled voucher is **on the list, marked, and out of the total** -- the register is
//!    where a voided voucher is still visible; every other report ignores it.
//! 4. The party is the line's particulars where there is a party to name, and the two legs
//!    where there is not, so no line is an empty row with an amount beside it.
//! 5. A blank date is "no window"; a wrong date is an error, not the year zero.
//! 6. A document has no register, and asking is refused in words rather than answered with an
//!    empty list.
//! 7. The register reaches the window and the file through the same `Report` seam as every
//!    other report, with its own name (`sale_register`) and the foot the screen shows.

mod common;

use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::models::VoucherType;
use bookself_core::reports::{self, Register};
use bookself_core::voucher::{self, SaleInput};
use common::{fixture, seed_demo, Fixture, FY_START, LATER};

/// The register of one kind, over one window.
fn of(f: &Fixture, kind: VoucherType, from: Option<&str>, to: Option<&str>) -> Register {
    reports::register(&f.conn, f.company.id, kind, from, to).expect("register")
}

/// Post a sale of `taxable` paise to Ram Traders and hand back its id.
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

#[test]
fn a_register_lists_one_kind_and_totals_it() {
    let f = fixture();
    seed_demo(&f);

    let sale = of(&f, VoucherType::Sale, None, None);
    assert_eq!(sale.voucher_type, VoucherType::Sale);
    assert_eq!(sale.count(), 1, "the fixture posted one sale");
    assert_eq!(sale.live(), 1);
    assert_eq!(sale.cancelled_count, 0);
    assert_eq!(sale.total, 4_130_000, "35,000.00 + 18% GST");
    assert_eq!(sale.name(), "sale_register");
    assert!(sale.from.is_none() && sale.to.is_none(), "no window given");

    let line = &sale.rows[0];
    assert_eq!(line.date, FY_START);
    assert!(
        !line.number.is_empty(),
        "a register line carries its number"
    );
    assert_eq!(line.narration, "Goods sold on credit");
    assert_eq!(line.amount, 4_130_000);
    assert!(!line.cancelled);

    // One kind means one kind: the payment the fixture also posted is not in here.
    let payment = of(&f, VoucherType::Payment, None, None);
    assert_eq!(payment.count(), 1);
    assert_eq!(payment.total, 1_000_000, "10,000.00 paid to the supplier");
    assert_ne!(payment.rows[0].number, line.number);
}

#[test]
fn the_party_is_the_particulars_and_a_transfer_names_both_legs() {
    let f = fixture();
    seed_demo(&f);

    // A bill's party: the debtor it was billed to, the creditor it was billed by.
    assert_eq!(
        of(&f, VoucherType::Sale, None, None).rows[0].particulars,
        "Ram Traders"
    );
    assert_eq!(
        of(&f, VoucherType::Purchase, None, None).rows[0].particulars,
        "Shyam Supplies"
    );

    // A money voucher has no party field, so the line names the two accounts it moved
    // between -- an empty particulars column beside a figure is a line nobody can check.
    let receipt = of(&f, VoucherType::Receipt, None, None);
    let line = &receipt.rows[0];
    assert!(line.particulars.contains(" / "), "{}", line.particulars);
    assert!(line.particulars.contains("Bank"), "{}", line.particulars);
    assert!(
        line.particulars.contains("Ram Traders"),
        "{}",
        line.particulars
    );

    // A journal register holds both of the fixture's journals.
    let journal = of(&f, VoucherType::Journal, None, None);
    assert_eq!(journal.count(), 2);
    assert_eq!(
        journal.total, 50_800_000,
        "capital 5,00,000.00 + rent 8,000.00"
    );
    for row in &journal.rows {
        assert!(row.particulars.contains(" / "), "{}", row.particulars);
    }
}

#[test]
fn a_cancelled_voucher_is_on_the_list_and_out_of_the_total() {
    let f = fixture();
    seed_demo(&f);
    let before = of(&f, VoucherType::Sale, None, None);
    assert_eq!(before.total, 4_130_000);

    let old = sale_on(&f, 100_000, FY_START);
    voucher::cancel(&f.conn, old, "duplicate bill").expect("cancel");

    let after = of(&f, VoucherType::Sale, None, None);
    assert_eq!(after.count(), 2, "the void is still on the register");
    assert_eq!(after.cancelled_count, 1);
    assert_eq!(after.live(), 1);
    assert_eq!(after.total, 4_130_000, "only the live sale counts");
    assert_eq!(
        after.rows.iter().filter(|row| row.cancelled).count(),
        1,
        "one struck-through line"
    );
    // Oldest first, and the void keeps the figure it was posted with.
    assert_eq!(after.rows[0].amount, 4_130_000);
    assert!(after.rows[1].cancelled);
    assert_eq!(after.rows[1].amount, 118_000, "1,000.00 + 18% GST");
}

#[test]
fn the_window_narrows_the_register() {
    let f = fixture();
    seed_demo(&f);
    sale_on(&f, 100_000, LATER);

    let all = of(&f, VoucherType::Sale, None, None);
    assert_eq!(all.count(), 2);
    assert_eq!(all.total, 4_248_000, "41,300.00 + 1,180.00");

    let later = of(&f, VoucherType::Sale, Some(LATER), Some(LATER));
    assert_eq!(later.count(), 1);
    assert_eq!(later.total, 118_000);
    assert_eq!(later.from.as_deref(), Some(LATER));
    assert_eq!(later.to.as_deref(), Some(LATER));

    let first_day = of(&f, VoucherType::Sale, Some(FY_START), Some(FY_START));
    assert_eq!(first_day.count(), 1);
    assert_eq!(first_day.total, 4_130_000);

    // One end of the window is enough: everything on or after LATER.
    let tail = of(&f, VoucherType::Sale, Some(LATER), None);
    assert_eq!(tail.count(), 1);
}

#[test]
fn an_empty_register_is_empty_not_an_error() {
    let f = fixture();

    let contra = of(&f, VoucherType::Contra, None, None);
    assert!(contra.is_empty());
    assert_eq!(contra.count(), 0);
    assert_eq!(contra.live(), 0);
    assert_eq!(contra.cancelled_count, 0);
    assert_eq!(contra.total, 0);
}

#[test]
fn a_document_has_no_register() {
    let f = fixture();
    for kind in [
        VoucherType::SalesOrder,
        VoucherType::PurchaseOrder,
        VoucherType::DeliveryChallan,
    ] {
        let error = reports::register(&f.conn, f.company.id, kind, None, None)
            .expect_err("a document has no money register");
        let text = error.to_string();
        assert!(text.contains("document"), "{}: {text}", kind.as_str());
        // The fallback name keeps the file-and-json shape honest for callers that do not
        // post: it is the shop's documents screen, not a money register.
        assert_eq!(reports::register_name(kind), "document_register");
    }
    assert!(!reports::REGISTER_KINDS.contains(&VoucherType::SalesOrder));
    assert_eq!(reports::REGISTER_KINDS.len(), 8);
}

#[test]
fn a_blank_date_is_no_window_and_a_wrong_one_is_refused() {
    let f = fixture();
    seed_demo(&f);

    let blank = of(&f, VoucherType::Sale, Some("  "), Some(""));
    assert_eq!(blank.count(), 1, "a blank box is not a date");
    assert!(blank.from.is_none() && blank.to.is_none());

    let error = reports::register(
        &f.conn,
        f.company.id,
        VoucherType::Sale,
        Some("2026-13-01"),
        None,
    )
    .expect_err("13 is not a month");
    assert!(error.to_string().contains("invalid date"), "{error}");

    let error = reports::register(
        &f.conn,
        f.company.id,
        VoucherType::Sale,
        None,
        Some("15-12-2026"),
    )
    .expect_err("the engine reads YYYY-MM-DD");
    assert!(error.to_string().contains("invalid date"), "{error}");
}

#[test]
fn the_register_is_a_report_like_any_other() {
    let f = fixture();
    seed_demo(&f);
    let old = sale_on(&f, 100_000, LATER);
    voucher::cancel(&f.conn, old, "wrong party").expect("cancel");

    // The name a picker, a file and a JSON envelope all use.
    assert_eq!(ReportKind::RegisterSale.name(), "sale_register");
    assert_eq!(
        ReportKind::RegisterSale.name(),
        reports::register_name(VoucherType::Sale)
    );
    assert_eq!(ReportKind::RegisterSale.register(), Some(VoucherType::Sale));
    assert_eq!(ReportKind::TrialBalance.register(), None);
    assert_eq!(ReportKind::REGISTERS.len(), 8);

    let request = ReportRequest {
        kind: ReportKind::RegisterSale,
        date_from: None,
        date_to: None,
        ..Default::default()
    };
    let report = export::build(&f.conn, &f.company, &request).expect("register report");
    let register = match &report {
        Report::Register(register) => register,
        other => panic!("asked for a register, got {}", other.kind()),
    };
    assert_eq!(report.kind(), "sale_register");
    assert_eq!(register.count(), 2);
    assert_eq!(register.total, 4_130_000);

    let csv = report.to_csv();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines[0], "Date,Voucher,Particulars,Narration,Amount,Status",
        "the header the screen's columns match"
    );
    assert_eq!(lines.len(), 4, "header, two lines, the total");
    assert!(lines[1].contains("live"), "{}", lines[1]);
    assert!(lines[2].contains("cancelled"), "{}", lines[2]);
    let foot = lines[3];
    assert!(foot.starts_with("Total,"), "{foot}");
    assert!(foot.contains("1 live of 2"), "{foot}");
    assert!(foot.contains("41300.00"), "{foot}");

    let json = report.to_json().expect("json");
    assert!(json.contains("sale_register"), "{json}");
    assert!(json.contains("cancelled"), "{json}");
}
