//! The documents: an order each way, and the delivery challan.
//!
//! F3b. A document names goods and a party and posts **no money** -- an order asks for the
//! goods, a challan sends them out before the bill is written. These tests hold the three
//! promises apart: an order must never touch the shelf, a challan must move it exactly once,
//! and a challan that has been billed must hand its movement to the bill so the goods are not
//! taken off twice. The rules are recorded in `docs/order-scope.md`.

mod common;

use bookself_core::company::{self, BillDetails};
use bookself_core::db;
use bookself_core::items::{self, NewItem};
use bookself_core::stock::{self, NewLine};
use bookself_core::voucher::{self, DocumentInput, NewVoucher, SaleInput};
use bookself_core::VoucherType;
use common::{fixture, Fixture, FY_START, LATER};

/// One item on the shelf: 100 kg of sugar at 45.00, so a challan has something to take out.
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

fn sugar() -> NewLine<'static> {
    NewLine::new("Sugar 1kg", 2_000, 4_500)
}

#[test]
fn an_order_holds_the_goods_and_posts_no_money() {
    let f = fixture();
    an_item(&f);
    let posted = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::SalesOrder,
            party: "Ram Traders",
            date: Some(FY_START),
            narration: "Sugar for the shop",
            number: None,
        },
        &[sugar()],
    )
    .expect("order");

    assert_eq!(posted.voucher.voucher_type, VoucherType::SalesOrder);
    assert!(
        posted.voucher.entries.is_empty(),
        "an order posts no ledger legs at all"
    );
    assert_eq!(posted.voucher.party.as_deref(), Some("Ram Traders"));
    let lines = stock::lines_of(&f.conn, posted.voucher.id).expect("lines");
    assert_eq!(lines.len(), 1, "the goods are on the paper");
    assert_eq!(lines[0].amount, 9_000, "2 kg at 45.00");
}

#[test]
fn an_order_does_not_move_the_shelf() {
    let f = fixture();
    let item = an_item(&f);
    let before = stock::position(&f.conn, item).expect("position");
    voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::SalesOrder,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("order");
    let after = stock::position(&f.conn, item).expect("position");
    assert_eq!(
        before.qty, after.qty,
        "an order asks; it does not move goods"
    );
    assert_eq!(before.value, after.value);
}

#[test]
fn a_challan_takes_the_goods_out_and_posts_no_money() {
    let f = fixture();
    let item = an_item(&f);
    let posted = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("challan");

    assert!(
        posted.voucher.entries.is_empty(),
        "a challan carries goods, not money"
    );
    let after = stock::position(&f.conn, item).expect("position");
    assert_eq!(after.qty, 98_000, "2 kg left the shop");
    assert_eq!(after.out_qty, 2_000);
}

#[test]
fn a_document_needs_goods_on_it() {
    let f = fixture();
    an_item(&f);
    let error = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[],
    )
    .expect_err("no goods");
    assert!(
        error.to_string().contains("at least one item line"),
        "{error}"
    );
}

#[test]
fn a_document_needs_a_party() {
    let f = fixture();
    an_item(&f);
    let error = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::SalesOrder,
            party: "   ",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect_err("no party");
    assert!(
        error.to_string().contains("party name is required"),
        "{error}"
    );
}

#[test]
fn a_money_voucher_cannot_be_posted_as_a_document() {
    let f = fixture();
    an_item(&f);
    let error = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::Sale,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect_err("a sale is not a document");
    assert!(error.to_string().contains("is a money voucher"), "{error}");
}

#[test]
fn a_money_voucher_still_needs_two_legs() {
    // The rule the documents are exempt from is not weakened for anybody else.
    let f = fixture();
    let error = voucher::post(
        &f.conn,
        &f.company,
        &NewVoucher {
            kind: VoucherType::Sale,
            date: Some(FY_START),
            narration: "",
            number: None,
            lines: Vec::new(),
        },
    )
    .expect_err("a sale with no legs");
    assert!(error.to_string().contains("at least two lines"), "{error}");
}

#[test]
fn every_document_has_its_own_number_series() {
    let f = fixture();
    an_item(&f);
    let order = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::SalesOrder,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("sales order");
    let purchase_order = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::PurchaseOrder,
            party: "Shri Ganesh Kirana",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("purchase order");
    let challan = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("challan");

    assert_eq!(order.voucher.number, "SO-0001");
    assert_eq!(purchase_order.voucher.number, "PO-0001");
    assert_eq!(challan.voucher.number, "DC-0001");
}

#[test]
fn a_cancelled_challan_puts_the_goods_back() {
    let f = fixture();
    let item = an_item(&f);
    let posted = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("challan");
    assert_eq!(
        stock::position(&f.conn, item).expect("position").qty,
        98_000
    );

    voucher::cancel(&f.conn, posted.voucher.id, "goods came back on the tempo").expect("cancel");
    assert_eq!(
        stock::position(&f.conn, item).expect("position").qty,
        100_000,
        "a cancelled challan is not a movement"
    );
}

#[test]
fn a_billed_challan_hands_the_movement_to_the_bill() {
    let f = fixture();
    let item = an_item(&f);
    let challan = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("challan");
    assert_eq!(
        stock::position(&f.conn, item).expect("position").qty,
        98_000
    );

    // The bill that bills it is a sale of the same goods.
    let sale = voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 9_000,
            gst_rate_bp: 1800,
            date: Some(LATER),
            ..SaleInput::default()
        },
        &[sugar()],
    )
    .expect("sale");

    let billed = voucher::mark_billed(
        &f.conn,
        f.company.id,
        challan.voucher.id,
        &sale.voucher.number,
    )
    .expect("billed");
    assert_eq!(billed.billed_as.as_deref(), Some("SAL-0001"));

    let after = stock::position(&f.conn, item).expect("position");
    assert_eq!(
        after.qty, 98_000,
        "the goods left once: on the challan, then handed to the bill"
    );
}

#[test]
fn a_billed_challan_cannot_be_billed_twice() {
    let f = fixture();
    an_item(&f);
    let challan = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("challan");
    let sale = voucher::sale_with_items(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 9_000,
            gst_rate_bp: 1800,
            date: Some(LATER),
            ..SaleInput::default()
        },
        &[sugar()],
    )
    .expect("sale");
    voucher::mark_billed(
        &f.conn,
        f.company.id,
        challan.voucher.id,
        &sale.voucher.number,
    )
    .expect("first bill");

    let error = voucher::mark_billed(
        &f.conn,
        f.company.id,
        challan.voucher.id,
        &sale.voucher.number,
    )
    .expect_err("already billed");
    assert!(error.to_string().contains("already billed as"), "{error}");
}

#[test]
fn a_sale_cannot_bill_a_challan_that_is_not_one() {
    let f = fixture();
    an_item(&f);
    let sale = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 9_000,
            gst_rate_bp: 0,
            date: Some(FY_START),
            ..SaleInput::default()
        },
    )
    .expect("sale");
    let error = voucher::mark_billed(&f.conn, f.company.id, sale.voucher.id, "SAL-0001")
        .expect_err("a sale has no movement to hand over");
    assert!(
        error.to_string().contains("is not a delivery challan"),
        "{error}"
    );
}

#[test]
fn the_list_of_challans_waiting_to_be_billed_is_what_the_shop_chases() {
    let f = fixture();
    an_item(&f);
    let first = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("challan one");
    let second = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("challan two");

    let sale = voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 9_000,
            gst_rate_bp: 0,
            date: Some(LATER),
            ..SaleInput::default()
        },
    )
    .expect("sale");
    voucher::mark_billed(
        &f.conn,
        f.company.id,
        first.voucher.id,
        &sale.voucher.number,
    )
    .expect("billed");

    let waiting = voucher::unbilled_challans(&f.conn, f.company.id).expect("list");
    assert_eq!(waiting.len(), 1, "one of the two has been billed");
    assert_eq!(waiting[0].number, second.voucher.number);
}

#[test]
fn a_books_file_from_before_the_documents_opens() {
    // A 0.8.0 books file: the voucher table without the three kinds and without the two
    // columns, and a sale already in it. The rebuild has to keep the sale and let a challan
    // be posted afterwards.
    let f = fixture();
    an_item(&f);
    voucher::sale(
        &f.conn,
        &f.company,
        &SaleInput {
            party: "Ram Traders",
            taxable: 9_000,
            gst_rate_bp: 1800,
            date: Some(FY_START),
            ..SaleInput::default()
        },
    )
    .expect("sale before the upgrade");

    let path = f.dir.path().join("test.db");
    f.conn
        .execute_batch(
            "PRAGMA foreign_keys = OFF;
             CREATE TABLE voucher_old (
                 id              INTEGER PRIMARY KEY,
                 company_id      INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
                 voucher_type    TEXT    NOT NULL CHECK (voucher_type IN (
                                     'sale','purchase','payment','receipt','contra','journal',
                                     'credit_note','debit_note')),
                 number          TEXT    NOT NULL,
                 date            TEXT    NOT NULL,
                 narration       TEXT    NOT NULL DEFAULT '',
                 created_at      TEXT    NOT NULL,
                 cancelled_at    TEXT,
                 cancel_reason   TEXT,
                 discount_paise  INTEGER NOT NULL DEFAULT 0,
                 round_off_paise INTEGER NOT NULL DEFAULT 0,
                 UNIQUE (company_id, voucher_type, number)
             );
             INSERT INTO voucher_old
                 (id, company_id, voucher_type, number, date, narration, created_at,
                  cancelled_at, cancel_reason, discount_paise, round_off_paise)
             SELECT id, company_id, voucher_type, number, date, narration, created_at,
                    cancelled_at, cancel_reason, discount_paise, round_off_paise
             FROM voucher;
             DROP TABLE voucher;
             ALTER TABLE voucher_old RENAME TO voucher;
             PRAGMA user_version = 6;
             PRAGMA foreign_keys = ON;",
        )
        .expect("wind the file back to 0.8.0");
    // The fixture owns the folder: take it apart by hand so the file outlives the connection.
    let Fixture { dir, conn, .. } = f;
    drop(conn);

    let conn = db::init(&path).expect("open the older file");
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("version");
    assert_eq!(version, db::SCHEMA_VERSION, "the file is carried forward");

    let kept = voucher::get_by_number(&conn, 1, "SAL-0001").expect("the sale survived");
    assert_eq!(kept.voucher_type, VoucherType::Sale);
    assert_eq!(kept.entries.len(), 4, "its legs came across");
    assert!(kept.party.is_none(), "a money voucher has no party column");

    let challan = voucher::document(
        &conn,
        &company::get_by_id(&conn, 1).expect("company"),
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[NewLine::new("Sugar 1kg", 2_000, 4_500)],
    )
    .expect("a challan after the upgrade");
    assert_eq!(challan.voucher.number, "DC-0001");
    drop(dir);
}

#[test]
fn the_shop_still_tells_the_doctor_the_truth() {
    // The doctor's "every voucher has two lines" check must not cry about documents.
    let f = fixture();
    an_item(&f);
    voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("challan");

    let report = bookself_core::integrity::doctor(&f.conn, Some(f.company.id)).expect("doctor");
    let lines = report
        .checks
        .iter()
        .find(|check| check.name == "Voucher lines")
        .expect("the check is there");
    assert!(lines.ok, "{:?}", lines.detail);
}

#[test]
fn a_document_is_not_a_bill() {
    // The bill reader answers for the four kinds that have a bill. A challan says so.
    let f = fixture();
    an_item(&f);
    let challan = voucher::document(
        &f.conn,
        &f.company,
        &DocumentInput {
            kind: VoucherType::DeliveryChallan,
            party: "Ram Traders",
            date: Some(FY_START),
            ..DocumentInput::default()
        },
        &[sugar()],
    )
    .expect("challan");
    let error = bookself_core::bill::Bill::build(&f.conn, &f.company, challan.voucher.id)
        .expect_err("no bill from a challan yet");
    assert!(error.to_string().contains("no bill to print"), "{error}");
}

#[test]
fn the_shop_details_are_still_where_the_bill_expects_them() {
    // A guard against the table rebuild: the columns beside `voucher` must survive it.
    let f = fixture();
    company::update_bill_details(
        &f.conn,
        f.company.id,
        &BillDetails {
            address: Some("12, Johari Bazar"),
            phone: Some("98290 12345"),
            email: None,
            bill_footer: None,
        },
    )
    .expect("shop details");
    let path = f.dir.path().join("test.db");
    let Fixture { dir, conn, .. } = f;
    drop(conn);
    let conn = db::init(&path).expect("reopen");
    let shop = company::get_by_id(&conn, 1).expect("company");
    assert_eq!(shop.address.as_deref(), Some("12, Johari Bazar"));
    drop(dir);
}
