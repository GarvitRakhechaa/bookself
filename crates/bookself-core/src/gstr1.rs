//! GSTR-1 for one month, in the shape the GSTN offline tool reads.
//!
//! This is a **printer, not a filer**: it writes a file, and the bookkeeper uploads it to
//! the portal. Nothing leaves the machine from here, which is why the module has no network
//! code and no HTTP client anywhere near it.
//!
//! # What the books can prove
//!
//! A sale in this app is one taxable amount plus its tax legs, so the return is built from
//! three things the books already hold exactly:
//!
//! * the **party ledger** (its GSTIN and its state code -- the place of supply),
//! * the **voucher** (number, date, and the total the party was debited with),
//! * the **tax legs** under `Duties & Taxes` (`CGST Output`, `SGST Output`, `IGST Output`).
//!
//! The rate is not guessed: [`rate_for`] tries the seven slabs the engine posts at, with the
//! same [`voucher::tax_for`] the posting used, and takes the one that reproduces the tax
//! legs to the paisa. A sale that came from a hand-written journal, at a rate that is not a
//! slab, falls back to the percentage the legs imply.
//!
//! # What it deliberately does not do
//!
//! * **Table 12 is built from the item lines**, in [`crate::hsn`]; a bill that was never
//!   itemised cannot appear in it, and the return's notes say how much of the month that
//!   is. Nothing is guessed from a bill's total.
//! * **No amendments (9A), exports (6A), advances (11A), reverse charge, TDS/TCS.**
//!   `rchrg` is `"N"` everywhere, because the books cannot express anything else.
//! * **No rounding to the rupee.** The file carries paise, because [`check_against_books`]
//!   compares it to the GST summary to the paisa; rounding would break the one guarantee
//!   this module makes.
//!
//! # The guarantee
//!
//! Before a file is handed over, the output tax in it is compared with
//! [`reports::gst_summary`] for the same month. If the two disagree the export stops and
//! says both numbers -- a return that quietly disagrees with the books is the one bug this
//! feature could not survive.

use std::collections::BTreeMap;

use rusqlite::Connection;

use crate::chart;
use crate::error::{BookselfError, Result};
use crate::hsn;
use crate::ledger;
use crate::models::{Company, Ledger, Voucher, VoucherType};
use crate::reports;
use crate::voucher::{self, VoucherFilter};

/// Table 5A starts above ₹2,50,000, tax included, and only for inter-state B2C.
const B2CL_LIMIT: i64 = 25_000_000;

/// The profile this file matches: the offline tool's GSTR-1 shape.
pub const SCHEMA_VERSION: &str = "GSTR1_1.1";

/// The document type string Table 13 uses for an invoice series.
const DOC_INVOICE: &str = "Invoices for outward supply";

// ---------------------------------------------------------------------------
// the period
// ---------------------------------------------------------------------------

/// One return period: a calendar month, named the way the portal names it.
///
/// `fp` is `MMYYYY`, which is why the parse accepts both `2026-12` (what a screen shows)
/// and `122026` (what the portal shows) -- the two are the same month and a bookkeeper will
/// type either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    pub year: i32,
    pub month: u32,
}

impl Period {
    /// A month, checked.
    pub fn new(year: i32, month: u32) -> Result<Self> {
        if !(1..=12).contains(&month) {
            return Err(BookselfError::validation(format!(
                "{month} is not a month: a return period is 1 to 12"
            )));
        }
        if !(2000..=2100).contains(&year) {
            return Err(BookselfError::validation(format!(
                "{year} is not a year this app will file for"
            )));
        }
        Ok(Self { year, month })
    }

    /// Read a month from `2026-12`, `2026-12-05`, or `122026`.
    pub fn parse(text: &str) -> Result<Self> {
        let clean = text.trim();
        let not_a_month = || {
            BookselfError::validation(format!(
                "{clean:?} is not a month: write it as 2026-12 or 122026"
            ))
        };
        if clean.is_empty() {
            return Err(not_a_month());
        }
        if let Some((year, rest)) = clean.split_once('-') {
            let month = rest.split('-').next().unwrap_or(rest);
            let year: i32 = year.parse().map_err(|_| not_a_month())?;
            let month: u32 = month.parse().map_err(|_| not_a_month())?;
            return Self::new(year, month);
        }
        if clean.len() == 6 && clean.chars().all(|c| c.is_ascii_digit()) {
            let month: u32 = clean[..2].parse().map_err(|_| not_a_month())?;
            let year: i32 = clean[2..].parse().map_err(|_| not_a_month())?;
            return Self::new(year, month);
        }
        Err(not_a_month())
    }

    /// The first day, ISO.
    pub fn start(&self) -> String {
        format!("{:04}-{:02}-01", self.year, self.month)
    }

    /// The last day, ISO -- the end is inclusive everywhere in the engine.
    pub fn end(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}",
            self.year,
            self.month,
            days_in_month(self.year, self.month)
        )
    }

    /// The portal's own name for the month: `MMYYYY`.
    pub fn fp(&self) -> String {
        format!("{:02}{:04}", self.month, self.year)
    }

    /// A name a person reads: `2026-12`.
    pub fn label(&self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }
}

/// How many days that month has, leap years included.
fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 30,
    }
}

fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

// ---------------------------------------------------------------------------
// the documents, priced
// ---------------------------------------------------------------------------

/// One invoice or note, read out of the books and priced.
///
/// `total` is what the party ledger was debited or credited with (tax included), `taxable`
/// is that less the tax legs, and `rate_bp` is the slab that reproduces the legs exactly.
#[derive(Debug, Clone)]
pub struct Document {
    /// The voucher's id, so the item lines behind this document can be read back.
    pub id: i64,
    pub kind: VoucherType,
    pub number: String,
    pub date: String,
    pub party: String,
    pub gstin: Option<String>,
    pub pos: String,
    pub total: i64,
    pub taxable: i64,
    pub rate_bp: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
    /// True for a purchase or a debit note: those carry input tax, not output.
    pub input: bool,
}

impl Document {
    pub fn tax(&self) -> i64 {
        self.cgst + self.sgst + self.igst
    }

    /// Inter-state means the tax was charged as IGST, which is exactly when the posting
    /// decided the place of supply was another state.
    pub fn inter_state(&self) -> bool {
        self.igst > 0
    }
}

/// The invoices and notes of a month, in date order.
///
/// `kinds` is the list of voucher types to read: `[Sale, CreditNote]` for GSTR-1,
/// `[Purchase, DebitNote]` for the input side of GSTR-3B.
pub fn documents_of(
    conn: &Connection,
    company: &Company,
    period: &Period,
    kinds: &[VoucherType],
) -> Result<Vec<Document>> {
    let start = period.start();
    let end = period.end();
    let ledgers = ledger_map(conn, company.id)?;
    let mut documents = Vec::new();
    for kind in kinds {
        let filter = VoucherFilter {
            kind: Some(*kind),
            date_from: Some(&start),
            date_to: Some(&end),
            limit: None,
            include_cancelled: false,
        };
        for posted in voucher::list(conn, company.id, &filter)? {
            documents.push(read_document(&posted, &ledgers, company, *kind));
        }
    }
    documents.sort_by(|left, right| {
        left.date
            .cmp(&right.date)
            .then_with(|| left.number.cmp(&right.number))
    });
    Ok(documents)
}

/// Every ledger of the company, by id: the voucher entries only carry ids and names, and
/// the group is what says whether a leg is a tax leg or the party.
fn ledger_map(conn: &Connection, company_id: i64) -> Result<BTreeMap<i64, Ledger>> {
    let mut map = BTreeMap::new();
    for ledger in ledger::list(conn, company_id, None)? {
        map.insert(ledger.id, ledger);
    }
    Ok(map)
}

/// Turn one posted voucher into a priced document.
///
/// Nothing here fails: a leg that cannot be classified is simply not counted, and the
/// document comes out with whatever the party side says. That keeps an odd hand-written
/// voucher from stopping the whole month's return -- the self-check catches anything that
/// then refuses to add up.
fn read_document(
    posted: &Voucher,
    ledgers: &BTreeMap<i64, Ledger>,
    company: &Company,
    kind: VoucherType,
) -> Document {
    let input = matches!(kind, VoucherType::Purchase | VoucherType::DebitNote);
    let wanted = if input { "input" } else { "output" };
    let mut cgst = 0;
    let mut sgst = 0;
    let mut igst = 0;
    let mut total = 0;
    let mut party = String::new();
    let mut gstin = None;
    let mut pos = None;

    for entry in &posted.entries {
        let Some(ledger) = ledgers.get(&entry.ledger_id) else {
            continue;
        };
        if ledger.group_name == chart::GROUP_DUTIES {
            let name = ledger.name.to_ascii_lowercase();
            if !name.contains(wanted) {
                continue;
            }
            if name.contains("cgst") {
                cgst += entry.amount;
            } else if name.contains("sgst") {
                sgst += entry.amount;
            } else if name.contains("igst") {
                igst += entry.amount;
            }
        } else if ledger.group_name == chart::GROUP_DEBTORS
            || ledger.group_name == chart::GROUP_CREDITORS
        {
            total += entry.amount;
            party = ledger.name.clone();
            gstin = ledger.gstin.clone();
            pos = ledger.state_code.clone();
        }
    }

    let taxable = total - (cgst + sgst + igst);
    let rate_bp = rate_for(taxable, cgst, sgst, igst);
    Document {
        id: posted.id,
        kind,
        number: posted.number.clone(),
        date: posted.date.clone(),
        party,
        gstin: gstin.filter(|value| !value.trim().is_empty()),
        pos: pos
            .or_else(|| company.state_code.clone())
            .unwrap_or_default(),
        total,
        taxable,
        rate_bp,
        cgst,
        sgst,
        igst,
        input,
    }
}

/// Which slab reproduces these tax legs exactly.
///
/// The posting used [`voucher::tax_for`] and [`voucher::split_cgst_sgst`], so trying the
/// slabs with the same functions finds the one that was charged, with no floating point
/// anywhere and no rounding argument.
pub fn rate_for(taxable: i64, cgst: i64, sgst: i64, igst: i64) -> i64 {
    let tax = cgst + sgst + igst;
    if taxable <= 0 || tax <= 0 {
        return 0;
    }
    for slab in voucher::GST_RATES_BP {
        let expected = voucher::tax_for(taxable, slab);
        if igst > 0 {
            if cgst == 0 && sgst == 0 && igst == expected {
                return slab;
            }
        } else {
            let (half_cgst, half_sgst) = voucher::split_cgst_sgst(expected);
            if cgst == half_cgst && sgst == half_sgst {
                return slab;
            }
        }
    }
    // Not a slab: a hand-posted journal, or a rate this app does not offer. Report the
    // percentage the legs imply rather than pretending the nearest slab was charged.
    (tax * 10_000 + taxable / 2) / taxable
}

// ---------------------------------------------------------------------------
// the return
// ---------------------------------------------------------------------------

/// One invoice row: the unit Tables 4A, 5A and 9B all use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invoice {
    pub number: String,
    pub date: String,
    pub value: i64,
    pub pos: String,
    pub rate_bp: i64,
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
}

impl Invoice {
    fn of(doc: &Document) -> Self {
        Self {
            number: doc.number.clone(),
            date: doc.date.clone(),
            value: doc.total,
            pos: doc.pos.clone(),
            rate_bp: doc.rate_bp,
            taxable: doc.taxable,
            cgst: doc.cgst,
            sgst: doc.sgst,
            igst: doc.igst,
        }
    }

    pub fn tax(&self) -> i64 {
        self.cgst + self.sgst + self.igst
    }
}

/// Table 4A: one entry per registered buyer, with that buyer's invoices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct B2b {
    pub ctin: String,
    pub invoices: Vec<Invoice>,
}

/// Table 5A: inter-state invoices above the threshold, grouped by place of supply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct B2cl {
    pub pos: String,
    pub invoices: Vec<Invoice>,
}

/// Table 7: unregistered buyers, netted off by any note to an unregistered buyer, one row
/// per (supply type, place of supply, rate).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct B2cs {
    pub sply_ty: String,
    pub pos: String,
    pub rate_bp: i64,
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
}

impl B2cs {
    pub fn tax(&self) -> i64 {
        self.cgst + self.sgst + self.igst
    }
}

/// Table 9B: one entry per registered buyer, with that buyer's credit notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cdnr {
    pub ctin: String,
    pub notes: Vec<Invoice>,
}

/// Table 13: the invoice series this month issued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocSeries {
    pub doc_typ: String,
    pub from: String,
    pub to: String,
    pub total: i64,
    pub cancelled: i64,
}

/// What the file adds up to: the numbers the self-check compares with the books.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Totals {
    pub invoices: i64,
    pub notes: i64,
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
    pub value: i64,
}

impl Totals {
    pub fn tax(&self) -> i64 {
        self.cgst + self.sgst + self.igst
    }

    fn add(&mut self, doc: &Document, sign: i64) {
        self.taxable += sign * doc.taxable;
        self.cgst += sign * doc.cgst;
        self.sgst += sign * doc.sgst;
        self.igst += sign * doc.igst;
        self.value += sign * doc.total;
    }
}

/// A month's GSTR-1, ready to write out.
#[derive(Debug, Clone)]
pub struct Gstr1 {
    pub gstin: String,
    pub period: Period,
    pub b2b: Vec<B2b>,
    pub b2cl: Vec<B2cl>,
    pub b2cs: Vec<B2cs>,
    pub cdnr: Vec<Cdnr>,
    pub doc_issue: Vec<DocSeries>,
    /// Table 12: the HSN-wise summary of what left the shop.
    pub hsn: hsn::HsnSummary,
    /// Table 8: taxable value of 0% supplies, net of any 0% credit note.
    pub nil_taxable: i64,
    pub totals: Totals,
    /// Anything the bookkeeper should know before uploading: a missing state code, a note
    /// to an unregistered buyer that had to come off Table 7, a cancelled invoice.
    pub notes: Vec<String>,
}

/// Build the month's return.
pub fn build(conn: &Connection, company: &Company, period: &Period) -> Result<Gstr1> {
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

    let documents = documents_of(
        conn,
        company,
        period,
        &[VoucherType::Sale, VoucherType::CreditNote],
    )?;

    let mut b2b: BTreeMap<String, Vec<Invoice>> = BTreeMap::new();
    let mut b2cl: BTreeMap<String, Vec<Invoice>> = BTreeMap::new();
    let mut b2cs: BTreeMap<(String, String, i64), B2cs> = BTreeMap::new();
    let mut cdnr: BTreeMap<String, Vec<Invoice>> = BTreeMap::new();
    let mut nil_taxable = 0;
    let mut totals = Totals::default();
    let mut notes = Vec::new();

    for doc in &documents {
        let is_sale = doc.kind == VoucherType::Sale;
        // 0% is exempt, not taxable at nil: it belongs in Table 8 and nowhere else.
        if doc.rate_bp == 0 {
            nil_taxable += if is_sale { doc.taxable } else { -doc.taxable };
            continue;
        }
        if doc.pos.trim().is_empty() {
            notes.push(format!(
                "{} {} has no place of supply: the company's state code was used",
                doc.kind.as_str(),
                doc.number
            ));
        }
        match (doc.gstin.as_deref(), is_sale) {
            (Some(ctin), true) => {
                b2b.entry(ctin.to_string())
                    .or_default()
                    .push(Invoice::of(doc));
                totals.invoices += 1;
                totals.add(doc, 1);
            }
            (Some(ctin), false) => {
                cdnr.entry(ctin.to_string())
                    .or_default()
                    .push(Invoice::of(doc));
                totals.notes += 1;
                totals.add(doc, -1);
            }
            (None, true) => {
                if doc.inter_state() && doc.total > B2CL_LIMIT {
                    b2cl.entry(doc.pos.clone())
                        .or_default()
                        .push(Invoice::of(doc));
                } else {
                    let sply_ty = if doc.inter_state() { "INTER" } else { "INTRA" };
                    let key = (sply_ty.to_string(), doc.pos.clone(), doc.rate_bp);
                    let row = b2cs.entry(key).or_insert_with(|| B2cs {
                        sply_ty: sply_ty.to_string(),
                        pos: doc.pos.clone(),
                        rate_bp: doc.rate_bp,
                        taxable: 0,
                        cgst: 0,
                        sgst: 0,
                        igst: 0,
                    });
                    row.taxable += doc.taxable;
                    row.cgst += doc.cgst;
                    row.sgst += doc.sgst;
                    row.igst += doc.igst;
                }
                totals.invoices += 1;
                totals.add(doc, 1);
            }
            (None, false) => {
                // 9B is B2B only. A note to an unregistered buyer comes off Table 7 at the
                // rate it was charged at, which is what the portal expects for the total to
                // keep matching the books.
                let sply_ty = if doc.inter_state() { "INTER" } else { "INTRA" };
                let key = (sply_ty.to_string(), doc.pos.clone(), doc.rate_bp);
                let row = b2cs.entry(key).or_insert_with(|| B2cs {
                    sply_ty: sply_ty.to_string(),
                    pos: doc.pos.clone(),
                    rate_bp: doc.rate_bp,
                    taxable: 0,
                    cgst: 0,
                    sgst: 0,
                    igst: 0,
                });
                row.taxable -= doc.taxable;
                row.cgst -= doc.cgst;
                row.sgst -= doc.sgst;
                row.igst -= doc.igst;
                totals.notes += 1;
                totals.add(doc, -1);
                notes.push(format!(
                    "credit note {} is against an unregistered buyer: it comes off Table 7",
                    doc.number
                ));
            }
        }
    }

    let doc_issue = invoice_series(conn, company, period, &documents, &mut notes)?;

    // Table 12 reads the item lines behind the same documents. It says so itself when a
    // bill was never itemised, and this says so again in the return's own words, with the
    // figure that is missing -- the gap is exactly the taxable value of those bills.
    let hsn = hsn::summary(conn, company, period)?;
    for note in &hsn.notes {
        notes.push(note.clone());
    }
    if !hsn.is_empty() && hsn.taxable() != totals.taxable {
        notes.push(format!(
            "Table 12 covers {} of this month's {} taxable: the rest is on bills with no item \
             lines",
            rupees(hsn.taxable()),
            rupees(totals.taxable)
        ));
    }

    let return_ = Gstr1 {
        gstin,
        period: *period,
        b2b: b2b
            .into_iter()
            .map(|(ctin, invoices)| B2b { ctin, invoices })
            .collect(),
        b2cl: b2cl
            .into_iter()
            .map(|(pos, invoices)| B2cl { pos, invoices })
            .collect(),
        b2cs: b2cs.into_values().collect(),
        cdnr: cdnr
            .into_iter()
            .map(|(ctin, notes)| Cdnr { ctin, notes })
            .collect(),
        doc_issue,
        hsn,
        nil_taxable,
        totals,
        notes,
    };
    check_against_books(conn, company, &return_)?;
    Ok(return_)
}

/// Table 13: the invoice series of the month, and how many of them were cancelled.
fn invoice_series(
    conn: &Connection,
    company: &Company,
    period: &Period,
    documents: &[Document],
    notes: &mut Vec<String>,
) -> Result<Vec<DocSeries>> {
    let start = period.start();
    let end = period.end();
    let voided: Vec<Voucher> = voucher::cancelled(conn, company.id)?
        .into_iter()
        .filter(|v| v.voucher_type == VoucherType::Sale && v.date >= start && v.date <= end)
        .collect();

    // Table 13 counts the series, and a cancelled invoice was still issued: its number
    // belongs in `from`/`to` and in `totnum`, with `cancel` saying how many of them voided.
    let mut numbers: Vec<&str> = documents
        .iter()
        .filter(|doc| doc.kind == VoucherType::Sale)
        .map(|doc| doc.number.as_str())
        .chain(voided.iter().map(|v| v.number.as_str()))
        .collect();
    numbers.sort_unstable();
    if numbers.is_empty() {
        return Ok(Vec::new());
    }
    let cancelled = voided.len() as i64;
    if cancelled > 0 {
        notes.push(format!(
            "{cancelled} cancelled invoices are counted in Table 13 and left out of the totals"
        ));
    }
    Ok(vec![DocSeries {
        doc_typ: DOC_INVOICE.to_string(),
        from: numbers
            .first()
            .map(|n| (*n).to_string())
            .unwrap_or_default(),
        to: numbers.last().map(|n| (*n).to_string()).unwrap_or_default(),
        total: numbers.len() as i64,
        cancelled,
    }])
}

/// The guarantee: the file's output tax is the books' output tax, to the paisa.
///
/// Only run when the file actually carries tax -- a month of 0% sales, or a month with
/// nothing in it, has no sales tax to compare and must not fail for that.
pub fn check_against_books(conn: &Connection, company: &Company, return_: &Gstr1) -> Result<()> {
    if return_.totals.tax() == 0 {
        return Ok(());
    }
    let period = return_.period;
    let summary = reports::gst_summary(conn, company, Some(&period.start()), Some(&period.end()))?;
    if summary.total_output == return_.totals.tax() {
        return Ok(());
    }
    Err(BookselfError::validation(format!(
        "the return and the books disagree for {}: the file carries {} of output tax, the GST \
         summary carries {}. Nothing was written -- check for a journal that moved a tax ledger.",
        period.label(),
        rupees(return_.totals.tax()),
        rupees(summary.total_output)
    )))
}

// ---------------------------------------------------------------------------
// writing it out
// ---------------------------------------------------------------------------

impl Gstr1 {
    /// The file the offline tool reads.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str(&format!("  \"gstin\": {},\n", json_str(&self.gstin)));
        out.push_str(&format!("  \"fp\": {},\n", json_str(&self.period.fp())));
        out.push_str(&format!("  \"version\": {},\n", json_str(SCHEMA_VERSION)));
        out.push_str(&format!("  \"b2b\": {},\n", self.b2b_json()));
        out.push_str(&format!("  \"b2cl\": {},\n", self.b2cl_json()));
        out.push_str(&format!("  \"b2cs\": {},\n", self.b2cs_json()));
        out.push_str(&format!("  \"cdnr\": {},\n", self.cdnr_json()));
        out.push_str(&format!("  \"doc_issue\": {},\n", self.doc_issue_json()));
        out.push_str(&format!("  \"hsn\": {},\n", self.hsn.to_json()));
        out.push_str(&format!("  \"nil\": {}\n", self.nil_json()));
        out.push_str("}\n");
        out
    }

    fn b2b_json(&self) -> String {
        let parts: Vec<String> = self
            .b2b
            .iter()
            .map(|group| {
                format!(
                    "{{\"ctin\": {}, \"cfs\": \"N\", \"inv\": [{}]}}",
                    json_str(&group.ctin),
                    invoices_json(&group.invoices)
                )
            })
            .collect();
        format!("[{}]", parts.join(", "))
    }

    fn b2cl_json(&self) -> String {
        let parts: Vec<String> = self
            .b2cl
            .iter()
            .map(|group| {
                format!(
                    "{{\"pos\": {}, \"inv\": [{}]}}",
                    json_str(&group.pos),
                    invoices_json(&group.invoices)
                )
            })
            .collect();
        format!("[{}]", parts.join(", "))
    }

    fn b2cs_json(&self) -> String {
        let parts: Vec<String> = self
            .b2cs
            .iter()
            .map(|row| {
                let mut parts = vec![
                    format!("\"sply_ty\": {}", json_str(&row.sply_ty)),
                    format!("\"pos\": {}", json_str(&row.pos)),
                    format!("\"rt\": {}", rate_text(row.rate_bp)),
                    "\"typ\": \"OE\"".to_string(),
                    format!("\"txval\": {}", rupees(row.taxable)),
                ];
                if row.sply_ty == "INTRA" {
                    parts.push(format!("\"cam\": {}", rupees(row.cgst)));
                    parts.push(format!("\"samt\": {}", rupees(row.sgst)));
                } else {
                    parts.push(format!("\"iamt\": {}", rupees(row.igst)));
                }
                parts.push("\"csamt\": 0.00".to_string());
                format!("{{{}}}", parts.join(", "))
            })
            .collect();
        format!("[{}]", parts.join(", "))
    }

    fn cdnr_json(&self) -> String {
        let parts: Vec<String> = self
            .cdnr
            .iter()
            .map(|group| {
                let notes: Vec<String> = group
                    .notes
                    .iter()
                    .map(|note| {
                        format!(
                            "{{\"ntty\": \"C\", \"nt_num\": {}, \"nt_dt\": {}, \"val\": {}, \
                             \"pos\": {}, \"rchrg\": \"N\", \"inv_typ\": \"R\", \"itms\": [{}]}}",
                            json_str(&note.number),
                            json_str(&portal_date(&note.date)),
                            rupees(note.value),
                            json_str(&note.pos),
                            item_json(note)
                        )
                    })
                    .collect();
                format!(
                    "{{\"ctin\": {}, \"nt\": [{}]}}",
                    json_str(&group.ctin),
                    notes.join(", ")
                )
            })
            .collect();
        format!("[{}]", parts.join(", "))
    }

    fn doc_issue_json(&self) -> String {
        if self.doc_issue.is_empty() {
            return "{}".to_string();
        }
        let details: Vec<String> = self
            .doc_issue
            .iter()
            .enumerate()
            .map(|(index, series)| {
                format!(
                    "{{\"doc_num\": {}, \"doc_typ\": {}, \"docs\": [{{\"num\": 1, \"from\": {}, \
                     \"to\": {}, \"totnum\": {}, \"cancel\": {}, \"net_issue\": {}}}]}}",
                    index + 1,
                    json_str(&series.doc_typ),
                    json_str(&series.from),
                    json_str(&series.to),
                    series.total,
                    series.cancelled,
                    series.total - series.cancelled
                )
            })
            .collect();
        format!("{{\"doc_det\": [{}]}}", details.join(", "))
    }

    fn nil_json(&self) -> String {
        if self.nil_taxable == 0 {
            return "{}".to_string();
        }
        format!(
            "{{\"inv\": [{{\"sply_ty\": \"INTRA\", \"nil_amt\": {}, \"expt_amt\": 0.00, \
             \"ngsup_amt\": 0.00}}]}}",
            rupees(self.nil_taxable)
        )
    }

    /// One line per document, for a person to read and check before uploading.
    pub fn to_csv(&self) -> String {
        let mut out =
            String::from("table,doc,date,party_or_pos,rate,taxable,cgst,sgst,igst,value\n");
        for group in &self.b2b {
            for invoice in &group.invoices {
                out.push_str(&csv_row("4A", invoice, &group.ctin));
            }
        }
        for group in &self.b2cl {
            for invoice in &group.invoices {
                out.push_str(&csv_row("5A", invoice, &group.pos));
            }
        }
        for row in &self.b2cs {
            out.push_str(&format!(
                "7,{},{},{},{},{},{},{},{},{}\n",
                row.sply_ty,
                "",
                row.pos,
                rate_text(row.rate_bp),
                rupees(row.taxable),
                rupees(row.cgst),
                rupees(row.sgst),
                rupees(row.igst),
                rupees(row.taxable + row.tax())
            ));
        }
        for group in &self.cdnr {
            for note in &group.notes {
                out.push_str(&csv_row("9B", note, &group.ctin));
            }
        }
        out.push_str(&self.hsn.csv_rows());
        if self.nil_taxable != 0 {
            out.push_str(&format!(
                "8,,,0%,0,{},{},{},{},{}\n",
                rupees(self.nil_taxable),
                rupees(0),
                rupees(0),
                rupees(0),
                rupees(self.nil_taxable)
            ));
        }
        out
    }
}

fn csv_row(table: &str, invoice: &Invoice, party: &str) -> String {
    format!(
        "{table},{},{},{party},{},{},{},{},{},{}\n",
        invoice.number,
        invoice.date,
        rate_text(invoice.rate_bp),
        rupees(invoice.taxable),
        rupees(invoice.cgst),
        rupees(invoice.sgst),
        rupees(invoice.igst),
        rupees(invoice.value)
    )
}

fn invoices_json(invoices: &[Invoice]) -> String {
    let parts: Vec<String> = invoices
        .iter()
        .map(|invoice| {
            format!(
                "{{\"inum\": {}, \"idt\": {}, \"val\": {}, \"pos\": {}, \"rchrg\": \"N\", \
                 \"inv_typ\": \"R\", \"itms\": [{}]}}",
                json_str(&invoice.number),
                json_str(&portal_date(&invoice.date)),
                rupees(invoice.value),
                json_str(&invoice.pos),
                item_json(invoice)
            )
        })
        .collect();
    parts.join(", ")
}

fn item_json(invoice: &Invoice) -> String {
    format!(
        "{{\"num\": 1, \"itm_det\": {{\"rt\": {}, \"txval\": {}, \"cam\": {}, \"samt\": {}, \
         \"iamt\": {}, \"csamt\": 0.00}}}}",
        rate_text(invoice.rate_bp),
        rupees(invoice.taxable),
        rupees(invoice.cgst),
        rupees(invoice.sgst),
        rupees(invoice.igst)
    )
}

/// Paise as rupees with two decimals, and no floating point anywhere.
pub fn rupees(paise: i64) -> String {
    format!("{}.{:02}", paise / 100, (paise % 100).abs())
}

/// A rate in basis points as the portal writes it: `18`, `5`, `0.25`.
///
/// The formatting lives in [`crate::money`] with the rest of it, so the item master and a
/// return cannot write the same rate two different ways.
pub use crate::money::rate_text;

/// ISO `2026-12-05` as the portal's `05-12-2026`.
fn portal_date(iso: &str) -> String {
    let mut parts = iso.split('-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(year), Some(month), Some(day)) => format!("{day}-{month}-{year}"),
        _ => iso.to_string(),
    }
}

pub(crate) fn json_str(value: &str) -> String {
    format!("\"{}\"", json_escape(value))
}

fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::company;
    use crate::db;
    use crate::models::Company;
    use crate::voucher::{self, SaleInput};
    use crate::CompanyOptions;
    use rusqlite::Connection;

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

    fn sell(books: &Books, party: &str, taxable: i64, rate_bp: i64, pos: Option<&str>) -> String {
        let gstin = if pos == Some("08") || pos.is_none() {
            Some("08AAAAA0000A1Z5")
        } else {
            Some("29AAAAA0000A1Z5")
        };
        voucher::sale(
            &books.conn,
            &books.company,
            &SaleInput {
                party,
                taxable,
                gst_rate_bp: rate_bp,
                place_of_supply: pos,
                sales_ledger: None,
                party_gstin: gstin,
                date: Some("2026-12-05"),
                narration: "",
                number: None,
                discount: voucher::Discount::None,
                round_off: false,
            },
        )
        .expect("sale")
        .voucher
        .number
    }

    fn sell_unregistered(
        books: &Books,
        party: &str,
        taxable: i64,
        rate_bp: i64,
        pos: &str,
    ) -> String {
        voucher::sale(
            &books.conn,
            &books.company,
            &SaleInput {
                party,
                taxable,
                gst_rate_bp: rate_bp,
                place_of_supply: Some(pos),
                sales_ledger: None,
                party_gstin: None,
                date: Some("2026-12-05"),
                narration: "",
                number: None,
                discount: voucher::Discount::None,
                round_off: false,
            },
        )
        .expect("sale")
        .voucher
        .number
    }

    fn december() -> Period {
        Period::parse("2026-12").expect("period")
    }

    #[test]
    fn a_period_is_a_month_and_names_itself_two_ways() {
        let period = december();
        assert_eq!(period.start(), "2026-12-01");
        assert_eq!(period.end(), "2026-12-31");
        assert_eq!(period.fp(), "122026");
        assert_eq!(period.label(), "2026-12");

        // Both spellings of the same month, and February in a leap year.
        assert_eq!(Period::parse("122026").expect("fp"), period);
        assert_eq!(Period::parse("2026-12-05").expect("date"), period);
        assert_eq!(Period::new(2028, 2).expect("leap").end(), "2028-02-29");
        assert_eq!(Period::new(2026, 2).expect("plain").end(), "2026-02-28");

        assert!(Period::parse("2026-13").is_err());
        assert!(Period::parse("december").is_err());
        assert!(Period::parse("").is_err());
    }

    #[test]
    fn a_registered_buyer_lands_in_table_4a_with_its_rate() {
        let books = books();
        let number = sell(&books, "Ram Traders", 10_000_000, 1800, Some("08"));
        let return_ = build(&books.conn, &books.company, &december()).expect("gstr1");

        assert_eq!(return_.b2b.len(), 1);
        let group = &return_.b2b[0];
        assert_eq!(group.ctin, "08AAAAA0000A1Z5");
        assert_eq!(group.invoices.len(), 1);
        let invoice = &group.invoices[0];
        assert_eq!(invoice.number, number);
        assert_eq!(invoice.rate_bp, 1800);
        assert_eq!(invoice.taxable, 10_000_000);
        assert_eq!(invoice.cgst, 900_000);
        assert_eq!(invoice.sgst, 900_000);
        assert_eq!(invoice.igst, 0);
        assert_eq!(invoice.value, 11_800_000);
        assert_eq!(invoice.pos, "08");
        assert!(return_.b2cl.is_empty());
        assert!(return_.b2cs.is_empty());
    }

    #[test]
    fn an_inter_state_sale_is_igst_and_no_cgst() {
        let books = books();
        sell(&books, "Gupta Stores", 5_000_000, 1200, Some("29"));
        let return_ = build(&books.conn, &books.company, &december()).expect("gstr1");

        let invoice = &return_.b2b[0].invoices[0];
        assert_eq!(invoice.igst, 600_000);
        assert_eq!(invoice.cgst, 0);
        assert_eq!(invoice.sgst, 0);
        assert_eq!(invoice.pos, "29");
        assert_eq!(invoice.rate_bp, 1200);
    }

    #[test]
    fn unregistered_buyers_are_aggregated_by_rate_and_state() {
        let books = books();
        sell_unregistered(&books, "Cash Customer", 100_000, 500, "08");
        sell_unregistered(&books, "Another Customer", 200_000, 500, "08");
        sell_unregistered(&books, "Third Customer", 400_000, 1800, "08");
        let return_ = build(&books.conn, &books.company, &december()).expect("gstr1");

        assert!(return_.b2b.is_empty());
        assert_eq!(return_.b2cs.len(), 2);
        let five = return_
            .b2cs
            .iter()
            .find(|row| row.rate_bp == 500)
            .expect("5% row");
        assert_eq!(five.sply_ty, "INTRA");
        assert_eq!(five.pos, "08");
        assert_eq!(five.taxable, 300_000);
        assert_eq!(five.cgst, 7_500);
        assert_eq!(five.sgst, 7_500);
    }

    #[test]
    fn a_big_inter_state_b2c_invoice_is_table_5a() {
        let books = books();
        sell_unregistered(&books, "Big Buyer", 30_000_000, 1800, "29");
        let return_ = build(&books.conn, &books.company, &december()).expect("gstr1");

        assert_eq!(return_.b2cl.len(), 1);
        assert_eq!(return_.b2cl[0].pos, "29");
        assert_eq!(return_.b2cl[0].invoices[0].taxable, 30_000_000);
        assert!(return_.b2cs.is_empty());
    }

    #[test]
    fn only_an_inter_state_b2c_invoice_over_the_line_is_table_5a() {
        // ₹2,36,000 taxable at 18% is ₹2,78,480 with tax: over the ₹2,50,000 line, so 5A.
        let big = books();
        sell_unregistered(&big, "Big Buyer", 23_600_000, 1800, "29");
        let return_ = build(&big.conn, &big.company, &december()).expect("gstr1");
        assert_eq!(return_.b2cl.len(), 1);
        assert_eq!(return_.b2cl[0].invoices[0].value, 27_848_000);

        // The same money, intra-state, is Table 7 whatever the invoice is worth.
        let local = books();
        sell_unregistered(&local, "Local Buyer", 40_000_000, 1800, "08");
        let return_ = build(&local.conn, &local.company, &december()).expect("gstr1");
        assert!(return_.b2cl.is_empty());
        assert_eq!(return_.b2cs.len(), 1);
        assert_eq!(return_.b2cs[0].taxable, 40_000_000);
    }

    #[test]
    fn a_credit_note_against_a_registered_buyer_is_table_9b() {
        let books = books();
        sell(&books, "Ram Traders", 10_000_000, 1800, Some("08"));
        let note = voucher::credit_note(
            &books.conn,
            &books.company,
            &SaleInput {
                party: "Ram Traders",
                taxable: 10_000_000,
                gst_rate_bp: 1800,
                place_of_supply: Some("08"),
                sales_ledger: None,
                party_gstin: Some("08AAAAA0000A1Z5"),
                date: Some("2026-12-09"),
                narration: "goods returned",
                number: None,
                discount: voucher::Discount::None,
                round_off: false,
            },
        )
        .expect("note");

        let return_ = build(&books.conn, &books.company, &december()).expect("gstr1");
        assert_eq!(return_.cdnr.len(), 1);
        assert_eq!(return_.cdnr[0].ctin, "08AAAAA0000A1Z5");
        assert_eq!(return_.cdnr[0].notes.len(), 1);
        assert_eq!(return_.cdnr[0].notes[0].number, note.voucher.number);

        // The sale is in, the note is out, so the month nets to nothing.
        assert_eq!(return_.totals.invoices, 1);
        assert_eq!(return_.totals.notes, 1);
        assert_eq!(return_.totals.taxable, 0);
        assert_eq!(return_.totals.tax(), 0);
    }

    #[test]
    fn a_cancelled_invoice_is_not_in_the_file() {
        let books = books();
        let number = sell(&books, "Ram Traders", 10_000_000, 1800, Some("08"));
        let posted =
            voucher::get_by_number(&books.conn, books.company.id, &number).expect("voucher");
        voucher::cancel(&books.conn, posted.id, "wrong party").expect("cancel");

        let return_ = build(&books.conn, &books.company, &december()).expect("gstr1");
        assert!(return_.b2b.is_empty());
        assert_eq!(return_.totals.invoices, 0);
        assert_eq!(return_.totals.tax(), 0);
        // Table 13 still owns up to it.
        assert_eq!(return_.doc_issue.len(), 1);
        assert_eq!(return_.doc_issue[0].cancelled, 1);
    }

    #[test]
    fn a_zero_rate_sale_is_nil_and_not_taxable() {
        let books = books();
        sell(&books, "Ram Traders", 1_500_000, 0, Some("08"));
        let return_ = build(&books.conn, &books.company, &december()).expect("gstr1");

        assert_eq!(return_.nil_taxable, 1_500_000);
        assert!(return_.b2b.is_empty());
        assert!(return_.b2cs.is_empty());
        assert_eq!(return_.totals.tax(), 0);
        assert!(return_.to_json().contains("\"nil_amt\": 15000.00"));
    }

    #[test]
    fn the_file_refuses_without_a_gstin() {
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
    fn the_tax_in_the_file_is_the_tax_in_the_books() {
        let books = books();
        sell(&books, "Ram Traders", 10_000_000, 1800, Some("08"));
        sell(&books, "Gupta Stores", 2_000_000, 1200, Some("29"));
        sell_unregistered(&books, "Cash Customer", 500_000, 500, "08");
        let return_ = build(&books.conn, &books.company, &december()).expect("gstr1");

        let summary = reports::gst_summary(
            &books.conn,
            &books.company,
            Some("2026-12-01"),
            Some("2026-12-31"),
        )
        .expect("summary");
        assert_eq!(return_.totals.tax(), summary.total_output);
        // 18,000 + 2,400 + 250 rupees, in paise.
        assert_eq!(return_.totals.tax(), 2_065_000);
    }

    #[test]
    fn a_journal_that_moves_a_tax_ledger_stops_the_export() {
        let books = books();
        sell(&books, "Ram Traders", 10_000_000, 1800, Some("08"));
        let cgst =
            ledger::get(&books.conn, books.company.id, chart::LEDGER_CGST_OUTPUT).expect("cgst");
        let sales = ledger::get(&books.conn, books.company.id, chart::LEDGER_SALES).expect("sales");
        voucher::journal(
            &books.conn,
            &books.company,
            &voucher::JournalInput {
                debit: &cgst.name,
                credit: &sales.name,
                amount: 100,
                date: Some("2026-12-20"),
                narration: "rounding",
                number: None,
            },
        )
        .expect("journal");

        let error = build(&books.conn, &books.company, &december()).expect_err("disagrees");
        assert!(error.to_string().contains("disagree"), "{error}");
    }

    #[test]
    fn the_json_carries_the_keys_the_offline_tool_reads() {
        let books = books();
        sell(&books, "Ram Traders", 10_000_000, 1800, Some("08"));
        let json = build(&books.conn, &books.company, &december())
            .expect("gstr1")
            .to_json();

        for needle in [
            "\"gstin\": \"08ABCDE1234F1Z5\"",
            "\"fp\": \"122026\"",
            "\"version\": \"GSTR1_1.1\"",
            "\"ctin\": \"08AAAAA0000A1Z5\"",
            "\"inum\": \"SAL-0001\"",
            "\"idt\": \"05-12-2026\"",
            "\"val\": 118000.00",
            "\"rt\": 18",
            "\"txval\": 100000.00",
            "\"cam\": 9000.00",
            "\"samt\": 9000.00",
            "\"iamt\": 0.00",
            "\"rchrg\": \"N\"",
            "\"inv_typ\": \"R\"",
            "\"doc_typ\": \"Invoices for outward supply\"",
        ] {
            assert!(json.contains(needle), "missing {needle} in\n{json}");
        }
        // Nothing is invented for the tables that are empty.
        assert!(json.contains("\"b2cl\": []"));
        assert!(json.contains("\"cdnr\": []"));
    }

    #[test]
    fn a_voucher_number_with_a_quote_does_not_break_the_json() {
        let books = books();
        voucher::sale(
            &books.conn,
            &books.company,
            &SaleInput {
                party: "Ram \"the\" Traders",
                taxable: 1_000_000,
                gst_rate_bp: 1800,
                place_of_supply: Some("08"),
                sales_ledger: None,
                party_gstin: Some("08AAAAA0000A1Z5"),
                date: Some("2026-12-05"),
                narration: "",
                number: Some("SAL\"1"),
                discount: voucher::Discount::None,
                round_off: false,
            },
        )
        .expect("sale");
        let json = build(&books.conn, &books.company, &december())
            .expect("gstr1")
            .to_json();
        assert!(json.contains("\"inum\": \"SAL\\\"1\""), "{json}");
    }

    #[test]
    fn the_csv_has_a_header_and_a_line_per_document() {
        let books = books();
        sell(&books, "Ram Traders", 10_000_000, 1800, Some("08"));
        sell_unregistered(&books, "Cash Customer", 100_000, 500, "08");
        let csv = build(&books.conn, &books.company, &december())
            .expect("gstr1")
            .to_csv();

        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines[0],
            "table,doc,date,party_or_pos,rate,taxable,cgst,sgst,igst,value"
        );
        assert_eq!(lines.len(), 3);
        assert!(lines[1].starts_with("4A,SAL-0001,2026-12-05,08AAAAA0000A1Z5,18,"));
        assert!(lines[2].starts_with("7,INTRA,,08,5,"));
    }

    #[test]
    fn an_empty_month_exports_an_empty_file_without_complaining() {
        let books = books();
        let return_ = build(&books.conn, &books.company, &december()).expect("gstr1");
        assert_eq!(return_.totals, Totals::default());
        assert!(return_.notes.is_empty());
        let json = return_.to_json();
        assert!(json.contains("\"b2b\": []"));
        assert!(json.contains("\"doc_issue\": {}"));
        assert!(json.contains("\"nil\": {}"));
    }

    #[test]
    fn rupees_and_rates_are_written_the_way_the_portal_wants_them() {
        assert_eq!(rupees(11_800_000), "118000.00");
        assert_eq!(rupees(1_234), "12.34");
        assert_eq!(rupees(-1_234), "-12.34");
        assert_eq!(rupees(5), "0.05");
        assert_eq!(rate_text(1800), "18");
        assert_eq!(rate_text(500), "5");
        assert_eq!(rate_text(25), "0.25");
        assert_eq!(portal_date("2026-12-05"), "05-12-2026");
    }
}
