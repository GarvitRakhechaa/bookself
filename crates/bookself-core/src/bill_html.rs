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
    /// "Billed in": what a foreign bill says before its currency, its amount and its rate.
    pub billed_in: &'a str,
    /// "at": the word between the bill's own amount and the rate it was converted at.
    pub at_rate: &'a str,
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
            billed_in: "Billed in",
            at_rate: "at",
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

/// The same bill for a 58 mm roll: `SAL-0001-2026-04-01-58mm.html`.
///
/// A separate file rather than a separate stylesheet inside one file: a thermal printer is
/// set up once on the counter, and the shopkeeper should not have to choose a paper size in
/// a print dialog every time a customer waits.
pub fn thermal_file_name(bill: &Bill) -> String {
    format!("{}-{}-58mm.html", bill.number, bill.date)
}

/// The plain-text copy: `SAL-0001-2026-04-01.txt`.
pub fn text_file_name(bill: &Bill) -> String {
    format!("{}-{}.txt", bill.number, bill.date)
}

/// How wide the roll is, in characters, when a bill is written as plain text.
///
/// A 58 mm roll holds roughly 32 characters of a monospaced face at 9-10 point, which is
/// what every counter printer and every till receipt is set to. Nothing here is measured in
/// millimetres: the printer decides how big a character is, so the text copy counts
/// characters and lets the paper catch up.
pub const TEXT_WIDTH: usize = 32;

/// The bill as plain text for a printer that wants bytes, not a page.
///
/// This is the escape hatch `docs/bill-scope.md` promised: no browser, no styling, no rupee
/// sign (an old console code page cannot draw one), one amount per row, and every line
/// exactly [`TEXT_WIDTH`] characters or narrower so nothing wraps into a second line.
pub fn to_text(bill: &Bill, labels: &Labels) -> String {
    let mut out = String::with_capacity(1_500);

    // The heading, centred by hand: text has no alignment but the padding a person types.
    for line in wrap(&format!("*** {} ***", labels.title(bill.kind)), TEXT_WIDTH) {
        push_line(&mut out, &centre(&line, TEXT_WIDTH));
    }
    push_line(&mut out, "");
    push_line(&mut out, bill.seller.name.as_str());
    if let Some(address) = &bill.seller.address {
        for line in address.lines().filter(|line| !line.trim().is_empty()) {
            for wrapped in wrap(line.trim(), TEXT_WIDTH) {
                push_line(&mut out, &wrapped);
            }
        }
    }
    let mut contact: Vec<String> = Vec::new();
    if let Some(phone) = &bill.seller.phone {
        contact.push(phone.clone());
    }
    if let Some(email) = &bill.seller.email {
        contact.push(email.clone());
    }
    if !contact.is_empty() {
        for wrapped in wrap(&contact.join(" "), TEXT_WIDTH) {
            push_line(&mut out, &wrapped);
        }
    }
    if let Some(gstin) = &bill.seller.gstin {
        push_line(&mut out, &format!("{}: {}", labels.gstin, gstin));
    }
    push_line(&mut out, &rule(TEXT_WIDTH));

    push_line(
        &mut out,
        &amount_row(TEXT_WIDTH, labels.invoice_no, &bill.number),
    );
    push_line(&mut out, &amount_row(TEXT_WIDTH, labels.date, &bill.date));
    push_line(&mut out, labels.bill_to);
    for wrapped in wrap(&bill.buyer.name, TEXT_WIDTH) {
        push_line(&mut out, &wrapped);
    }
    if let Some(gstin) = &bill.buyer.gstin {
        push_line(&mut out, &format!("{}: {}", labels.gstin, gstin));
    }
    push_line(&mut out, &rule(TEXT_WIDTH));

    // The goods: a line of description, then the quantity and rate under it when the bill was
    // itemised. A lump-sum bill prints its one line and no invented figures, as on the sheet.
    for line in &bill.lines {
        let mut name = line.description.clone();
        if let Some(hsn) = &line.hsn {
            name.push_str(&format!(" ({hsn})"));
        }
        for wrapped in wrap(&name, TEXT_WIDTH) {
            push_line(&mut out, &wrapped);
        }
        match (line.quantity, line.rate) {
            (Some(quantity), Some(rate)) => {
                let detail = format!(
                    "  {} {} x {}",
                    quantity_text(quantity),
                    line.unit.as_deref().unwrap_or(""),
                    text_amount(rate)
                );
                push_line(
                    &mut out,
                    &amount_row(TEXT_WIDTH, &detail, &text_amount(line.amount)),
                );
            }
            _ => push_line(
                &mut out,
                &amount_row(TEXT_WIDTH, "  ", &text_amount(line.amount)),
            ),
        }
    }
    push_line(&mut out, &rule(TEXT_WIDTH));

    // The figures, in the order a bill reads them.
    if bill.discount > 0 {
        push_line(
            &mut out,
            &amount_row(TEXT_WIDTH, labels.gross, &text_amount(bill.gross)),
        );
        push_line(
            &mut out,
            &amount_row(
                TEXT_WIDTH,
                labels.less_discount,
                &format!("-{}", text_amount(bill.discount)),
            ),
        );
    }
    push_line(
        &mut out,
        &amount_row(TEXT_WIDTH, labels.taxable, &text_amount(bill.taxable)),
    );
    for row in &bill.tax_rows {
        if bill.intra_state {
            if row.cgst > 0 {
                push_line(
                    &mut out,
                    &amount_row(
                        TEXT_WIDTH,
                        &format!("{} {}", labels.cgst, money::rate_text(row.rate_bp / 2)),
                        &text_amount(row.cgst),
                    ),
                );
            }
            if row.sgst > 0 {
                push_line(
                    &mut out,
                    &amount_row(
                        TEXT_WIDTH,
                        &format!("{} {}", labels.sgst, money::rate_text(row.rate_bp / 2)),
                        &text_amount(row.sgst),
                    ),
                );
            }
        } else if row.igst > 0 {
            push_line(
                &mut out,
                &amount_row(
                    TEXT_WIDTH,
                    &format!("{} {}", labels.igst, money::rate_text(row.rate_bp)),
                    &text_amount(row.igst),
                ),
            );
        }
    }
    if bill.round_off != 0 {
        push_line(
            &mut out,
            &amount_row(
                TEXT_WIDTH,
                labels.round_off,
                &format!(
                    "{}{}",
                    sign_of(bill.round_off),
                    text_amount(bill.round_off.abs())
                ),
            ),
        );
    }
    push_line(&mut out, &rule(TEXT_WIDTH));
    push_line(
        &mut out,
        &amount_row(TEXT_WIDTH, labels.total, &text_amount(bill.total)),
    );
    if let Some(line) = foreign_line(bill, labels, &text_amount(bill.total)) {
        for wrapped in wrap(&line, TEXT_WIDTH) {
            push_line(&mut out, &wrapped);
        }
    }
    push_line(&mut out, &rule(TEXT_WIDTH));

    for wrapped in wrap(
        &format!("{}: {}", labels.in_words, bill.in_words),
        TEXT_WIDTH,
    ) {
        push_line(&mut out, &wrapped);
    }
    if let Some(footer) = &bill.seller.footer {
        push_line(&mut out, "");
        for line in footer.lines().filter(|line| !line.trim().is_empty()) {
            for wrapped in wrap(line.trim(), TEXT_WIDTH) {
                push_line(&mut out, &wrapped);
            }
        }
    }
    out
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

    if let Some(line) = foreign_line(bill, labels, &money::format_paise(bill.total)) {
        html.push_str(&format!("<div class=\"fx\">{}</div>\n", escape(&line)));
    }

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

/// What the bill was written in, when it was not rupees: the one line every paper carries.
///
/// `Billed in USD 118.00 at 83.25 = 9823.50` -- what the customer owes, what one unit was worth,
/// and the rupees that were posted. That last figure is the same as the total above it, which is
/// the whole point: the paper says both and the books hold one (`docs/forex-scope.md`, F3).
fn foreign_line(bill: &Bill, labels: &Labels, rupees: &str) -> Option<String> {
    let foreign = bill.fx.as_ref()?;
    Some(format!(
        "{} {} {} {} {} = {}",
        labels.billed_in,
        foreign.code,
        foreign.amount_text(),
        labels.at_rate,
        foreign.rate_text(),
        rupees
    ))
}

/// A missing value prints as a dash, not as a blank a shopkeeper might read as zero.
fn dash() -> String {
    "-".to_string()
}

/// Escape the five characters that can end markup or an attribute early.
///
/// A buyer's name is typed by a person, and a name is allowed to contain `&` or `<`.
pub(crate) fn escape(text: &str) -> String {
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
/// The same bill for a 58 mm thermal roll.
///
/// One narrow column, no boxes, no colour: a thermal head either burns a dot or it does not.
/// The roll size is declared to the browser (`@page { size: 58mm auto }`), so the printer's
/// own driver does the rest and this file needs no thermal driver of its own -- which is the
/// decision `docs/bill-scope.md` records. The words are the same [`Labels`], so the roll
/// prints in Hindi too, and the amount in words is kept: a thermal bill that a customer
/// cannot read out loud is not a bill.
pub fn to_thermal(bill: &Bill, labels: &Labels) -> String {
    let mut html = String::with_capacity(4_000);
    html.push_str("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str(&format!(
        "<title>{}</title>\n",
        escape(&format!("{} {} 58mm", bill.number, bill.seller.name))
    ));
    html.push_str(THERMAL_STYLE);
    html.push_str("</head>\n<body>\n<div class=\"roll\">\n");

    html.push_str(&format!(
        "<div class=\"title\">{}</div>\n",
        escape(labels.title(bill.kind))
    ));
    html.push_str(&format!(
        "<div class=\"shop\">{}</div>\n",
        escape(&bill.seller.name)
    ));
    if let Some(address) = &bill.seller.address {
        html.push_str(&format!(
            "<div class=\"small address\">{}</div>\n",
            escape(address)
        ));
    }
    let mut contact: Vec<String> = Vec::new();
    if let Some(phone) = &bill.seller.phone {
        contact.push(phone.clone());
    }
    if let Some(email) = &bill.seller.email {
        contact.push(email.clone());
    }
    if !contact.is_empty() {
        html.push_str(&format!(
            "<div class=\"small\">{}</div>\n",
            escape(&contact.join(" "))
        ));
    }
    if let Some(gstin) = &bill.seller.gstin {
        html.push_str(&format!(
            "<div class=\"small\">{}: {}</div>\n",
            escape(labels.gstin),
            escape(gstin)
        ));
    }
    html.push_str("<div class=\"rule\"></div>\n");

    for (label, value) in [
        (labels.invoice_no, bill.number.as_str()),
        (labels.date, bill.date.as_str()),
    ] {
        html.push_str(&format!(
            "<div class=\"row\"><span>{}</span><strong>{}</strong></div>\n",
            escape(label),
            escape(value)
        ));
    }
    html.push_str(&format!(
        "<div class=\"small\">{}: {}</div>\n",
        escape(labels.bill_to),
        escape(&bill.buyer.name)
    ));
    if let Some(gstin) = &bill.buyer.gstin {
        html.push_str(&format!(
            "<div class=\"small\">{}: {}</div>\n",
            escape(labels.gstin),
            escape(gstin)
        ));
    }
    html.push_str("<div class=\"rule\"></div>\n");

    for line in &bill.lines {
        let mut name = line.description.clone();
        if let Some(hsn) = &line.hsn {
            name.push_str(&format!(" ({hsn})"));
        }
        html.push_str(&format!("<div>{}</div>\n", escape(&name)));
        match (line.quantity, line.rate) {
            (Some(quantity), Some(rate)) => {
                html.push_str(&format!(
                    "<div class=\"row small\"><span>{} {} x {}</span><span>{}</span></div>\n",
                    escape(&quantity_text(quantity)),
                    escape(line.unit.as_deref().unwrap_or("")),
                    escape(&money::format_paise(rate)),
                    escape(&money::format_paise(line.amount))
                ));
            }
            _ => html.push_str(&format!(
                "<div class=\"row small\"><span></span><span>{}</span></div>\n",
                escape(&money::format_paise(line.amount))
            )),
        }
    }
    html.push_str("<div class=\"rule\"></div>\n");

    if bill.discount > 0 {
        thermal_row(&mut html, labels.gross, &money::format_paise(bill.gross));
        thermal_row(
            &mut html,
            labels.less_discount,
            &format!("-{}", money::format_paise(bill.discount)),
        );
    }
    thermal_row(
        &mut html,
        labels.taxable,
        &money::format_paise(bill.taxable),
    );
    for row in &bill.tax_rows {
        let half = money::rate_text(row.rate_bp / 2);
        let whole = money::rate_text(row.rate_bp);
        if bill.intra_state {
            if row.cgst > 0 {
                thermal_row(
                    &mut html,
                    &format!("{} {}", labels.cgst, half),
                    &money::format_paise(row.cgst),
                );
            }
            if row.sgst > 0 {
                thermal_row(
                    &mut html,
                    &format!("{} {}", labels.sgst, half),
                    &money::format_paise(row.sgst),
                );
            }
        } else if row.igst > 0 {
            thermal_row(
                &mut html,
                &format!("{} {}", labels.igst, whole),
                &money::format_paise(row.igst),
            );
        }
    }
    if bill.round_off != 0 {
        thermal_row(
            &mut html,
            labels.round_off,
            &format!(
                "{}{}",
                sign_of(bill.round_off),
                money::format_paise(bill.round_off.abs())
            ),
        );
    }
    html.push_str("<div class=\"rule\"></div>\n");
    html.push_str(&format!(
        "<div class=\"row total\"><span>{}</span><span>{}</span></div>\n",
        escape(labels.total),
        escape(&money::format_paise(bill.total))
    ));
    if let Some(line) = foreign_line(bill, labels, &money::format_paise(bill.total)) {
        html.push_str(&format!(
            "<div class=\"small fx\">{}</div>\n",
            escape(&line)
        ));
    }

    html.push_str(&format!(
        "<div class=\"small words\">{}: {}</div>\n",
        escape(labels.in_words),
        escape(&bill.in_words)
    ));
    if let Some(footer) = &bill.seller.footer {
        html.push_str(&format!(
            "<div class=\"small footer\">{}</div>\n",
            escape(footer)
        ));
    }
    html.push_str(&format!(
        "<button class=\"no-print\" onclick=\"window.print()\">{}</button>\n",
        escape(labels.print)
    ));
    html.push_str("</div>\n</body>\n</html>\n");
    html
}

/// The roll's stylesheet: 58 mm wide, monospaced, and every row a label and a figure.
const THERMAL_STYLE: &str = r#"<style>
* { box-sizing: border-box; }
@page { size: 58mm auto; margin: 2mm; }
body { margin: 0; padding: 2mm; font-family: "Consolas", "Courier New", monospace; font-size: 10px; color: #000; background: #fff; }
.roll { width: 54mm; }
.title { text-align: center; font-weight: 700; letter-spacing: .06em; }
.shop { text-align: center; font-weight: 700; }
.small { font-size: 9px; }
.address { white-space: pre-line; }
.rule { border-top: 1px dashed #000; margin: 1.5mm 0; }
.row { display: flex; justify-content: space-between; gap: 2mm; }
.row.total { font-weight: 700; }
.words { margin-top: 1.5mm; }
.fx { margin-top: 1mm; font-weight: 600; }
.footer { margin-top: 1.5mm; white-space: pre-line; }
button { margin-top: 3mm; width: 100%; padding: 1.5mm; font-size: 10px; border: 1px solid #000; background: #000; color: #fff; }
@media print { .no-print { display: none !important; } }
</style>
"#;

/// One label-and-figure row on the thermal sheet, escaped.
fn thermal_row(html: &mut String, label: &str, amount: &str) {
    html.push_str(&format!(
        "<div class=\"row\"><span>{}</span><span>{}</span></div>\n",
        escape(label),
        escape(amount)
    ));
}

/// The sign a round-off moved by, the way a bill writes it.
fn sign_of(paise: i64) -> &'static str {
    if paise < 0 {
        "-"
    } else {
        "+"
    }
}

/// An amount as a text printer can draw it: no rupee sign, Indian grouping, two paise.
fn text_amount(paise: i64) -> String {
    format!("Rs {}", money::format_paise(paise))
}

/// One line, the label on the left and the figure on the right, never wider than `width`.
pub(crate) fn amount_row(width: usize, label: &str, amount: &str) -> String {
    let room = width.saturating_sub(amount.chars().count() + 1);
    let label = trim_to(label, room);
    let padding = width.saturating_sub(label.chars().count() + amount.chars().count());
    format!("{label}{}{amount}", " ".repeat(padding))
}

/// One line of text and its newline. A function, not a closure: a closure holding `&mut out`
/// cannot hand the string back when it is done.
pub(crate) fn push_line(out: &mut String, line: &str) {
    out.push_str(line);
    out.push('\n');
}

/// A line of dashes, the full width of the roll.
pub(crate) fn rule(width: usize) -> String {
    "-".repeat(width)
}

/// `text` with the middle spaces squeezed to one, cut to `width` characters and marked with
/// `...` when something had to go: a wrapped address is better than a lost one, but a lost
/// word has to be visible.
fn trim_to(text: &str, width: usize) -> String {
    let squeezed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if squeezed.chars().count() <= width {
        return squeezed;
    }
    if width <= 3 {
        return ".".repeat(width);
    }
    let mut cut: String = squeezed.chars().take(width - 3).collect();
    cut.push_str("...");
    cut
}

/// Break text into lines no wider than `width`, on word boundaries where there are any.
///
/// A long word (a Hindi shop name, a GSTIN, an email) is cut rather than allowed to push the
/// line past the roll: a wrapped line on a 58 mm bill is a figure a customer cannot read.
pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let word = if word.chars().count() > width {
            word.chars().take(width).collect::<String>()
        } else {
            word.to_string()
        };
        if current.is_empty() {
            current = word;
            continue;
        }
        if current.chars().count() + 1 + word.chars().count() <= width {
            current.push(' ');
            current.push_str(&word);
        } else {
            lines.push(current);
            current = word;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Text centred in `width`, or left as it is when it is already wider.
pub(crate) fn centre(text: &str, width: usize) -> String {
    let room = width.saturating_sub(text.chars().count());
    let left = room / 2;
    format!("{}{text}", " ".repeat(left))
}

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
.fx { margin-top: 2mm; font-weight: 600; }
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
            fx: None,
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
