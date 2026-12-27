//! GSTR-3B for one month, as a worksheet keyed by the portal's own table numbers.
//!
//! GSTR-3B is filled in on the portal, not uploaded from a file, so there is no JSON here
//! worth pretending to match. What this module produces is the numbers, labelled with the
//! table each one belongs in, so the bookkeeper can read them across without doing any
//! arithmetic of their own.
//!
//! Only four tables are filled:
//!
//! * **3.1(a)** outward taxable supplies, rate by rate,
//! * **3.1(c)** nil rated and exempt supplies (a 0% sale in this app),
//! * **3.2** inter-state supplies to unregistered buyers, state by state,
//! * **4A(5)** all other ITC -- the input tax legs of the month's purchases, less any debit
//!   note.
//!
//! Everything else is left blank on purpose: reversals (4B), reverse charge (3.1(d)), the
//! payment of tax (6.1), interest and late fee all depend on judgements the books do not
//! model. The notes list says so, so nobody assumes a zero means "nothing to pay".
//!
//! The same guarantee as [`crate::gstr1`] holds: the outward tax is compared with
//! [`reports::gst_summary`] for the month, and the ITC with its input side, before anything
//! is written. A disagreement stops the export and shows both numbers.

use rusqlite::Connection;

use crate::error::{BookselfError, Result};
use crate::gstr1::{self, Period};
use crate::models::{Company, VoucherType};
use crate::reports;

/// One rate-wise row of Table 3.1(a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateRow {
    pub rate_bp: i64,
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
}

impl RateRow {
    pub fn tax(&self) -> i64 {
        self.cgst + self.sgst + self.igst
    }
}

/// One state-wise row of Table 3.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PosRow {
    pub pos: String,
    pub taxable: i64,
    pub igst: i64,
}

/// Table 4A(5): all other ITC, net of any debit note.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Itc {
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
}

impl Itc {
    pub fn tax(&self) -> i64 {
        self.cgst + self.sgst + self.igst
    }
}

/// A month's GSTR-3B worksheet.
#[derive(Debug, Clone)]
pub struct Gstr3b {
    pub gstin: String,
    pub period: Period,
    pub outward: Vec<RateRow>,
    pub nil_taxable: i64,
    pub inter_state_unregistered: Vec<PosRow>,
    pub itc: Itc,
    pub notes: Vec<String>,
}

impl Gstr3b {
    /// Outward tax of the month: the sum of Table 3.1(a).
    pub fn outward_tax(&self) -> i64 {
        self.outward.iter().map(RateRow::tax).sum()
    }

    /// What the government is owed on these four tables: 3.1 less 4A(5).
    ///
    /// Negative means the month carries a credit forward, which is a real answer and not an
    /// error.
    pub fn net_payable(&self) -> i64 {
        self.outward_tax() - self.itc.tax()
    }

    /// One line per portal table, plus the net at the end.
    pub fn to_csv(&self) -> String {
        let mut out = String::from("table,detail,rate,taxable,cgst,sgst,igst\n");
        for row in &self.outward {
            out.push_str(&format!(
                "3.1(a),outward taxable,{},{},{},{},{}\n",
                gstr1::rate_text(row.rate_bp),
                gstr1::rupees(row.taxable),
                gstr1::rupees(row.cgst),
                gstr1::rupees(row.sgst),
                gstr1::rupees(row.igst)
            ));
        }
        if self.nil_taxable != 0 {
            out.push_str(&format!(
                "3.1(c),nil rated and exempt,,{},{},{},{}\n",
                gstr1::rupees(self.nil_taxable),
                gstr1::rupees(0),
                gstr1::rupees(0),
                gstr1::rupees(0)
            ));
        }
        for row in &self.inter_state_unregistered {
            out.push_str(&format!(
                "3.2,unregistered inter-state,{},{},{},{},{}\n",
                row.pos,
                gstr1::rupees(row.taxable),
                gstr1::rupees(0),
                gstr1::rupees(0),
                gstr1::rupees(row.igst)
            ));
        }
        out.push_str(&format!(
            "4A(5),all other ITC,,{},{},{},{}\n",
            gstr1::rupees(self.itc.taxable),
            gstr1::rupees(self.itc.cgst),
            gstr1::rupees(self.itc.sgst),
            gstr1::rupees(self.itc.igst)
        ));
        out.push_str(&format!(
            "net,3.1 less 4A(5),,{},{},{},{}\n",
            gstr1::rupees(self.outward_tax()),
            gstr1::rupees(0),
            gstr1::rupees(0),
            gstr1::rupees(self.net_payable())
        ));
        out
    }
}

/// Build the month's worksheet.
pub fn build(conn: &Connection, company: &Company, period: &Period) -> Result<Gstr3b> {
    let gstin = company
        .gstin
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_uppercase)
        .ok_or_else(|| {
            BookselfError::validation(
                "a return needs the company's GSTIN: set it for the company before exporting",
            )
        })?;

    let outward_docs = gstr1::documents_of(
        conn,
        company,
        period,
        &[VoucherType::Sale, VoucherType::CreditNote],
    )?;
    let input_docs = gstr1::documents_of(
        conn,
        company,
        period,
        &[VoucherType::Purchase, VoucherType::DebitNote],
    )?;

    let mut outward: Vec<RateRow> = Vec::new();
    let mut nil_taxable = 0;
    let mut unregistered: Vec<PosRow> = Vec::new();

    for doc in &outward_docs {
        let sign = if doc.kind == VoucherType::Sale { 1 } else { -1 };
        if doc.rate_bp == 0 {
            nil_taxable += sign * doc.taxable;
            continue;
        }
        match outward.iter_mut().find(|row| row.rate_bp == doc.rate_bp) {
            Some(row) => {
                row.taxable += sign * doc.taxable;
                row.cgst += sign * doc.cgst;
                row.sgst += sign * doc.sgst;
                row.igst += sign * doc.igst;
            }
            None => outward.push(RateRow {
                rate_bp: doc.rate_bp,
                taxable: sign * doc.taxable,
                cgst: sign * doc.cgst,
                sgst: sign * doc.sgst,
                igst: sign * doc.igst,
            }),
        }
        // 3.2 is the unregistered, inter-state slice of the same supplies.
        if doc.gstin.is_none() && doc.inter_state() {
            match unregistered.iter_mut().find(|row| row.pos == doc.pos) {
                Some(row) => {
                    row.taxable += sign * doc.taxable;
                    row.igst += sign * doc.igst;
                }
                None => unregistered.push(PosRow {
                    pos: doc.pos.clone(),
                    taxable: sign * doc.taxable,
                    igst: sign * doc.igst,
                }),
            }
        }
    }
    outward.sort_by_key(|row| row.rate_bp);
    unregistered.sort_by(|left, right| left.pos.cmp(&right.pos));

    let mut itc = Itc::default();
    for doc in &input_docs {
        let sign = if doc.kind == VoucherType::Purchase {
            1
        } else {
            -1
        };
        itc.taxable += sign * doc.taxable;
        itc.cgst += sign * doc.cgst;
        itc.sgst += sign * doc.sgst;
        itc.igst += sign * doc.igst;
    }

    let mut notes = vec![
        "3.1(d) reverse charge, 4B reversals, 6.1 payment, interest and late fee are left \
         blank: the books cannot answer them."
            .to_string(),
    ];
    if nil_taxable != 0 {
        notes.push(
            "3.1(c) carries the 0% sales of the month: this app treats 0% as exempt.".to_string(),
        );
    }

    let worksheet = Gstr3b {
        gstin,
        period: *period,
        outward,
        nil_taxable,
        inter_state_unregistered: unregistered,
        itc,
        notes,
    };
    check_against_books(conn, company, &worksheet)?;
    Ok(worksheet)
}

/// The file's outward tax and ITC are the books' output tax and input tax, to the paisa.
pub fn check_against_books(conn: &Connection, company: &Company, sheet: &Gstr3b) -> Result<()> {
    if sheet.outward_tax() == 0 && sheet.itc.tax() == 0 {
        return Ok(());
    }
    let period = sheet.period;
    let summary = reports::gst_summary(conn, company, Some(&period.start()), Some(&period.end()))?;
    if summary.total_output != sheet.outward_tax() {
        return Err(BookselfError::validation(format!(
            "the worksheet and the books disagree for {}: 3.1(a) carries {} of output tax, \
             the GST summary carries {}.",
            period.label(),
            gstr1::rupees(sheet.outward_tax()),
            gstr1::rupees(summary.total_output)
        )));
    }
    if summary.total_input != sheet.itc.tax() {
        return Err(BookselfError::validation(format!(
            "the worksheet and the books disagree for {}: 4A(5) carries {} of ITC, the GST \
             summary carries {}.",
            period.label(),
            gstr1::rupees(sheet.itc.tax()),
            gstr1::rupees(summary.total_input)
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::company;
    use crate::db;
    use crate::voucher::{self, PurchaseInput, SaleInput};
    use crate::CompanyOptions;

    struct Books {
        _dir: tempfile::TempDir,
        conn: Connection,
        company: Company,
    }

    fn books() -> Books {
        let dir = tempfile::tempdir().expect("temp dir");
        let conn = db::init(&dir.path().join("books.db")).expect("books");
        let company = company::create(
            &conn,
            "Test Shop",
            &CompanyOptions {
                fiscal_year_start: Some("2026-04-01".to_string()),
                gstin: Some("08ABCDE1234F1Z5".to_string()),
                state_code: Some("08".to_string()),
            },
        )
        .expect("company");
        Books {
            _dir: dir,
            conn,
            company,
        }
    }

    fn december() -> Period {
        Period::parse("2026-12").expect("period")
    }

    fn sell(
        books: &Books,
        party: &str,
        taxable: i64,
        rate_bp: i64,
        pos: &str,
        gstin: Option<&str>,
    ) {
        voucher::sale(
            &books.conn,
            &books.company,
            &SaleInput {
                party,
                taxable,
                gst_rate_bp: rate_bp,
                place_of_supply: Some(pos),
                sales_ledger: None,
                party_gstin: gstin,
                date: Some("2026-12-05"),
                narration: "",
                number: None,
                discount: voucher::Discount::None,
                round_off: false,
            },
        )
        .expect("sale");
    }

    fn buy(books: &Books, supplier: &str, taxable: i64, rate_bp: i64, pos: &str) {
        voucher::purchase(
            &books.conn,
            &books.company,
            &PurchaseInput {
                supplier,
                taxable,
                gst_rate_bp: rate_bp,
                place_of_supply: Some(pos),
                purchase_ledger: None,
                supplier_gstin: Some("08ZZZZZ0000Z1Z5"),
                date: Some("2026-12-06"),
                narration: "",
                number: None,
                discount: voucher::Discount::None,
                round_off: false,
            },
        )
        .expect("purchase");
    }

    #[test]
    fn outward_is_rate_wise_and_agrees_with_the_gst_summary() {
        let books = books();
        sell(
            &books,
            "Ram Traders",
            10_000_000,
            1800,
            "08",
            Some("08AAAAA0000A1Z5"),
        );
        sell(
            &books,
            "Gupta Stores",
            2_000_000,
            1200,
            "29",
            Some("29BBBBB0000B1Z5"),
        );
        let sheet = build(&books.conn, &books.company, &december()).expect("gstr3b");

        // Rows come out in rate order: 12% then 18%.
        assert_eq!(sheet.outward.len(), 2);
        let twelve = &sheet.outward[0];
        assert_eq!(twelve.rate_bp, 1200);
        assert_eq!(twelve.taxable, 2_000_000);
        assert_eq!(twelve.igst, 240_000);
        assert_eq!(twelve.cgst, 0);
        let eighteen = &sheet.outward[1];
        assert_eq!(eighteen.rate_bp, 1800);
        assert_eq!(eighteen.taxable, 10_000_000);
        assert_eq!(eighteen.cgst + eighteen.sgst, 1_800_000);
        assert_eq!(eighteen.igst, 0);

        let summary = reports::gst_summary(
            &books.conn,
            &books.company,
            Some("2026-12-01"),
            Some("2026-12-31"),
        )
        .expect("summary");
        assert_eq!(sheet.outward_tax(), summary.total_output);
        assert_eq!(sheet.outward_tax(), 2_040_000);
    }

    #[test]
    fn a_purchase_is_itc_and_never_outward() {
        let books = books();
        sell(
            &books,
            "Ram Traders",
            10_000_000,
            1800,
            "08",
            Some("08AAAAA0000A1Z5"),
        );
        buy(&books, "Wholesale Mart", 5_000_000, 1800, "08");
        let sheet = build(&books.conn, &books.company, &december()).expect("gstr3b");

        assert_eq!(sheet.itc.taxable, 5_000_000);
        assert_eq!(sheet.itc.cgst, 450_000);
        assert_eq!(sheet.itc.sgst, 450_000);
        assert_eq!(sheet.itc.igst, 0);
        assert_eq!(sheet.outward_tax(), 1_800_000);
        assert_eq!(sheet.net_payable(), 1_800_000 - 900_000);
    }

    #[test]
    fn a_debit_note_takes_itc_back_out() {
        let books = books();
        buy(&books, "Wholesale Mart", 5_000_000, 1800, "08");
        voucher::debit_note(
            &books.conn,
            &books.company,
            &PurchaseInput {
                supplier: "Wholesale Mart",
                taxable: 1_000_000,
                gst_rate_bp: 1800,
                place_of_supply: Some("08"),
                purchase_ledger: None,
                supplier_gstin: Some("08ZZZZZ0000Z1Z5"),
                date: Some("2026-12-08"),
                narration: "goods returned",
                number: None,
                discount: voucher::Discount::None,
                round_off: false,
            },
        )
        .expect("debit note");

        let sheet = build(&books.conn, &books.company, &december()).expect("gstr3b");
        assert_eq!(sheet.itc.taxable, 4_000_000);
        assert_eq!(sheet.itc.tax(), 720_000);
        let summary = reports::gst_summary(
            &books.conn,
            &books.company,
            Some("2026-12-01"),
            Some("2026-12-31"),
        )
        .expect("summary");
        assert_eq!(sheet.itc.tax(), summary.total_input);
    }

    #[test]
    fn a_credit_note_takes_outward_back_out() {
        let books = books();
        sell(
            &books,
            "Ram Traders",
            10_000_000,
            1800,
            "08",
            Some("08AAAAA0000A1Z5"),
        );
        voucher::credit_note(
            &books.conn,
            &books.company,
            &SaleInput {
                party: "Ram Traders",
                taxable: 2_500_000,
                gst_rate_bp: 1800,
                place_of_supply: Some("08"),
                sales_ledger: None,
                party_gstin: Some("08AAAAA0000A1Z5"),
                date: Some("2026-12-09"),
                narration: "short supply",
                number: None,
                discount: voucher::Discount::None,
                round_off: false,
            },
        )
        .expect("credit note");

        let sheet = build(&books.conn, &books.company, &december()).expect("gstr3b");
        assert_eq!(sheet.outward.len(), 1);
        assert_eq!(sheet.outward[0].taxable, 7_500_000);
        assert_eq!(sheet.outward_tax(), 1_350_000);
        assert_eq!(sheet.net_payable(), 1_350_000);
    }

    #[test]
    fn inter_state_supplies_to_unregistered_buyers_are_table_3_2() {
        let books = books();
        sell(&books, "Cash Customer", 2_000_000, 1800, "29", None);
        sell(&books, "Local Customer", 1_000_000, 1800, "08", None);
        sell(
            &books,
            "Registered",
            3_000_000,
            1800,
            "29",
            Some("29BBBBB0000B1Z5"),
        );
        let sheet = build(&books.conn, &books.company, &december()).expect("gstr3b");

        assert_eq!(sheet.inter_state_unregistered.len(), 1);
        let row = &sheet.inter_state_unregistered[0];
        assert_eq!(row.pos, "29");
        assert_eq!(row.taxable, 2_000_000);
        assert_eq!(row.igst, 360_000);
    }

    #[test]
    fn a_zero_rate_sale_is_nil_in_3_1_c_and_not_taxable() {
        let books = books();
        sell(
            &books,
            "Ram Traders",
            1_500_000,
            0,
            "08",
            Some("08AAAAA0000A1Z5"),
        );
        let sheet = build(&books.conn, &books.company, &december()).expect("gstr3b");

        assert_eq!(sheet.nil_taxable, 1_500_000);
        assert!(sheet.outward.is_empty());
        assert_eq!(sheet.outward_tax(), 0);
        assert!(sheet
            .to_csv()
            .contains("3.1(c),nil rated and exempt,,15000.00"));
    }

    #[test]
    fn the_worksheet_refuses_without_a_gstin() {
        let dir = tempfile::tempdir().expect("temp dir");
        let conn = db::init(&dir.path().join("books.db")).expect("books");
        let company = company::create(
            &conn,
            "No GST Shop",
            &CompanyOptions {
                fiscal_year_start: Some("2026-04-01".to_string()),
                ..CompanyOptions::default()
            },
        )
        .expect("company");
        let error = build(&conn, &company, &december()).expect_err("no gstin");
        assert!(error.to_string().contains("GSTIN"), "{error}");
    }

    #[test]
    fn the_csv_lines_name_the_portal_tables() {
        let books = books();
        sell(
            &books,
            "Ram Traders",
            10_000_000,
            1800,
            "08",
            Some("08AAAAA0000A1Z5"),
        );
        buy(&books, "Wholesale Mart", 5_000_000, 1800, "08");
        let csv = build(&books.conn, &books.company, &december())
            .expect("gstr3b")
            .to_csv();

        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "table,detail,rate,taxable,cgst,sgst,igst");
        assert!(csv.contains("3.1(a),outward taxable,18,100000.00,9000.00,9000.00,0.00"));
        assert!(csv.contains("4A(5),all other ITC,,50000.00,4500.00,4500.00,0.00"));
        assert!(csv.contains("net,3.1 less 4A(5),,18000.00,0.00,0.00,9000.00"));
        assert_eq!(lines.len(), 4);
    }

    #[test]
    fn an_empty_month_has_empty_tables_and_nothing_to_pay() {
        let books = books();
        let sheet = build(&books.conn, &books.company, &december()).expect("gstr3b");
        assert!(sheet.outward.is_empty());
        assert_eq!(sheet.nil_taxable, 0);
        assert_eq!(sheet.itc, Itc::default());
        assert_eq!(sheet.net_payable(), 0);
        // The worksheet still says out loud what it did not fill in.
        assert!(!sheet.notes.is_empty());
    }
}
