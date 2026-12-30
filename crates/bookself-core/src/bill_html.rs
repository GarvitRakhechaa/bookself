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

use crate::bill::{pan_from_gstin, Bill};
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
    /// What the bill added on top of the goods, inside the taxable value (m103). Printed only
    /// when the bill carries them -- a row of zeros is not a figure, it is noise.
    pub transport_charges: &'a str,
    pub packing_charges: &'a str,
    pub testing_charges: &'a str,
    /// "TCS": the row after the tax. The rate is put beside it by [`tcs_label`], because the
    /// rate is a figure and the word is the language's business.
    pub tcs: &'a str,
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

    // ---- the block across the top of a tax invoice ----
    /// "Original for Recipient" -- the copy the buyer claims the credit on.
    pub copy_original: &'a str,
    pub copy_duplicate: &'a str,
    pub copy_triplicate: &'a str,
    pub mobile: &'a str,
    pub email: &'a str,
    pub po_no: &'a str,
    pub po_date: &'a str,
    pub challan_no: &'a str,
    pub challan_date: &'a str,
    pub transport: &'a str,
    pub lr_no: &'a str,
    pub lr_date: &'a str,
    pub vehicle: &'a str,
    pub eway_bill: &'a str,
    pub payment_term: &'a str,
    pub due: &'a str,
    /// "Days", as in "30 Days".
    pub days: &'a str,
    pub bill_to_party: &'a str,
    pub ship_to_party: &'a str,
    pub pan: &'a str,

    // ---- the goods table ----
    pub sr: &'a str,
    pub gst_rate: &'a str,
    pub per: &'a str,
    pub eoe: &'a str,
    pub total_qty: &'a str,

    // ---- the sums ----
    pub taxable_amount: &'a str,
    pub cgst_amount: &'a str,
    pub sgst_amount: &'a str,
    pub igst_amount: &'a str,
    pub grand_total: &'a str,

    // ---- the bottom of the sheet ----
    pub bank_details: &'a str,
    pub account_no: &'a str,
    pub ifsc: &'a str,
    pub branch: &'a str,
    pub amount_in_words: &'a str,
    pub note: &'a str,
    pub terms: &'a str,
    pub for_shop: &'a str,
    pub proprietor: &'a str,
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
            transport_charges: "Transport Charges",
            packing_charges: "P&F / Other Charges",
            testing_charges: "Testing Charges",
            tcs: "TCS",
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
            copy_original: "Original for Recipient",
            copy_duplicate: "Duplicate for Supplier/Transporter",
            copy_triplicate: "Triplicate for Supplier",
            mobile: "Mobile No.",
            email: "Email Id",
            po_no: "P.O. No.",
            po_date: "P.O. Date",
            challan_no: "Challan No.",
            challan_date: "Challan Date",
            transport: "Transport Name",
            lr_no: "L.R. No.",
            lr_date: "L.R. Date",
            vehicle: "Vehicle No.",
            eway_bill: "E-Way Bill No.",
            payment_term: "Payment Term",
            due: "Due",
            days: "Days",
            bill_to_party: "(Buyer) Bill to Party",
            ship_to_party: "Ship to Party",
            pan: "PAN No.",
            sr: "Sr",
            gst_rate: "GST",
            per: "Per",
            eoe: "E. & O.E.",
            total_qty: "Total Qty",
            taxable_amount: "Taxable Amount",
            cgst_amount: "CGST Amount",
            sgst_amount: "SGST Amount",
            igst_amount: "IGST Amount",
            grand_total: "Grand Total",
            bank_details: "Company Bank Details",
            account_no: "A/C",
            ifsc: "IFSC Code",
            branch: "Branch",
            amount_in_words: "Amount in words",
            note: "Note",
            terms: "Terms & Conditions",
            for_shop: "For",
            proprietor: "Proprietor / Auth Sign.",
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

/// The file name of one copy: `SAL-0001-2026-04-01-original.html`.
///
/// The copy is in the name so that printing three copies makes three files instead of one
/// file replaced twice: the duplicate a transporter is carrying must not be overwritten by the
/// triplicate the shop keeps.
pub fn copy_file_name(bill: &Bill, copy: Copy) -> String {
    format!("{}-{}-{}.html", bill.number, bill.date, copy.code())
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
    // The charges go on top of the discount and **inside** the taxable value, so they are read
    // before it -- the paper's own rows have to add up to the figure under them.
    for (label, amount) in [
        (labels.transport_charges, bill.charges.transport),
        (labels.packing_charges, bill.charges.packing),
        (labels.testing_charges, bill.charges.testing),
    ] {
        if amount > 0 {
            push_line(
                &mut out,
                &amount_row(TEXT_WIDTH, label, &text_amount(amount)),
            );
        }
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
    // TCS after the tax: it is collected on the whole consideration, and it is not GST.
    if prints_tcs(bill) {
        push_line(
            &mut out,
            &amount_row(TEXT_WIDTH, &tcs_label(bill, labels), &text_amount(bill.tcs)),
        );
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
/// Which of the three copies the reader is holding.
///
/// A tax invoice is printed three times and handed to three people: the buyer claims the input
/// credit on the **original**, the transporter carries the **duplicate**, and the shop files the
/// **triplicate**. The paper says which one it is, in a column of three boxes with one ticked.
/// Nothing else about the sheet changes -- it is one voucher, one set of figures, three sheets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Copy {
    /// For the buyer.
    #[default]
    Original,
    /// For the transporter or the supplier's file.
    Duplicate,
    /// For the shop's own file.
    Triplicate,
}

impl Copy {
    /// Every copy, in the order the boxes print.
    pub const ALL: [Copy; 3] = [Copy::Original, Copy::Duplicate, Copy::Triplicate];

    /// The word in the file name, which is ASCII and never translated: a folder of bills is
    /// read by a person and sorted by a machine.
    pub fn code(self) -> &'static str {
        match self {
            Copy::Original => "original",
            Copy::Duplicate => "duplicate",
            Copy::Triplicate => "triplicate",
        }
    }

    /// What this copy is called on the paper.
    pub fn label<'a>(self, labels: &Labels<'a>) -> &'a str {
        match self {
            Copy::Original => labels.copy_original,
            Copy::Duplicate => labels.copy_duplicate,
            Copy::Triplicate => labels.copy_triplicate,
        }
    }
}

/// The sheet as it has always been printed: the original, for the buyer.
pub fn to_html(bill: &Bill, labels: &Labels) -> String {
    to_html_copy(bill, labels, Copy::Original)
}

/// The sheet, saying which copy it is.
///
/// The order on the paper is the order a shop reads it: who is selling, what kind of document
/// this is and which copy, the block of numbers across the top, the two parties, the goods,
/// the sums, and the terms at the foot. Every figure is [`Bill`]'s; this function lays out and
/// nothing else.
pub fn to_html_copy(bill: &Bill, labels: &Labels, copy: Copy) -> String {
    let mut html = String::with_capacity(7_000);
    html.push_str("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str(&format!(
        "<title>{}</title>\n",
        escape(&format!("{} {}", bill.number, bill.seller.name))
    ));
    html.push_str(STYLE);
    html.push_str("</head>\n<body>\n<div class=\"sheet\">\n");

    letterhead(&mut html, bill, labels);
    title_bar(&mut html, bill, labels, copy);
    top_block(&mut html, bill, labels);
    parties(&mut html, bill, labels);
    goods(&mut html, bill, labels);
    bottom(&mut html, bill, labels);
    closing(&mut html, bill, labels);

    if let Some(line) = foreign_line(bill, labels, &money::format_paise(bill.total)) {
        html.push_str(&format!("<div class=\"fx\">{}</div>\n", escape(&line)));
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

/// The shop's own head: its name, what it deals in, where it is, how to reach it.
fn letterhead(html: &mut String, bill: &Bill, labels: &Labels) {
    html.push_str("<div class=\"letterhead\">\n");
    html.push_str(&format!(
        "<div class=\"shop-name\">{}</div>\n",
        escape(&bill.seller.name)
    ));
    if let Some(tagline) = &bill.seller.tagline {
        html.push_str(&format!(
            "<div class=\"tagline\">{}</div>\n",
            escape(tagline)
        ));
    }
    if let Some(address) = &bill.seller.address {
        html.push_str(&format!(
            "<div class=\"shop-addr\">{}</div>\n",
            escape(address)
        ));
    }
    let mut contact: Vec<String> = Vec::new();
    if let Some(phone) = &bill.seller.phone {
        contact.push(format!("{} : {}", escape(labels.mobile), escape(phone)));
    }
    if let Some(email) = &bill.seller.email {
        contact.push(format!("{} :- {}", escape(labels.email), escape(email)));
    }
    if !contact.is_empty() {
        html.push_str(&format!(
            "<div class=\"shop-contact\">{}</div>\n",
            contact.join(", ")
        ));
    }
    html.push_str("</div>\n");
}

/// The heading and the three copy boxes beside it.
fn title_bar(html: &mut String, bill: &Bill, labels: &Labels, copy: Copy) {
    html.push_str("<table class=\"titlebar\"><tr>\n");
    html.push_str(&format!(
        "<td class=\"doc-title\">{}</td>\n",
        escape(labels.title(bill.kind))
    ));
    html.push_str("<td class=\"copies\">\n");
    for one in Copy::ALL {
        // A ticked box and an empty one, drawn with entities so this file stays ASCII.
        let box_char = if one == copy { "&#9746;" } else { "&#9744;" };
        html.push_str(&format!(
            "<div>{} {}</div>\n",
            box_char,
            escape(one.label(labels))
        ));
    }
    html.push_str("</td>\n</tr></table>\n");
}

/// One label-and-value cell of the block across the top.
fn pair(label: &str, value: Option<&str>) -> String {
    format!(
        "<td class=\"k\">{}</td><td class=\"v\">{}</td>",
        escape(label),
        value.map(escape).unwrap_or_else(dash)
    )
}

/// The block a tax invoice carries: numbers the voucher does not hold, printed as dashes when
/// the shop has never filled them in.
fn top_block(html: &mut String, bill: &Bill, labels: &Labels) {
    let details = &bill.details;
    let term = details
        .payment_days
        .map(|days| format!("{days} {}", labels.days));
    html.push_str("<table class=\"block\">\n");
    for row in [
        [
            (labels.invoice_no, Some(bill.number.as_str())),
            (labels.date, Some(bill.date.as_str())),
            (labels.transport, details.transport.as_deref()),
        ],
        [
            (labels.po_no, details.po_no.as_deref()),
            (labels.po_date, details.po_date.as_deref()),
            (labels.lr_no, details.lr_no.as_deref()),
        ],
        [
            (labels.challan_no, details.challan_no.as_deref()),
            (labels.challan_date, details.challan_date.as_deref()),
            (labels.lr_date, details.lr_date.as_deref()),
        ],
        [
            (labels.payment_term, term.as_deref()),
            (labels.due, bill.due.as_deref()),
            (labels.vehicle, details.vehicle.as_deref()),
        ],
    ] {
        html.push_str("<tr>");
        for (label, value) in row {
            html.push_str(&pair(label, value));
        }
        html.push_str("</tr>\n");
    }
    html.push_str("</table>\n");
}

/// Two boxes side by side: where the bill goes and where the goods go.
fn parties(html: &mut String, bill: &Bill, labels: &Labels) {
    let buyer = &bill.buyer;
    html.push_str("<table class=\"parties\"><tr>\n<td>\n");
    html.push_str(&format!(
        "<div class=\"party-head\">{}</div>\n<div class=\"party-name\">{}</div>\n",
        escape(labels.bill_to_party),
        escape(&buyer.name)
    ));
    if let Some(address) = &buyer.address {
        html.push_str(&format!(
            "<div class=\"shop-addr\">{}</div>\n",
            escape(address)
        ));
    }
    let mut numbers: Vec<String> = Vec::new();
    if let Some(gstin) = &buyer.gstin {
        numbers.push(format!("{} : {}", escape(labels.gstin), escape(gstin)));
    }
    if let Some(state) = &buyer.state_code {
        numbers.push(format!("{} : {}", escape(labels.state), escape(state)));
    }
    if !numbers.is_empty() {
        html.push_str(&format!(
            "<div class=\"nums\">{}</div>\n",
            numbers.join(" &nbsp; ")
        ));
    }
    if let Some(pan) = &buyer.pan {
        html.push_str(&format!(
            "<div class=\"nums\">{} : {}</div>\n",
            escape(labels.pan),
            escape(pan)
        ));
    }

    // Where the goods actually go. A shop that has not said gets the buyer's own address,
    // because that is where the goods go unless somebody writes otherwise.
    html.push_str("</td>\n<td>\n");
    html.push_str(&format!(
        "<div class=\"party-head\">{}</div>\n",
        escape(labels.ship_to_party)
    ));
    let ship_to = buyer.ship_to.as_ref().or(buyer.address.as_ref());
    match ship_to {
        Some(address) => html.push_str(&format!(
            "<div class=\"shop-addr\">{}</div>\n",
            escape(address)
        )),
        None => html.push_str(&format!("<div>{}</div>\n", dash())),
    }
    if let Some(state) = &buyer.state_code {
        html.push_str(&format!(
            "<div class=\"nums\">{} : {}</div>\n",
            escape(labels.state),
            escape(state)
        ));
    }
    if let Some(eway) = &bill.details.eway_bill {
        html.push_str(&format!(
            "<div class=\"nums\">{} : {}</div>\n",
            escape(labels.eway_bill),
            escape(eway)
        ));
    }
    html.push_str("</td>\n</tr></table>\n");
}

/// The goods, one row a line, with the tax rate each line was charged at.
fn goods(html: &mut String, bill: &Bill, labels: &Labels) {
    html.push_str("<table class=\"items\">\n<thead><tr>");
    html.push_str(&format!("<th class=\"num\">{}</th>", escape(labels.sr)));
    html.push_str(&format!("<th>{}</th>", escape(labels.col_description)));
    html.push_str(&format!("<th>{}</th>", escape(labels.col_hsn)));
    html.push_str(&format!(
        "<th class=\"num\">{}</th>",
        escape(labels.gst_rate)
    ));
    html.push_str(&format!(
        "<th class=\"num\">{}</th>",
        escape(labels.col_qty)
    ));
    html.push_str(&format!(
        "<th class=\"num\">{}</th>",
        escape(labels.col_rate)
    ));
    html.push_str(&format!("<th>{}</th>", escape(labels.per)));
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
            "<td class=\"num\">{}%</td>",
            escape(&money::rate_text(line.gst_rate_bp))
        ));
        html.push_str(&format!(
            "<td class=\"num\">{}</td>",
            line.quantity
                .map(|qty| escape(&quantity_text(qty)))
                .unwrap_or_else(dash)
        ));
        html.push_str(&format!(
            "<td class=\"num\">{}</td>",
            line.rate
                .map(|rate| escape(&money::format_paise(rate)))
                .unwrap_or_else(dash)
        ));
        html.push_str(&format!(
            "<td>{}</td>",
            line.unit.as_deref().map(escape).unwrap_or_else(dash)
        ));
        html.push_str(&format!(
            "<td class=\"num\">{}</td>",
            escape(&money::format_paise(line.amount))
        ));
        html.push_str("</tr>\n");
    }
    html.push_str("</tbody>\n</table>\n");

    html.push_str(&format!(
        "<div class=\"items-foot\"><span>{}</span><span>{} : {}</span></div>\n",
        escape(labels.eoe),
        escape(labels.total_qty),
        escape(&quantity_total(bill.total_quantity))
    ));
}

/// What went out of the shop, to three decimals the way a quantity is written on a bill:
/// `330.000`, not `330` and not `0.33`.
fn quantity_total(milli: i64) -> String {
    format!("{}.{:03}", milli / 1_000, (milli % 1_000).abs())
}

/// `TCS (0%)`: the row's own name and the rate the bill collected at, which is `0` on nearly
/// every bill and is printed anyway -- the sample this was built against prints `0.00` there, and
/// a number that only sometimes has a row is a number nobody can find (m103).
fn tcs_label(bill: &Bill, labels: &Labels<'_>) -> String {
    format!("{} ({}%)", labels.tcs, money::rate_text(bill.tcs_bp))
}

/// True when the bill should print a TCS row at all: a sale always does, at 0.00 when it
/// collected none; anything else only when it collected some.
fn prints_tcs(bill: &Bill) -> bool {
    bill.tcs != 0 || bill.kind == VoucherType::Sale
}

/// The two blocks at the foot of the goods: who the shop is on paper, and what the bill adds up
/// to.
fn bottom(html: &mut String, bill: &Bill, labels: &Labels) {
    html.push_str("<table class=\"bottom\"><tr>\n<td class=\"who\">\n");
    let seller = &bill.seller;
    if let Some(pan) = seller
        .pan
        .clone()
        .or_else(|| pan_from_gstin(seller.gstin.as_deref()))
    {
        html.push_str(&format!(
            "<div>{} : {}</div>\n",
            escape(labels.pan),
            escape(&pan)
        ));
    }
    if let Some(gstin) = &seller.gstin {
        html.push_str(&format!(
            "<div>{} : {}</div>\n",
            escape(labels.gstin),
            escape(gstin)
        ));
    }
    let mut bank: Vec<String> = Vec::new();
    if let Some(name) = &seller.bank_name {
        bank.push(escape(name));
    }
    if let Some(account) = &seller.bank_account {
        bank.push(format!(
            "{} : {}",
            escape(labels.account_no),
            escape(account)
        ));
    }
    if let Some(ifsc) = &seller.bank_ifsc {
        bank.push(format!("{} : {}", escape(labels.ifsc), escape(ifsc)));
    }
    if let Some(branch) = &seller.bank_branch {
        bank.push(format!("{} : {}", escape(labels.branch), escape(branch)));
    }
    if !bank.is_empty() {
        html.push_str(&format!(
            "<div class=\"bank-head\">{} :-</div>\n",
            escape(labels.bank_details)
        ));
        html.push_str(&format!("<div>{}</div>\n", bank.join("<br>")));
    }
    html.push_str("</td>\n<td class=\"sums\">\n");
    sums(html, bill, labels);
    html.push_str("</td>\n</tr></table>\n");
}

/// The figures: what the goods were worth, the tax rate-wise, the paisa the rounding moved, and
/// what the buyer pays.
fn sums(html: &mut String, bill: &Bill, labels: &Labels) {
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
    for (label, amount) in [
        (labels.transport_charges, bill.charges.transport),
        (labels.packing_charges, bill.charges.packing),
        (labels.testing_charges, bill.charges.testing),
    ] {
        if amount > 0 {
            html.push_str(&format!(
                "<tr><td>{}</td><td class=\"num\">{}</td></tr>\n",
                escape(label),
                escape(&money::format_paise(amount))
            ));
        }
    }
    html.push_str(&format!(
        "<tr><td>{}</td><td class=\"num\">{}</td></tr>\n",
        escape(labels.taxable_amount),
        escape(&money::format_paise(bill.taxable))
    ));
    for row in &bill.tax_rows {
        if bill.intra_state {
            html.push_str(&format!(
                "<tr><td>{} : {}%</td><td class=\"num\">{}</td></tr>\n",
                escape(labels.cgst_amount),
                escape(&money::rate_text(row.rate_bp / 2)),
                escape(&money::format_paise(row.cgst))
            ));
            html.push_str(&format!(
                "<tr><td>{} : {}%</td><td class=\"num\">{}</td></tr>\n",
                escape(labels.sgst_amount),
                escape(&money::rate_text(row.rate_bp / 2)),
                escape(&money::format_paise(row.sgst))
            ));
        } else {
            html.push_str(&format!(
                "<tr><td>{} : {}%</td><td class=\"num\">{}</td></tr>\n",
                escape(labels.igst_amount),
                escape(&money::rate_text(row.rate_bp)),
                escape(&money::format_paise(row.igst))
            ));
        }
    }
    if prints_tcs(bill) {
        html.push_str(&format!(
            "<tr><td>{}</td><td class=\"num\">{}</td></tr>\n",
            escape(&tcs_label(bill, labels)),
            escape(&money::format_paise(bill.tcs))
        ));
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
        escape(labels.grand_total),
        escape(&money::format_paise(bill.total))
    ));
    html.push_str("</table>\n");
}

/// The foot of the sheet: the total in words, the narration, the terms numbered, and the line
/// the shop signs.
fn closing(html: &mut String, bill: &Bill, labels: &Labels) {
    html.push_str(&format!(
        "<div class=\"words\">{} : ({})</div>\n",
        escape(labels.amount_in_words),
        escape(&bill.in_words)
    ));
    if !bill.narration.trim().is_empty() {
        html.push_str(&format!(
            "<div class=\"note\">{} : {}</div>\n",
            escape(labels.note),
            escape(&bill.narration)
        ));
    }
    if let Some(footer) = &bill.seller.footer {
        html.push_str(&format!("<div class=\"footer\">{}</div>\n", escape(footer)));
    }

    html.push_str("<table class=\"terms\"><tr>\n<td class=\"tc\">\n");
    let terms: Vec<&str> = bill
        .seller
        .terms
        .as_deref()
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if !terms.is_empty() {
        html.push_str(&format!(
            "<div class=\"tc-head\">{}</div>\n<ol>\n",
            escape(labels.terms)
        ));
        for term in terms {
            html.push_str(&format!("<li>{}</li>\n", escape(term)));
        }
        html.push_str("</ol>\n");
    }
    html.push_str("</td>\n<td class=\"sign\">\n");
    html.push_str(&format!(
        "<div class=\"for\">{} : {}</div>\n<div class=\"prop\">{}</div>\n",
        escape(labels.for_shop),
        escape(&bill.seller.name),
        escape(labels.proprietor)
    ));
    html.push_str("</td>\n</tr></table>\n");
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
    for (label, amount) in [
        (labels.transport_charges, bill.charges.transport),
        (labels.packing_charges, bill.charges.packing),
        (labels.testing_charges, bill.charges.testing),
    ] {
        if amount > 0 {
            thermal_row(&mut html, label, &money::format_paise(amount));
        }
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
    if prints_tcs(bill) {
        thermal_row(
            &mut html,
            &tcs_label(bill, labels),
            &money::format_paise(bill.tcs),
        );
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
.letterhead { text-align: center; }
.tagline { font-size: 11px; margin-top: 1mm; }
.shop-addr { font-size: 11px; margin-top: 1mm; white-space: pre-line; }
.shop-contact { font-size: 11px; margin-top: 1mm; }
.titlebar { margin-top: 3mm; }
.titlebar td { vertical-align: middle; }
.doc-title { font-size: 15px; font-weight: 700; letter-spacing: .06em; text-align: center; }
.copies { width: 62mm; font-size: 10px; }
.copies div { white-space: nowrap; }
.block { margin-top: 0; }
.block td { padding: 1mm 2mm; }
.block td.k { width: 24mm; color: #444; }
.parties td { width: 50%; vertical-align: top; }
.party-head { font-weight: 700; text-align: center; background: #f4f4f4; }
.party-name { font-weight: 600; margin-top: 1mm; }
.nums { font-size: 11px; margin-top: 1mm; }
.items-foot { display: flex; justify-content: space-between; font-size: 11px; margin-top: 1mm; }
.bottom { margin-top: 2mm; }
.bottom td { vertical-align: top; }
.bottom td.who { width: 52%; font-size: 11px; }
.bottom td.sums { width: 48%; }
.bank-head { font-weight: 700; margin-top: 2mm; }
.totals { width: 100%; margin: 0; }
.words { font-style: italic; margin-top: 3mm; }
.note { margin-top: 1mm; font-size: 11px; }
.terms { margin-top: 3mm; }
.terms td.tc { width: 62%; vertical-align: top; font-size: 11px; }
.terms td.sign { width: 38%; vertical-align: top; text-align: center; }
.tc-head { font-weight: 700; }
.terms ol { margin: 1mm 0 0; padding-left: 5mm; }
.for { font-weight: 700; margin-top: 2mm; }
.prop { margin-top: 14mm; font-size: 11px; }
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
            charges: crate::voucher::Charges::NONE,
            tcs_bp: 0,
            tcs: 0,
            tax_rows: Vec::new(),
            tax_total: 0,
            total: 0,
            in_words: String::new(),
            fx: None,
            intra_state: true,
            notes: Vec::new(),
            details: crate::bill_details::BillDetails::default(),
            due: None,
            total_quantity: 0,
        };
        assert_eq!(file_name(&bill), "SAL-0007-2026-04-01.html");
        assert_eq!(
            copy_file_name(&bill, Copy::Duplicate),
            "SAL-0007-2026-04-01-duplicate.html",
            "three copies, three files"
        );
    }

    /// A bill with everything a tax invoice carries, so the sheet can be read for it.
    fn a_full_bill() -> crate::bill::Bill {
        use crate::bill::{Bill, Buyer, Seller};
        Bill {
            seller: Seller {
                name: "Assent Steel".to_string(),
                gstin: Some("27AABCCIS91G1ZR".to_string()),
                state_code: Some("27".to_string()),
                address: Some("15, Patel Mansion, Mumbai-400004".to_string()),
                phone: Some("7874603008".to_string()),
                email: Some("assentsteel8@gmail.com".to_string()),
                footer: None,
                tagline: Some("Stockiest of ferrous and non-ferrous steel".to_string()),
                pan: None,
                bank_name: Some("IBBI Bank".to_string()),
                bank_account: Some("1577102000023302".to_string()),
                bank_ifsc: Some("IBA00001577".to_string()),
                bank_branch: Some("Vasai (East)".to_string()),
                terms: Some(
                    "Goods once sold will not be taken back.\nSubject to Mumbai jurisdiction."
                        .to_string(),
                ),
            },
            buyer: Buyer {
                name: "Innovative Automation".to_string(),
                gstin: Some("27AABCCIS91G1ZR".to_string()),
                state_code: Some("27".to_string()),
                registered: true,
                address: Some("Shed 108, Bhoor Road, Pune 412205".to_string()),
                ship_to: Some("Shed 183, Gut 194, Bhoor Road, Pune 412205".to_string()),
                pan: None,
            },
            kind: VoucherType::Sale,
            number: "134/2026-27".to_string(),
            date: "2026-12-24".to_string(),
            narration: "Steel tubes".to_string(),
            lines: vec![crate::bill::BillLine {
                description: "SWRF A105".to_string(),
                hsn: Some("7307".to_string()),
                unit: Some("PCS".to_string()),
                quantity: Some(10_000),
                rate: Some(11_500),
                amount: 115_000,
                gst_rate_bp: 1_800,
            }],
            itemised: true,
            gross: 115_000,
            discount: 0,
            taxable: 115_000,
            round_off: 0,
            charges: crate::voucher::Charges::NONE,
            tcs_bp: 0,
            tcs: 0,
            tax_rows: vec![crate::bill::TaxRow {
                rate_bp: 1_800,
                taxable: 115_000,
                cgst: 10_350,
                sgst: 10_350,
                igst: 0,
            }],
            tax_total: 20_700,
            total: 135_700,
            in_words: "Rupees One Thousand Three Hundred Fifty Seven Only".to_string(),
            fx: None,
            intra_state: true,
            notes: Vec::new(),
            details: crate::bill_details::BillDetails {
                po_no: Some("PO/26-27/782".to_string()),
                po_date: Some("2026-12-04".to_string()),
                challan_no: Some("134/2026-27".to_string()),
                challan_date: Some("2026-12-24".to_string()),
                transport: Some("ACPL Transport".to_string()),
                lr_no: Some("LR-77".to_string()),
                lr_date: Some("2026-12-25".to_string()),
                vehicle: Some("MH-04-AB-1234".to_string()),
                eway_bill: Some("2423 5662 3403".to_string()),
                payment_days: Some(30),
            },
            due: Some("2027-01-23".to_string()),
            total_quantity: 10_000,
        }
    }

    #[test]
    fn the_block_across_the_top_prints_every_field_the_voucher_does_not_hold() {
        let html = to_html(&a_full_bill(), &Labels::english());
        for expected in [
            "P.O. No.",
            "PO/26-27/782",
            "P.O. Date",
            "Challan No.",
            "Transport Name",
            "ACPL Transport",
            "L.R. No.",
            "LR-77",
            "L.R. Date",
            "Vehicle No.",
            "MH-04-AB-1234",
            "E-Way Bill No.",
            "2423 5662 3403",
            "Payment Term",
            "30 Days",
            "Due",
            "2027-01-23",
        ] {
            assert!(html.contains(expected), "{expected} is not on the sheet");
        }
    }

    #[test]
    fn the_letterhead_terms_bank_and_signature_are_on_the_sheet() {
        let html = to_html(&a_full_bill(), &Labels::english());
        for expected in [
            "Stockiest of ferrous and non-ferrous steel",
            "IBBI Bank",
            "1577102000023302",
            "IBA00001577",
            "Vasai (East)",
            "Terms &amp; Conditions",
            "<li>Goods once sold will not be taken back.</li>",
            "<li>Subject to Mumbai jurisdiction.</li>",
            "For : Assent Steel",
            "Proprietor / Auth Sign.",
            "Total Qty : 10.000",
        ] {
            assert!(html.contains(expected), "{expected} is not on the sheet");
        }
    }

    #[test]
    fn both_parties_print_their_address_and_their_pan() {
        let html = to_html(&a_full_bill(), &Labels::english());
        assert!(html.contains("(Buyer) Bill to Party"), "the buyer box");
        assert!(html.contains("Ship to Party"), "the ship-to box");
        assert!(
            html.contains("Shed 183, Gut 194, Bhoor Road, Pune 412205"),
            "the goods go where the ship-to says"
        );
        // The PAN is never typed: it is characters three to twelve of the GSTIN.
        assert!(
            html.contains("PAN No. : AABCCIS91G"),
            "the PAN is read off the GSTIN"
        );
    }

    #[test]
    fn a_party_with_no_ship_to_ships_to_its_own_address() {
        let mut bill = a_full_bill();
        bill.buyer.ship_to = None;
        let html = to_html(&bill, &Labels::english());
        assert!(html.contains("Shed 108, Bhoor Road, Pune 412205"));
    }

    #[test]
    fn a_bill_nobody_filled_in_prints_dashes_and_not_blanks() {
        let mut bill = a_full_bill();
        bill.details = crate::bill_details::BillDetails::default();
        bill.due = None;
        let html = to_html(&bill, &Labels::english());
        assert!(html.contains("<td class=\"v\">-</td>"), "a dash, not a gap");
        assert!(!html.contains("2027-01-23"), "no due date was given");
    }

    #[test]
    fn the_copy_that_is_ticked_is_the_copy_asked_for() {
        let bill = a_full_bill();
        let labels = Labels::english();
        let original = to_html_copy(&bill, &labels, Copy::Original);
        let triplicate = to_html_copy(&bill, &labels, Copy::Triplicate);
        assert_eq!(
            original.matches("&#9746;").count(),
            1,
            "one box is ticked, never two"
        );
        assert_eq!(triplicate.matches("&#9746;").count(), 1);
        assert!(
            original.contains("&#9746; Original for Recipient"),
            "the original is ticked on the original"
        );
        assert!(
            triplicate.contains("&#9746; Triplicate for Supplier"),
            "and the triplicate on the triplicate"
        );
        assert!(
            to_html(&bill, &labels).contains("&#9746; Original for Recipient"),
            "a plain print is the original"
        );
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
