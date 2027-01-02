//! GSTR-2B reconciliation: the portal's inward supplies against the purchase register.
//!
//! The portal file is downloaded by hand from the GST portal -- a login this app will
//! never do -- and read here, offline. A purchase in the books and an invoice in the
//! file are the same supply when the supplier's GSTIN, the date and every tax figure
//! agree to the paisa; when the GSTIN and date agree but the figures do not, the pair
//! is shown as a mismatch rather than hidden; and whatever is left on either side is
//! shown on its own, because tax claimed in the books with no portal invoice behind
//! it is the whole reason this sheet exists.
//!
//! Only the B2B invoices of the file are read. The credit-note (`cdn`), unregistered
//! (`b2bur`) and import (`impg`) sections are named in a note but not reconciled: a
//! debit note in the books has no partner here yet, and pretending otherwise would
//! manufacture mismatches out of thin air.

use crate::error::{BookselfError, Result};
use crate::gstr1::{documents_of, Document, Period};
use crate::models::{Company, VoucherType};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// How one supply came out of the reconciliation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReconStatus {
    /// In both, to the paisa.
    Matched,
    /// Same supplier and date, different figures.
    AmountMismatch,
    /// The portal has it; the books do not.
    OnlyInPortal,
    /// The books have it; the portal does not.
    OnlyInBooks,
}

impl ReconStatus {
    pub fn name(self) -> &'static str {
        match self {
            Self::Matched => "matched",
            Self::AmountMismatch => "amount_mismatch",
            Self::OnlyInPortal => "only_in_portal",
            Self::OnlyInBooks => "only_in_books",
        }
    }
}

/// One inward invoice as the portal file tells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalInvoice {
    /// The supplier's GSTIN, upper-cased: files and books both arrive in mixed case.
    pub gstin: String,
    /// The supplier's invoice number, as printed in the file (`inum`).
    pub number: String,
    /// The invoice date in the stored ISO shape, converted from the file's day-first dates.
    pub date: String,
    /// Paise, summed over the invoice's items.
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
}

impl PortalInvoice {
    pub fn tax(&self) -> i64 {
        self.cgst + self.sgst + self.igst
    }
}

/// One line of the reconciliation: a supply seen from the portal side, the books
/// side, or unpredictably both. A side a supply was not seen from reads zero, which
/// is also what the differences below are worked out from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconRow {
    pub status: ReconStatus,
    /// Supplier GSTIN, upper-cased; `None` when the books purchase carries none.
    pub gstin: Option<String>,
    /// The party as the books know it. Empty for a portal-only invoice: the file
    /// carries GSTINs, not names.
    pub supplier: String,
    pub portal_invoice: Option<String>,
    pub books_voucher: Option<String>,
    /// The supply's date: the portal's when it has one, else the books'.
    pub date: String,
    pub portal_taxable: i64,
    pub books_taxable: i64,
    pub portal_cgst: i64,
    pub portal_sgst: i64,
    pub portal_igst: i64,
    pub books_cgst: i64,
    pub books_sgst: i64,
    pub books_igst: i64,
}

impl ReconRow {
    fn matched(portal: &PortalInvoice, doc: &Document) -> Self {
        Self::both(ReconStatus::Matched, portal, doc)
    }

    fn mismatch(portal: &PortalInvoice, doc: &Document) -> Self {
        Self::both(ReconStatus::AmountMismatch, portal, doc)
    }

    fn both(status: ReconStatus, portal: &PortalInvoice, doc: &Document) -> Self {
        ReconRow {
            status,
            gstin: doc_gstin(doc),
            supplier: doc.party.clone(),
            portal_invoice: Some(portal.number.clone()),
            books_voucher: Some(doc.number.clone()),
            date: portal.date.clone(),
            portal_taxable: portal.taxable,
            books_taxable: doc.taxable,
            portal_cgst: portal.cgst,
            portal_sgst: portal.sgst,
            portal_igst: portal.igst,
            books_cgst: doc.cgst,
            books_sgst: doc.sgst,
            books_igst: doc.igst,
        }
    }

    fn only_portal(portal: &PortalInvoice) -> Self {
        ReconRow {
            status: ReconStatus::OnlyInPortal,
            gstin: Some(portal.gstin.clone()),
            supplier: String::new(),
            portal_invoice: Some(portal.number.clone()),
            books_voucher: None,
            date: portal.date.clone(),
            portal_taxable: portal.taxable,
            books_taxable: 0,
            portal_cgst: portal.cgst,
            portal_sgst: portal.sgst,
            portal_igst: portal.igst,
            books_cgst: 0,
            books_sgst: 0,
            books_igst: 0,
        }
    }

    fn only_books(doc: &Document) -> Self {
        ReconRow {
            status: ReconStatus::OnlyInBooks,
            gstin: doc_gstin(doc),
            supplier: doc.party.clone(),
            portal_invoice: None,
            books_voucher: Some(doc.number.clone()),
            date: doc.date.clone(),
            portal_taxable: 0,
            books_taxable: doc.taxable,
            portal_cgst: 0,
            portal_sgst: 0,
            portal_igst: 0,
            books_cgst: doc.cgst,
            books_sgst: doc.sgst,
            books_igst: doc.igst,
        }
    }

    pub fn portal_tax(&self) -> i64 {
        self.portal_cgst + self.portal_sgst + self.portal_igst
    }

    pub fn books_tax(&self) -> i64 {
        self.books_cgst + self.books_sgst + self.books_igst
    }

    /// Portal minus books: what the file says over what the books claimed.
    pub fn diff_taxable(&self) -> i64 {
        self.portal_taxable - self.books_taxable
    }

    /// Portal minus books, in tax.
    pub fn diff_tax(&self) -> i64 {
        self.portal_tax() - self.books_tax()
    }
}

/// The counts, and the one figure the sheet is really about.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReconSummary {
    pub matched: usize,
    pub amount_mismatches: usize,
    pub only_in_portal: usize,
    pub only_in_books: usize,
    /// Tax in the portal file, all of it.
    pub portal_tax: i64,
    /// Tax claimed in the books for the month.
    pub books_tax: i64,
    /// Tax on the matched supplies only, as the books claimed it.
    pub matched_books_tax: i64,
    /// Books tax with no portal invoice under it: the input tax that has nothing
    /// behind it.
    pub at_risk_tax: i64,
}

/// One month, portal against books.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GstReconciliation {
    /// The shop's GSTIN, upper-cased: the file's when it carries one, else the company's.
    pub gstin: String,
    /// The file's month as `2026-04`.
    pub period: String,
    pub rows: Vec<ReconRow>,
    pub summary: ReconSummary,
    pub notes: Vec<String>,
}

/// A portal file read: whose it is, which month, and its B2B invoices.
#[derive(Debug, Clone)]
pub struct PortalFile {
    pub gstin: String,
    pub period: Period,
    pub invoices: Vec<PortalInvoice>,
    /// Portal sections present but not read here (`cdn`, `b2bur`, `impg`): named in
    /// the report's notes so the gap is visible rather than silent.
    pub skipped_sections: Vec<String>,
}

/// A supply's identity for the exact pass: supplier, date, and every figure in it.
type ExactKey = (String, String, i64, i64, i64, i64);

/// Reconcile one portal file against the month's purchase register.
///
/// A debit note has no partner here (its portal section is the unread `cdn`), so
/// debit notes stay out of the sheet entirely and the note on the report says the
/// credit-note sections are unread: the books tax on the sheet is purchases' input
/// tax alone.
pub fn reconcile(
    conn: &Connection,
    company: &Company,
    portal_json: &str,
) -> Result<GstReconciliation> {
    let file = parse_gstr2b(portal_json, company.gstin.as_deref())?;
    let docs = documents_of(conn, company, &file.period, &[VoucherType::Purchase])?;

    let mut portal_taken = vec![false; file.invoices.len()];
    let mut rows: Vec<ReconRow> = Vec::new();

    // Pass one: the same supply to the paisa.
    let mut exact: HashMap<ExactKey, Vec<usize>> = HashMap::new();
    for (index, inv) in file.invoices.iter().enumerate() {
        exact
            .entry((
                inv.gstin.clone(),
                inv.date.clone(),
                inv.taxable,
                inv.cgst,
                inv.sgst,
                inv.igst,
            ))
            .or_default()
            .push(index);
    }
    let mut loose_books: Vec<usize> = Vec::new();
    for (index, doc) in docs.iter().enumerate() {
        let Some(gstin) = doc_gstin(doc) else {
            loose_books.push(index);
            continue;
        };
        let key = (
            gstin,
            doc.date.clone(),
            doc.taxable,
            doc.cgst,
            doc.sgst,
            doc.igst,
        );
        match exact.get_mut(&key).and_then(Vec::pop) {
            Some(portal_index) => {
                portal_taken[portal_index] = true;
                rows.push(ReconRow::matched(&file.invoices[portal_index], doc));
            }
            None => loose_books.push(index),
        }
    }

    // Pass two: same supplier and date, figures apart. The portal file is the
    // supplier's word and the books the shop's; neither silently wins.
    let mut loose_portal: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (index, inv) in file.invoices.iter().enumerate() {
        if !portal_taken[index] {
            loose_portal
                .entry((inv.gstin.clone(), inv.date.clone()))
                .or_default()
                .push(index);
        }
    }
    let mut books_only: Vec<usize> = Vec::new();
    for index in loose_books {
        let doc = &docs[index];
        let paired = doc_gstin(doc).and_then(|gstin| {
            loose_portal
                .get_mut(&(gstin, doc.date.clone()))
                .and_then(Vec::pop)
        });
        match paired {
            Some(portal_index) => {
                portal_taken[portal_index] = true;
                rows.push(ReconRow::mismatch(&file.invoices[portal_index], doc));
            }
            None => books_only.push(index),
        }
    }
    for index in books_only {
        rows.push(ReconRow::only_books(&docs[index]));
    }
    for (index, inv) in file.invoices.iter().enumerate() {
        if !portal_taken[index] {
            rows.push(ReconRow::only_portal(inv));
        }
    }
    rows.sort_by(|left, right| {
        left.date
            .cmp(&right.date)
            .then_with(|| left.gstin.cmp(&right.gstin))
            .then_with(|| left.portal_invoice.cmp(&right.portal_invoice))
            .then_with(|| left.books_voucher.cmp(&right.books_voucher))
    });

    let mut summary = ReconSummary::default();
    for row in &rows {
        summary.portal_tax += row.portal_tax();
        summary.books_tax += row.books_tax();
        match row.status {
            ReconStatus::Matched => {
                summary.matched += 1;
                summary.matched_books_tax += row.books_tax();
            }
            ReconStatus::AmountMismatch => summary.amount_mismatches += 1,
            ReconStatus::OnlyInPortal => summary.only_in_portal += 1,
            ReconStatus::OnlyInBooks => {
                summary.only_in_books += 1;
                summary.at_risk_tax += row.books_tax();
            }
        }
    }

    let mut notes: Vec<String> = Vec::new();
    if !file.skipped_sections.is_empty() {
        notes.push(format!(
            "portal sections in the file but not reconciled here: {}",
            file.skipped_sections.join(", ")
        ));
    }
    let unregistered = docs.iter().filter(|doc| doc_gstin(doc).is_none()).count();
    if unregistered > 0 {
        notes.push(format!(
            "{unregistered} purchases carry no supplier GSTIN, so the portal cannot confirm them"
        ));
    }

    Ok(GstReconciliation {
        gstin: if file.gstin.is_empty() {
            company
                .gstin
                .as_deref()
                .map(str::to_ascii_uppercase)
                .unwrap_or_default()
        } else {
            file.gstin.clone()
        },
        period: format!("{:04}-{:02}", file.period.year, file.period.month),
        rows,
        summary,
        notes,
    })
}

/// Read a portal GSTR-2B file: whose it is, which month, and its B2B invoices.
///
/// The company GSTIN, when the books have one, is checked against the file's: a file
/// downloaded for another shop reconciled against these books would manufacture
/// mismatches out of somebody else's purchases.
pub fn parse_gstr2b(text: &str, company_gstin: Option<&str>) -> Result<PortalFile> {
    let root: serde_json::Value = match serde_json::from_str(text) {
        Ok(root) => root,
        Err(error) => {
            return Err(BookselfError::validation(format!(
                "that file does not read as the portal's JSON: {error}"
            )));
        }
    };
    let file_gstin = text_of(&root, "gstin").to_ascii_uppercase();
    if let Some(want) = company_gstin
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let want = want.to_ascii_uppercase();
        if !file_gstin.is_empty() && file_gstin != want {
            return Err(BookselfError::validation(format!(
                "that file is for GSTIN {file_gstin}, and these books are {want}"
            )));
        }
    }
    let period = portal_period(&text_of(&root, "fp"))?;
    let Some(b2b) = root.get("b2b").and_then(serde_json::Value::as_array) else {
        return Err(BookselfError::validation(
            "no B2B inward supplies in that file — download GSTR-2B as JSON from the portal",
        ));
    };

    let mut skipped_sections: Vec<String> = Vec::new();
    for section in ["cdn", "b2bur", "impg", "impgsezz"] {
        let present = root
            .get(section)
            .and_then(serde_json::Value::as_array)
            .is_some_and(|items| !items.is_empty());
        if present {
            skipped_sections.push(section.to_string());
        }
    }

    let mut invoices = Vec::new();
    for supplier in b2b {
        let gstin = text_of(supplier, "ctin").to_ascii_uppercase();
        let Some(items) = supplier.get("inv").and_then(serde_json::Value::as_array) else {
            continue;
        };
        for inv in items {
            invoices.push(portal_invoice(&gstin, inv));
        }
    }

    Ok(PortalFile {
        gstin: file_gstin,
        period,
        invoices,
        skipped_sections,
    })
}

fn portal_invoice(gstin: &str, inv: &serde_json::Value) -> PortalInvoice {
    let mut invoice = PortalInvoice {
        gstin: gstin.to_string(),
        number: text_of(inv, "inum"),
        date: portal_date(&text_of(inv, "idt")),
        taxable: 0,
        cgst: 0,
        sgst: 0,
        igst: 0,
    };
    if let Some(items) = inv.get("itms").and_then(serde_json::Value::as_array) {
        for item in items {
            let Some(det) = item.get("itm_det") else {
                continue;
            };
            invoice.taxable += rupees(det, "txval");
            invoice.cgst += rupees(det, "cgst");
            invoice.sgst += rupees(det, "sgst");
            invoice.igst += rupees(det, "igst");
        }
    }
    invoice
}

/// The file's `fp` as a month: the portal writes `042026`, and `04/2026` or `2026-04`
/// mean the same month here.
fn portal_period(fp: &str) -> Result<Period> {
    let tokens: Vec<&str> = fp
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .collect();
    let (year, month) = match tokens.as_slice() {
        [only] if only.len() == 6 => (digits(&only[2..]), digits(&only[..2])),
        [first, second] if first.len() == 4 => (digits(first), digits(second)),
        [first, second] => (digits(second), digits(first)),
        _ => {
            return Err(BookselfError::validation(
                "that file names no month I can read — download a fresh GSTR-2B",
            ));
        }
    };
    Period::new(year, month.max(0) as u32)
}

fn digits(text: &str) -> i32 {
    text.parse::<i32>().unwrap_or(0)
}

/// A portal date (`05-04-2026`) in the stored ISO shape. Anything already ISO, or in
/// no shape this recognises, is handed back as it stands.
fn portal_date(raw: &str) -> String {
    let clean = raw.trim();
    let parts: Vec<&str> = clean.split('-').collect();
    if parts.len() == 3 && parts[0].len() == 2 {
        format!("{}-{}-{}", parts[2], parts[1], parts[0])
    } else {
        clean.to_string()
    }
}

/// A purchase's supplier GSTIN, cleaned the way the matching compares it.
fn doc_gstin(doc: &Document) -> Option<String> {
    doc.gstin
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_uppercase)
}

fn text_of(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Rupees in the portal file (`1180.00`) as paise, rounded the way a bill rounds.
fn rupees(value: &serde_json::Value, key: &str) -> i64 {
    let raw = number_of(value, key);
    (raw * 100.0).round() as i64
}

fn number_of(value: &serde_json::Value, key: &str) -> f64 {
    value
        .get(key)
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0)
}
