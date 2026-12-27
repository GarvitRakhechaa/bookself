//! The bill on paper: one HTML file the shop's own browser prints.
//!
//! Why HTML and not a PDF writer: a PDF carries no shaping engine, so a Hindi bill printed
//! from one shows broken matras. Every browser on every Windows machine already shapes
//! Devanagari correctly, and *Print* / *Save as PDF* is one keystroke away. There is no new
//! dependency here -- just a string (`docs/bill-scope.md`, decision 1).
//!
//! Two things this file will not do:
//!
//! * **It does not decide any figure.** Every number comes from [`Bill`], which came from
//!   the books. The sheet only lays them out.
//! * **It does not invent words.** The labels are handed in, so the same bill prints in
//!   English or Hindi without the engine knowing either language.
//!
//! The shopkeeper's own warnings ([`Bill::notes`] -- a missing GSTIN, an item taxed at a
//! rate the bill did not charge) print on the screen and **not** on the paper: a customer
//! has no business reading them, and the shopkeeper reads them before pressing Print.

use crate::bill::Bill;
use crate::items::quantity_text;
use crate::models::VoucherType;
use crate::money;

/// Every word that appears on the sheet.
///
/// The engine owns the layout, the app owns the language: [`Labels::english`] is here so the
/// sheet can be printed and tested without the window, and the app builds the same struct
/// out of its own string table when the shop is set to Hindi.
#[derive(Debug, Clone)]
pub struct Labels<'a> {
    pub title_sale: &'a str,
    pub title_purchase: &'a str,
    pub title_credit_note: &'a str,
    pub title_debit_note: &'a str,
    pub bill_to: &'a str,
    pub invoice_no: &'a str,
    pub date: &'a str,
    pub gstin: &'a str,
    pub state: &'a str,
    pub col_description: &'a str,
    pub col_hsn: &'a str,
    pub col_qty: &'a str,
    pub col_unit: &'a str,
    pub col_rate: &'a str,
    pub col_amount: &'a str,
    pub gross: &'a str,
    pub less_discount: &'a str,
    pub taxable: &'a str,
    pub round_off: &'a str,
    pub rate: &'a str,
    pub cgst: &'a str,
    pub sgst: &'a str,
    pub igst: &'a str,
    pub total: &'a str,
    pub in_words: &'a str,
    pub check_before_printing: &'a str,
    pub print: &'a str,
}

impl Labels<'_> {
    /// The sheet in English, for tests and for anything that prints without a window.
    pub fn english() -> Labels<'static> {
        Labels {
            title_sale: "TAX INVOICE",
            title_purchase: "PURCHASE BILL",
            title_credit_note: "CREDIT NOTE",
            title_debit_note: "DEBIT NOTE",
            bill_to: "Bill to",
            invoice_no: "Bill no.",
            date: "Date",
            gstin: "GSTIN",
            state: "State code",
            col_description: "Description",
            col_hsn: "HSN",
            col_qty: "Qty",
            col_unit: "Unit",
            col_rate: "Rate",
            col_amount: "Amount",
            gross: "Gross value",
            less_discount: "Less: discount",
            taxable: "Taxable",
            round_off: "Round off",
            rate: "Rate",
            cgst: "CGST",
            sgst: "SGST",
            igst: "IGST",
            total: "Total",
            in_words: "In words",
            check_before_printing: "Check before printing",
            print: "Print this bill",
        }
    }

    /// The heading for this voucher kind.
    pub fn title(&self, kind: VoucherType) -> &str {
        match kind {
            VoucherType::Purchase => self.title_purchase,
            VoucherType::CreditNote => self.title_credit_note,
            VoucherType::DebitNote => self.title_debit_note,
            _ => self.title_sale,
        }
    }
}

/// A file name a shopkeeper can find again: `SAL-0001-2026-04-01.html`.
///
/// The voucher number is already safe (the engine's own series), and the date is an ISO
/// date, so nothing here needs slugging; the extension is what makes the browser print it
/// as a page instead of downloading it.
pub fn file_name(bill: &Bill) -> String {
    format!("{}-{}.html", bill.number, bill.date)
}

/// The whole sheet, as one string to write to disk.
pub fn to_html(bill: &Bill, labels: &Labels) -> String {
    let mut html = String::with_capacity(6_000);
    html.push_str("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str(&format!(
        "<title>{}</title>\n",
        escape(&format!("{} {}", bill.number, bill.seller.name))
    ));
    html.push_str(STYLE);
    html.push_str("</head>\n<body>\n<div class=\"sheet\">\n");

    html.push_str(&format!("<h1>{}</h1>\n", escape(labels.title(bill.kind))));

    // The shop, on the left; the bill's own number and date on the right.
    html.push_str("<div class=\"head\">\n<div class=\"shop\">\n");
    html.push_str(&format!(
        "<div class=\"shop-name\">{}</div>\n",
        escape(&bill.seller.name)
    ));
    if let Some(address) = &bill.seller.address {
        html.push_str(&format!(
            "<div class=\"muted address\">{}</div>\n",
            escape(address)
        ));
    }
    let mut contact: Vec<String> = Vec::new();
    if let Some(phone) = &bill.seller.phone {
        contact.push(escape(phone));
    }
    if let Some(email) = &bill.seller.email {
        contact.push(escape(email));
    }
    if !contact.is_empty() {
        html.push_str(&format!(
            "<div class=\"muted\">{}</div>\n",
            contact.join(" · ")
        ));
    }
    if let Some(gstin) = &bill.seller.gstin {
        html.push_str(&format!(
            "<div class=\"muted\">{}: {}</div>\n",
            escape(labels.gstin),
            escape(gstin)
        ));
    }
    html.push_str("</div>\n<div class=\"meta\">\n");
    html.push_str(&format!(
        "<div><span class=\"muted\">{}: </span><strong>{}</strong></div>\n",
        escape(labels.invoice_no),
        escape(&bill.number)
    ));
    html.push_str(&format!(
        "<div><span class=\"muted\">{}: </span>{}</div>\n",
        escape(labels.date),
        escape(&bill.date)
    ));
    html.push_str("</div>\n</div>\n");

    // Who it is against.
    html.push_str("<div class=\"buyer\">\n");
    html.push_str(&format!(
        "<div class=\"muted\">{}</div>\n<div class=\"buyer-name\">{}</div>\n",
        escape(labels.bill_to),
        escape(&bill.buyer.name)
    ));
    if let Some(gstin) = &bill.buyer.gstin {
        html.push_str(&format!(
            "<div class=\"muted\">{}: {}</div>\n",
            escape(labels.gstin),
            escape(gstin)
        ));
    }
    if let Some(state) = &bill.buyer.state_code {
        html.push_str(&format!(
            "<div class=\"muted\">{}: {}</div>\n",
            escape(labels.state),
            escape(state)
        ));
    }
    html.push_str("</div>\n");

    // The goods.
    html.push_str("<table class=\"items\">\n<thead><tr>");
    html.push_str("<th class=\"num\">#</th>");
    html.push_str(&format!("<th>{}</th>", escape(labels.col_description)));
    html.push_str(&format!("<th>{}</th>", escape(labels.col_hsn)));
    html.push_str(&format!(
        "<th class=\"num\">{}</th>",
        escape(labels.col_qty)
    ));
    html.push_str(&format!("<th>{}</th>", escape(labels.col_unit)));
    html.push_str(&format!(
        "<th class=\"num\">{}</th>",
        escape(labels.col_rate)
    ));
    html.push_str(&format!(
        "<th class=\"num\">{}</th>",
        escape(labels.col_amount)
    ));
    html.push_str("</tr></thead>\n<tbody>\n");
    for (index, line) in bill.lines.iter().enumerate() {
        html.push_str("<tr>");
        html.push_str(&format!("<td class=\"num\">{}</td>", index + 1));
        html.push_str(&format!("<td>{}</td>", escape(&line.description)));
        html.push_str(&format!(
            "<td>{}</td>",
            line.hsn.as_deref().map(escape).unwrap_or_else(dash)
        ));
        html.push_str(&format!(
            "<td class=\"num\">{}</td>",
            line.quantity
                .map(|qty| escape(&quantity_text(qty)))
                .unwrap_or_else(dash)
        ));
        html.push_str(&format!(
            "<td>{}</td>",
            line.unit.as_deref().map(escape).unwrap_or_else(dash)
        ));
        html.push_str(&format!(
            "<td class=\"num\">{}</td>",
            line.rate
                .map(|rate| escape(&money::format_paise(rate)))
                .unwrap_or_else(dash)
        ));
        html.push_str(&format!(
            "<td class=\"num\">{}</td>",
            escape(&money::format_paise(line.amount))
        ));
        html.push_str("</tr>\n");
    }
    html.push_str("</tbody>\n</table>\n");

    // The figures: the gross value, the discount, the taxable value, the tax rate-wise, the
    // round-off, the total. A bill that gave no discount and moved no paisa prints exactly
    // the three rows it always printed.
    html.push_str("<table class=\"totals\">\n");
    if bill.discount > 0 {
        html.push_str(&format!(
            "<tr><td>{}</td><td class=\"num\">{}</td></tr>\n",
            escape(labels.gross),
            escape(&money::format_paise(bill.gross))
        ));
        html.push_str(&format!(
            "<tr><td>{}</td><td class=\"num\">-{}</td></tr>\n",
            escape(labels.less_discount),
            escape(&money::format_paise(bill.discount))
        ));
    }
    html.push_str(&format!(
        "<tr><td>{}</td><td class=\"num\">{}</td></tr>\n",
        escape(labels.taxable),
        escape(&money::format_paise(bill.taxable))
    ));
    if !bill.tax_rows.is_empty() {
        html.push_str("<tr class=\"tax-head\">");
        html.push_str(&format!("<td>{}</td>", escape(labels.rate)));
        if bill.intra_state {
            html.push_str(&format!("<td class=\"num\">{}</td>", escape(labels.cgst)));
            html.push_str(&format!("<td class=\"num\">{}</td>", escape(labels.sgst)));
        } else {
            html.push_str(&format!("<td class=\"num\">{}</td>", escape(labels.igst)));
        }
        html.push_str("</tr>\n");
        for row in &bill.tax_rows {
            html.push_str("<tr>");
            html.push_str(&format!(
                "<td>{}%</td>",
                escape(&money::rate_text(row.rate_bp))
            ));
            if bill.intra_state {
                html.push_str(&format!(
                    "<td class=\"num\">{}</td>",
                    escape(&money::format_paise(row.cgst))
                ));
                html.push_str(&format!(
                    "<td class=\"num\">{}</td>",
                    escape(&money::format_paise(row.sgst))
                ));
            } else {
                html.push_str(&format!(
                    "<td class=\"num\">{}</td>",
                    escape(&money::format_paise(row.igst))
                ));
            }
            html.push_str("</tr>\n");
        }
    }
    if bill.round_off != 0 {
        html.push_str(&format!(
            "<tr><td>{}</td><td class=\"num\">{}{}</td></tr>\n",
            escape(labels.round_off),
            if bill.round_off > 0 { "+" } else { "-" },
            escape(&money::format_paise(bill.round_off.abs()))
        ));
    }
    html.push_str(&format!(
        "<tr class=\"rule\"><td><strong>{}</strong></td><td class=\"num\"><strong>{}</strong></td></tr>\n",
        escape(labels.total),
        escape(&money::format_paise(bill.total))
    ));
    html.push_str("</table>\n");

    html.push_str(&format!(
        "<div class=\"words\">{}: {}</div>\n",
        escape(labels.in_words),
        escape(&bill.in_words)
    ));

    if let Some(footer) = &bill.seller.footer {
        html.push_str(&format!("<div class=\"footer\">{}</div>\n", escape(footer)));
    }

    // Screen only: what the shopkeeper should know before the paper leaves the shop.
    if !bill.notes.is_empty() {
        html.push_str("<div class=\"notes no-print\">\n");
        html.push_str(&format!(
            "<div class=\"notes-head\">{}</div>\n<ul>\n",
            escape(labels.check_before_printing)
        ));
        for note in &bill.notes {
            html.push_str(&format!("<li>{}</li>\n", escape(note)));
        }
        html.push_str("</ul>\n</div>\n");
    }

    // Screen only: the one thing to do with this page.
    html.push_str(&format!(
        "<div class=\"no-print\"><button onclick=\"window.print()\">{}</button></div>\n",
        escape(labels.print)
    ));

    html.push_str("</div>\n</body>\n</html>\n");
    html
}

/// A missing value prints as a dash, not as a blank a shopkeeper might read as zero.
fn dash() -> String {
    "-".to_string()
}

/// Escape the five characters that can end markup or an attribute early.
///
/// A buyer's name is typed by a person, and a name is allowed to contain `&` or `<`.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// The sheet's own stylesheet: A4 on paper, readable on the screen it is checked on.
const STYLE: &str = r#"<style>
* { box-sizing: border-box; }
@page { size: A4; margin: 12mm; }
body {
  margin: 0; padding: 10mm;
  font-family: "Segoe UI", "Nirmala UI", "Noto Sans", system-ui, sans-serif;
  font-size: 12px; color: #111; background: #fff;
}
.sheet { max-width: 186mm; margin: 0 auto; }
h1 { font-size: 16px; letter-spacing: .08em; text-align: center; margin: 0 0 4mm; }
.head { display: flex; justify-content: space-between; gap: 8mm; border-bottom: 1px solid #111; padding-bottom: 3mm; }
.shop-name { font-size: 15px; font-weight: 700; }
.buyer-name { font-size: 13px; font-weight: 600; }
.muted { color: #555; }
.address { white-space: pre-line; }
.meta { text-align: right; white-space: nowrap; }
.buyer { margin-top: 4mm; }
table { width: 100%; border-collapse: collapse; }
.items { margin-top: 4mm; }
th, td { border: 1px solid #999; padding: 1.4mm 2mm; vertical-align: top; }
th { background: #f1f1f1; font-size: 11px; text-align: left; }
td.num, th.num { text-align: right; font-variant-numeric: tabular-nums; }
.totals { width: 80mm; margin: 3mm 0 0 auto; }
.totals td { border: none; padding: 1mm 2mm; }
.totals .tax-head td { color: #555; font-size: 11px; }
.totals .rule td { border-top: 1px solid #111; padding-top: 1.5mm; }
.words { margin-top: 3mm; font-style: italic; }
.footer { margin-top: 6mm; border-top: 1px dashed #999; padding-top: 2mm; white-space: pre-line; }
.notes { margin-top: 6mm; padding: 2mm 3mm; border: 1px solid #b06000; background: #fff8ec; font-size: 11px; }
.notes-head { font-weight: 700; }
.notes ul { margin: 1mm 0 0; padding-left: 5mm; }
button {
  margin-top: 6mm; padding: 2mm 6mm; font-size: 13px; cursor: pointer;
  border: 1px solid #111; background: #111; color: #fff; border-radius: 2px;
}
@media print {
  body { padding: 0; }
  .no-print { display: none !important; }
}
</style>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_break_the_markup() {
        assert_eq!(
            escape("Ram & Sons <script>alert(1)</script>"),
            "Ram &amp; Sons &lt;script&gt;alert(1)&lt;/script&gt;"
        );
        assert_eq!(
            escape("\"quoted\" 'pair'"),
            "&quot;quoted&quot; &#39;pair&#39;"
        );
    }

    #[test]
    fn the_file_name_is_the_number_and_the_date() {
        let bill = crate::bill::Bill {
            seller: Default::default(),
            buyer: Default::default(),
            kind: VoucherType::Sale,
            number: "SAL-0007".to_string(),
            date: "2026-04-01".to_string(),
            narration: String::new(),
            lines: Vec::new(),
            itemised: false,
            gross: 0,
            discount: 0,
            taxable: 0,
            round_off: 0,
            tax_rows: Vec::new(),
            tax_total: 0,
            total: 0,
            in_words: String::new(),
            intra_state: true,
            notes: Vec::new(),
        };
        assert_eq!(file_name(&bill), "SAL-0007-2026-04-01.html");
    }

    #[test]
    fn every_kind_has_a_heading_of_its_own() {
        let labels = Labels::english();
        assert_eq!(labels.title(VoucherType::Sale), "TAX INVOICE");
        assert_eq!(labels.title(VoucherType::Purchase), "PURCHASE BILL");
        assert_eq!(labels.title(VoucherType::CreditNote), "CREDIT NOTE");
        assert_eq!(labels.title(VoucherType::DebitNote), "DEBIT NOTE");
    }
}
