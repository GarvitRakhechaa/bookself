//! The order and the challan on paper: three papers, the same three a bill gets.
//!
//! A paper is the same trick as [`crate::bill_html`] -- one HTML file the shop's own browser
//! prints, one 58 mm roll, one plain-text copy -- because the counter already has a printer,
//! a browser and a habit. Nothing new is installed for a challan.
//!
//! What is different, and what this module refuses to pretend:
//!
//! * **There is no money on it.** A document moves goods, and the bill is the paper that
//!   moves money (`docs/order-scope.md`, decision 3). So this paper carries what the goods
//!   are worth and stops -- no tax, no discount, no round-off, no total to pay, and a line at
//!   the foot that says so in the shop's own language. A shopkeeper can hand a challan to a
//!   driver and a bill to an accountant and nobody has to guess which is which.
//! * **A cancelled document still prints, and says it was cancelled.** A bill refuses to
//!   print once cancelled, because a cancelled bill is not a bill. A challan is a record of
//!   goods that moved; the shop needs to show the paper *and* the cancellation, and the
//!   reason is on the face of it.
//! * **Every amount is written without a currency symbol**, the way a bill's paper writes it
//!   (`money::format_paise`, not `money::format_amount`): the rupee sign is not on every
//!   printer's console code page, and a challan that prints `?90.00` on a counter printer is
//!   worse than one that prints `90.00`.
//! * **It does not decide a figure.** Every number comes off the books; [`DocumentPaper`]
//!   adds nothing up that the engine has not already added.

use crate::bill::Seller;
use crate::bill_html::{amount_row, centre, escape, push_line, rule, wrap, TEXT_WIDTH};
use crate::error::{BookselfError, Result};
use crate::items::quantity_text;
use crate::models::{Company, VoucherType};
use crate::money;
use rusqlite::{params, Connection};

/// Every word that appears on a document's paper.
///
/// The engine owns the layout and the app owns the language, exactly as on a bill: the app
/// builds this out of its own string table, and [`DocLabels::english`] is here so the paper
/// can be printed and tested without a window.
#[derive(Debug, Clone)]
pub struct DocLabels<'a> {
    pub title_sales_order: &'a str,
    pub title_purchase_order: &'a str,
    pub title_challan: &'a str,
    /// "To" for goods going out, "From" for a purchase order.
    pub to: &'a str,
    pub number: &'a str,
    pub date: &'a str,
    pub gstin: &'a str,
    pub col_item: &'a str,
    pub col_qty: &'a str,
    pub col_rate: &'a str,
    pub col_amount: &'a str,
    /// The total row: what the goods on this paper are worth.
    pub goods_value: &'a str,
    /// The line at the foot that keeps a challan from being read as a bill.
    pub not_a_bill: &'a str,
    pub narration: &'a str,
    pub cancelled: &'a str,
    pub print: &'a str,
}

impl<'a> DocLabels<'a> {
    /// The paper's heading: the document decides, never the caller.
    pub fn title(&self, kind: VoucherType) -> &'a str {
        match kind {
            VoucherType::SalesOrder => self.title_sales_order,
            VoucherType::PurchaseOrder => self.title_purchase_order,
            VoucherType::DeliveryChallan => self.title_challan,
            _ => self.title_challan,
        }
    }

    /// A title for the paper's footnote when the shop has not set its own words.
    pub fn english() -> DocLabels<'static> {
        DocLabels {
            title_sales_order: "SALES ORDER",
            title_purchase_order: "PURCHASE ORDER",
            title_challan: "DELIVERY CHALLAN",
            to: "To",
            number: "No.",
            date: "Date",
            gstin: "GSTIN",
            col_item: "Item",
            col_qty: "Qty",
            col_rate: "Rate",
            col_amount: "Amount",
            goods_value: "Value of goods",
            not_a_bill: "Not a bill: no tax has been charged on this paper.",
            narration: "Note",
            cancelled: "CANCELLED",
            print: "Print this paper",
        }
    }
}

/// One line of goods on the paper.
///
/// Signed in the books, positive on the paper: a delivery challan's lines are negative because
/// the goods left, but nobody reads "-2 kg" on a delivery note. The paper's own heading says
/// which way the goods went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentLine {
    pub description: String,
    pub unit: String,
    /// Milli-units, always positive.
    pub quantity: i64,
    /// Paise per whole unit.
    pub rate: i64,
    /// Paise; what this line is worth, positive.
    pub amount: i64,
}

/// A document read as the paper that travels with the goods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentPaper {
    pub seller: Seller,
    /// The party the goods are going to, or coming from.
    pub party: String,
    /// Sales order, purchase order or delivery challan.
    pub kind: VoucherType,
    pub number: String,
    /// ISO date, as the books keep it.
    pub date: String,
    pub narration: String,
    pub lines: Vec<DocumentLine>,
    /// Paise; what the goods are worth. Not a bill's total: nothing is charged on it.
    pub value: i64,
    /// The reason, when the document was cancelled. The paper says so on its face.
    pub cancelled_reason: Option<String>,
}

impl DocumentPaper {
    /// Read one document off the books.
    ///
    /// Reads only. Refuses another company's voucher, and anything that is not a document --
    /// a bill has [`crate::bill::Bill`] for its own paper, and the money vouchers have none.
    pub fn build(conn: &Connection, company: &Company, voucher_id: i64) -> Result<Self> {
        // The voucher table knows whose books it is in; the voucher itself does not carry it,
        // so the same read `Bill::build` does is done here.
        let owner: Option<i64> = conn
            .query_row(
                "SELECT company_id FROM voucher WHERE id = ?1",
                params![voucher_id],
                |row| row.get(0),
            )
            .ok();
        let Some(owner) = owner else {
            return Err(BookselfError::not_found(format!(
                "voucher {voucher_id} not found"
            )));
        };
        if owner != company.id {
            return Err(BookselfError::validation(format!(
                "voucher {voucher_id} belongs to another company's books"
            )));
        }
        let voucher = crate::voucher::get(conn, voucher_id)?;
        let kind = voucher.voucher_type;
        if !kind.is_document() {
            return Err(BookselfError::validation(format!(
                "{} {} is a {} voucher -- there is no document paper to print",
                kind.prefix(),
                voucher.number,
                kind.as_str().replace('_', " ")
            )));
        }

        let lines = crate::stock::lines_of(conn, voucher.id)?
            .into_iter()
            .map(|line| DocumentLine {
                description: line.item_name,
                unit: line.unit,
                quantity: line.quantity.abs(),
                rate: line.rate,
                amount: line.amount.abs(),
            })
            .collect::<Vec<DocumentLine>>();
        // The paper's total is the sum of the lines as the engine stored them, so a reprint
        // says exactly what the shop's own list says.
        let value = lines.iter().map(|line| line.amount).sum();
        let cancelled_reason = if voucher.is_cancelled() {
            let reason = voucher.cancel_reason_text();
            // `cancel_reason_text` lends the text; the paper keeps its own copy.
            Some(if reason.is_empty() {
                "cancelled".to_string()
            } else {
                reason.to_string()
            })
        } else {
            None
        };

        Ok(Self {
            seller: crate::bill::seller_of(conn, company.id)?,
            party: voucher.party.clone().unwrap_or_default(),
            kind,
            number: voucher.number,
            date: voucher.date,
            narration: voucher.narration.clone(),
            lines,
            value,
            cancelled_reason,
        })
    }
}

/// A file name a shopkeeper can find again: `DC-0001-2026-04-01.html`.
///
/// The number series is already the engine's own, and a document's series never collides with
/// a bill's, so the paper for a challan can never overwrite the paper for a bill.
pub fn file_name(paper: &DocumentPaper) -> String {
    format!("{}-{}.html", paper.number, paper.date)
}

/// The same paper for a 58 mm roll: `DC-0001-2026-04-01-58mm.html`.
pub fn thermal_file_name(paper: &DocumentPaper) -> String {
    format!("{}-{}-58mm.html", paper.number, paper.date)
}

/// The plain-text copy: `DC-0001-2026-04-01.txt`.
pub fn text_file_name(paper: &DocumentPaper) -> String {
    format!("{}-{}.txt", paper.number, paper.date)
}

/// The paper as a page the browser prints on A4.
pub fn to_html(paper: &DocumentPaper, labels: &DocLabels) -> String {
    let mut html = String::with_capacity(5_000);
    html.push_str("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str(&format!(
        "<title>{}</title>\n",
        escape(&format!("{} {}", paper.number, paper.seller.name))
    ));
    html.push_str(STYLE);
    html.push_str("</head>\n<body>\n<div class=\"sheet\">\n");
    html.push_str(&format!("<h1>{}</h1>\n", escape(labels.title(paper.kind))));
    if let Some(reason) = &paper.cancelled_reason {
        html.push_str(&format!(
            "<div class=\"cancelled\">{}: {}</div>\n",
            escape(labels.cancelled),
            escape(reason)
        ));
    }

    html.push_str("<div class=\"head\">\n<div class=\"shop\">\n");
    html.push_str(&format!(
        "<div class=\"shop-name\">{}</div>\n",
        escape(&paper.seller.name)
    ));
    if let Some(address) = &paper.seller.address {
        html.push_str(&format!(
            "<div class=\"muted address\">{}</div>\n",
            escape(address)
        ));
    }
    let mut contact: Vec<String> = Vec::new();
    if let Some(phone) = &paper.seller.phone {
        contact.push(escape(phone));
    }
    if let Some(email) = &paper.seller.email {
        contact.push(escape(email));
    }
    if !contact.is_empty() {
        html.push_str(&format!(
            "<div class=\"muted\">{}</div>\n",
            contact.join(" · ")
        ));
    }
    if let Some(gstin) = &paper.seller.gstin {
        html.push_str(&format!(
            "<div class=\"muted\">{}: {}</div>\n",
            escape(labels.gstin),
            escape(gstin)
        ));
    }
    html.push_str("</div>\n<div class=\"meta\">\n");
    html.push_str(&format!(
        "<div><span class=\"muted\">{}: </span><strong>{}</strong></div>\n",
        escape(labels.number),
        escape(&paper.number)
    ));
    html.push_str(&format!(
        "<div><span class=\"muted\">{}: </span>{}</div>\n",
        escape(labels.date),
        escape(&paper.date)
    ));
    html.push_str(&format!(
        "<div class=\"party\"><span class=\"muted\">{}: </span>{}</div>\n",
        escape(labels.to),
        escape(&paper.party)
    ));
    html.push_str("</div>\n</div>\n");

    html.push_str(
        "<table>\n<thead>\n<tr>\
         <th class=\"left\">",
    );
    html.push_str(&escape(labels.col_item));
    html.push_str("</th><th>");
    html.push_str(&escape(labels.col_qty));
    html.push_str("</th><th>");
    html.push_str(&escape(labels.col_rate));
    html.push_str("</th><th>");
    html.push_str(&escape(labels.col_amount));
    html.push_str("</th></tr>\n</thead>\n<tbody>\n");
    for line in &paper.lines {
        html.push_str(&format!(
            "<tr><td class=\"left\">{}</td><td class=\"num\">{} {}</td>\
             <td class=\"num\">{}</td><td class=\"num\">{}</td></tr>\n",
            escape(&line.description),
            escape(&quantity_text(line.quantity)),
            escape(&line.unit),
            escape(&money::format_paise(line.rate)),
            escape(&money::format_paise(line.amount))
        ));
    }
    html.push_str("</tbody>\n</table>\n");

    html.push_str(&format!(
        "<div class=\"total\"><span>{}</span><strong>{}</strong></div>\n",
        escape(labels.goods_value),
        escape(&money::format_paise(paper.value))
    ));

    if !paper.narration.trim().is_empty() {
        html.push_str(&format!(
            "<div class=\"note\"><span class=\"muted\">{}: </span>{}</div>\n",
            escape(labels.narration),
            escape(&paper.narration)
        ));
    }
    // The line that keeps a challan from being filed as a bill.
    html.push_str(&format!(
        "<div class=\"notabill\">{}</div>\n",
        escape(labels.not_a_bill)
    ));
    if let Some(footer) = &paper.seller.footer {
        html.push_str(&format!("<div class=\"footer\">{}</div>\n", escape(footer)));
    }
    html.push_str(&format!(
        "<div class=\"noprint\"><button onclick=\"window.print()\">{}</button></div>\n",
        escape(labels.print)
    ));
    html.push_str("</div>\n</body>\n</html>\n");
    html
}

/// The same paper for a 58 mm roll.
///
/// The roll is the paper a delivery van carries: the heading, the number, the party and the
/// goods, and the goods' value. The footnote that says "not a bill" is *not* dropped here --
/// a challan and a bill look alike on a narrow roll, so that line earns its two centimetres.
pub fn to_thermal(paper: &DocumentPaper, labels: &DocLabels) -> String {
    let mut html = String::with_capacity(2_500);
    html.push_str("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str(&format!(
        "<title>{}</title>\n",
        escape(&format!("{} {}", paper.number, paper.seller.name))
    ));
    html.push_str(ROLL_STYLE);
    html.push_str("</head>\n<body>\n<div class=\"roll\">\n<pre>\n");
    let mut text = String::new();
    for line in wrap(&format!("*** {} ***", labels.title(paper.kind)), TEXT_WIDTH) {
        push_line(&mut text, &centre(&line, TEXT_WIDTH));
    }
    if let Some(reason) = &paper.cancelled_reason {
        for line in wrap(&format!("{}: {reason}", labels.cancelled), TEXT_WIDTH) {
            push_line(&mut text, &centre(&line, TEXT_WIDTH));
        }
    }
    push_line(&mut text, "");
    for line in wrap(&paper.seller.name, TEXT_WIDTH) {
        push_line(&mut text, &centre(&line, TEXT_WIDTH));
    }
    if let Some(address) = &paper.seller.address {
        for source in address.lines().filter(|line| !line.trim().is_empty()) {
            for line in wrap(source.trim(), TEXT_WIDTH) {
                push_line(&mut text, &centre(&line, TEXT_WIDTH));
            }
        }
    }
    if let Some(gstin) = &paper.seller.gstin {
        push_line(&mut text, &format!("{}: {}", labels.gstin, gstin));
    }
    push_line(&mut text, &rule(TEXT_WIDTH));
    push_line(
        &mut text,
        &amount_row(TEXT_WIDTH, labels.number, &paper.number),
    );
    push_line(&mut text, &amount_row(TEXT_WIDTH, labels.date, &paper.date));
    for line in wrap(&format!("{}: {}", labels.to, paper.party), TEXT_WIDTH) {
        push_line(&mut text, &line);
    }
    push_line(&mut text, &rule(TEXT_WIDTH));
    for line in &paper.lines {
        for source in wrap(&line.description, TEXT_WIDTH) {
            push_line(&mut text, &source);
        }
        push_line(
            &mut text,
            &amount_row(
                TEXT_WIDTH,
                &format!(
                    "{} {} {}",
                    quantity_text(line.quantity),
                    line.unit,
                    money::format_paise(line.rate)
                ),
                &money::format_paise(line.amount),
            ),
        );
    }
    push_line(&mut text, &rule(TEXT_WIDTH));
    push_line(
        &mut text,
        &amount_row(
            TEXT_WIDTH,
            labels.goods_value,
            &money::format_paise(paper.value),
        ),
    );
    push_line(&mut text, "");
    for line in wrap(labels.not_a_bill, TEXT_WIDTH) {
        push_line(&mut text, &line);
    }
    if !paper.narration.trim().is_empty() {
        for line in wrap(&paper.narration, TEXT_WIDTH) {
            push_line(&mut text, &line);
        }
    }
    html.push_str(&escape(&text));
    html.push_str("</pre>\n</div>\n</body>\n</html>\n");
    html
}

/// The paper as plain text: 32 columns, no rupee sign, no page.
///
/// The escape hatch for a printer that wants bytes and a driver nobody has, exactly as on a
/// bill. It is written to the same folder and never opened.
pub fn to_text(paper: &DocumentPaper, labels: &DocLabels) -> String {
    let mut out = String::with_capacity(1_200);
    for line in wrap(&format!("*** {} ***", labels.title(paper.kind)), TEXT_WIDTH) {
        push_line(&mut out, &centre(&line, TEXT_WIDTH));
    }
    if let Some(reason) = &paper.cancelled_reason {
        for line in wrap(&format!("{}: {reason}", labels.cancelled), TEXT_WIDTH) {
            push_line(&mut out, &centre(&line, TEXT_WIDTH));
        }
    }
    push_line(&mut out, "");
    for line in wrap(&paper.seller.name, TEXT_WIDTH) {
        push_line(&mut out, &centre(&line, TEXT_WIDTH));
    }
    if let Some(address) = &paper.seller.address {
        for source in address.lines().filter(|line| !line.trim().is_empty()) {
            for line in wrap(source.trim(), TEXT_WIDTH) {
                push_line(&mut out, &centre(&line, TEXT_WIDTH));
            }
        }
    }
    if let Some(gstin) = &paper.seller.gstin {
        push_line(&mut out, &format!("{}: {}", labels.gstin, gstin));
    }
    push_line(&mut out, &rule(TEXT_WIDTH));
    push_line(
        &mut out,
        &amount_row(TEXT_WIDTH, labels.number, &paper.number),
    );
    push_line(&mut out, &amount_row(TEXT_WIDTH, labels.date, &paper.date));
    for line in wrap(&format!("{}: {}", labels.to, paper.party), TEXT_WIDTH) {
        push_line(&mut out, &line);
    }
    push_line(&mut out, &rule(TEXT_WIDTH));
    for line in &paper.lines {
        for source in wrap(&line.description, TEXT_WIDTH) {
            push_line(&mut out, &source);
        }
        push_line(
            &mut out,
            &amount_row(
                TEXT_WIDTH,
                &format!(
                    "{} {} {}",
                    quantity_text(line.quantity),
                    line.unit,
                    money::format_paise(line.rate)
                ),
                &money::format_paise(line.amount),
            ),
        );
    }
    push_line(&mut out, &rule(TEXT_WIDTH));
    push_line(
        &mut out,
        &amount_row(
            TEXT_WIDTH,
            labels.goods_value,
            &money::format_paise(paper.value),
        ),
    );
    push_line(&mut out, "");
    for line in wrap(labels.not_a_bill, TEXT_WIDTH) {
        push_line(&mut out, &line);
    }
    if !paper.narration.trim().is_empty() {
        for line in wrap(
            &format!("{}: {}", labels.narration, paper.narration),
            TEXT_WIDTH,
        ) {
            push_line(&mut out, &line);
        }
    }
    out
}

/// A4: the sheet a shop files, and the one it shows a customer.
const STYLE: &str = "\
<style>
  @page { size: A4; margin: 14mm; }
  body { font-family: 'Segoe UI', 'Nirmala UI', system-ui, sans-serif; font-size: 12px;
         color: #1a1a1a; margin: 0; }
  .sheet { max-width: 182mm; margin: 0 auto; }
  h1 { font-size: 18px; letter-spacing: 0.12em; text-align: center; margin: 0 0 10px; }
  .head { display: flex; justify-content: space-between; gap: 20px;
          border-bottom: 1px solid #999; padding-bottom: 8px; }
  .shop-name { font-size: 15px; font-weight: 600; }
  .muted { color: #555; }
  .address { white-space: pre-line; }
  .meta { text-align: right; }
  .party { margin-top: 4px; }
  table { width: 100%; border-collapse: collapse; margin-top: 12px; }
  th, td { padding: 4px 6px; border-bottom: 1px solid #ddd; }
  th { background: #f2f2f2; font-weight: 600; }
  .left { text-align: left; }
  .num { text-align: right; white-space: nowrap; }
  .total { display: flex; justify-content: space-between; margin-top: 10px;
           padding-top: 6px; border-top: 1px solid #999; font-size: 13px; }
  .note { margin-top: 10px; }
  .notabill { margin-top: 10px; padding: 6px 8px; border: 1px dashed #999; font-size: 11px; }
  .cancelled { text-align: center; color: #a11; font-weight: 700; margin-bottom: 8px; }
  .footer { margin-top: 10px; font-size: 11px; white-space: pre-line; }
  .noprint { margin-top: 16px; text-align: center; }
  .noprint button { font-size: 13px; padding: 6px 14px; }
  @media print { .noprint { display: none; } }
</style>
";

/// 58 mm: a roll has one column and no room for a table.
const ROLL_STYLE: &str = "\
<style>
  @page { size: 58mm auto; margin: 2mm; }
  body { font-family: 'Segoe UI', 'Nirmala UI', system-ui, sans-serif; font-size: 11px;
         margin: 0; }
  .roll { width: 54mm; }
  pre { font-family: inherit; font-size: 11px; line-height: 1.25; margin: 0;
        white-space: pre-wrap; }
</style>
";

#[cfg(test)]
mod tests {
    use super::*;

    fn paper() -> DocumentPaper {
        DocumentPaper {
            seller: Seller {
                name: "Sharma Kirana".to_string(),
                gstin: Some("08ABCDE1234F1Z5".to_string()),
                state_code: Some("08".to_string()),
                address: Some("12 Johari Bazar\nJaipur".to_string()),
                phone: Some("98765 43210".to_string()),
                email: None,
                footer: None,
                tagline: None,
                pan: None,
                bank_name: None,
                bank_account: None,
                bank_ifsc: None,
                bank_branch: None,
                upi_vpa: None,
                terms: None,
            },
            party: "Ram Traders".to_string(),
            kind: VoucherType::DeliveryChallan,
            number: "DC-0001".to_string(),
            date: "2026-04-01".to_string(),
            narration: "sent by tempo".to_string(),
            lines: vec![DocumentLine {
                description: "Sugar 1kg".to_string(),
                unit: "kg".to_string(),
                quantity: 2_000,
                rate: 4_500,
                amount: 9_000,
            }],
            value: 9_000,
            cancelled_reason: None,
        }
    }

    #[test]
    fn the_sheet_carries_the_goods_and_says_it_is_not_a_bill() {
        let labels = DocLabels::english();
        let html = to_html(&paper(), &labels);
        assert!(html.contains("DELIVERY CHALLAN"));
        assert!(html.contains("DC-0001"));
        assert!(html.contains("Ram Traders"));
        assert!(html.contains("Sugar 1kg"));
        assert!(
            html.contains("2 kg"),
            "the quantity is written as a person writes it"
        );
        assert!(html.contains("90.00"));
        assert!(
            html.contains(&escape(labels.not_a_bill)),
            "a challan has to say on its face that it is not a bill"
        );
    }

    #[test]
    fn every_document_has_a_heading_of_its_own() {
        let labels = DocLabels::english();
        let kinds = [
            VoucherType::SalesOrder,
            VoucherType::PurchaseOrder,
            VoucherType::DeliveryChallan,
        ];
        let mut titles: Vec<&str> = kinds.iter().map(|kind| labels.title(*kind)).collect();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), 3, "no two documents print the same heading");
    }

    #[test]
    fn the_roll_and_the_text_copy_fit_the_paper_they_are_for() {
        let labels = DocLabels::english();
        let text = to_text(&paper(), &labels);
        for line in text.lines() {
            assert!(
                line.chars().count() <= TEXT_WIDTH,
                "{line:?} is wider than the roll"
            );
        }
        assert!(
            !text.contains('₹'),
            "an old console code page cannot draw a rupee sign"
        );
        assert!(
            text.contains("Not a bill"),
            "the text copy keeps the footnote"
        );
    }

    #[test]
    fn a_cancelled_document_prints_and_says_why() {
        let mut paper = paper();
        paper.cancelled_reason = Some("goods came back".to_string());
        let labels = DocLabels::english();
        let html = to_html(&paper, &labels);
        assert!(html.contains("CANCELLED"));
        assert!(html.contains("goods came back"));
        let text = to_text(&paper, &labels);
        assert!(text.contains("CANCELLED"));
    }

    #[test]
    fn nothing_a_person_typed_can_break_the_page() {
        let mut paper = paper();
        paper.party = "<script>alert(1)</script>".to_string();
        paper.narration = "& <b>bold</b>".to_string();
        let html = to_html(&paper, &DocLabels::english());
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn the_file_names_are_the_number_and_the_date() {
        let paper = paper();
        assert_eq!(file_name(&paper), "DC-0001-2026-04-01.html");
        assert_eq!(thermal_file_name(&paper), "DC-0001-2026-04-01-58mm.html");
        assert_eq!(text_file_name(&paper), "DC-0001-2026-04-01.txt");
    }
}
