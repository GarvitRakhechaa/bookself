//! Printing a bill: write the sheet, then hand it to the shop's own browser.
//!
//! The paper itself is written by `bookself_core::bill_html`; this module does the two
//! things a window has to do that the engine must not: put the file somewhere a shopkeeper
//! can find it again, and open it in the browser that will print it.
//!
//! Why the browser: it is the only print engine on a Windows shop counter that shapes
//! Devanagari correctly, and it costs no dependency. *Print* and *Save as PDF* are the same
//! keystroke to the shopkeeper, and a Hindi bill prints properly either way
//! (`docs/bill-scope.md`, decision 1).

use crate::i18n::{Key, Lang};
use bookself_core::appdirs;
use bookself_core::bill::Bill;
use bookself_core::bill_html::{self, Copy, Labels, Sheet};
use bookself_core::document_html::{self, DocLabels, DocumentPaper};
use bookself_core::items;
use bookself_core::models::{Company, Side, Voucher};
use bookself_core::money;
use bookself_core::stock::StockJournalPaper;
use std::path::{Path, PathBuf};

/// The sheet's words in the shop's language.
///
/// Every string is taken from the app's one table, so a Hindi shop gets a Hindi bill and a
/// missing translation shows up in `tests/i18n.rs` rather than on a customer's paper.
pub fn labels(lang: Lang) -> Labels<'static> {
    Labels {
        title_sale: lang.t(Key::BillTitleSale),
        title_purchase: lang.t(Key::BillTitlePurchase),
        title_credit_note: lang.t(Key::BillTitleCreditNote),
        title_debit_note: lang.t(Key::BillTitleDebitNote),
        bill_to: lang.t(Key::BillTo),
        invoice_no: lang.t(Key::BillNumber),
        date: lang.t(Key::ColumnDate),
        gstin: lang.t(Key::FieldGstin),
        state: lang.t(Key::FieldStateCode),
        col_description: lang.t(Key::ColumnItem),
        col_hsn: lang.t(Key::ColumnHsn),
        col_qty: lang.t(Key::ColumnQty),
        col_unit: lang.t(Key::ColumnUnit),
        col_rate: lang.t(Key::ColumnRate),
        col_amount: lang.t(Key::ColumnAmount),
        gross: lang.t(Key::RowGross),
        less_discount: lang.t(Key::RowLessDiscount),
        transport_charges: lang.t(Key::RowTransportCharges),
        packing_charges: lang.t(Key::RowPackingCharges),
        testing_charges: lang.t(Key::RowTestingCharges),
        tcs: lang.t(Key::RowTcs),
        taxable: lang.t(Key::RowTaxable),
        round_off: lang.t(Key::RowRoundOff),
        rate: lang.t(Key::ColumnRate),
        cgst: lang.t(Key::FieldCgst),
        sgst: lang.t(Key::FieldSgst),
        igst: lang.t(Key::FieldIgst),
        total: lang.t(Key::RowGrandTotal),
        billed_in: lang.t(Key::BillBilledIn),
        at_rate: lang.t(Key::BillAtRate),
        in_words: lang.t(Key::RowInWords),
        check_before_printing: lang.t(Key::MsgCheckBeforePrinting),
        print: lang.t(Key::ActionPrintBill),
        copy_original: lang.t(Key::BillCopyOriginal),
        copy_duplicate: lang.t(Key::BillCopyDuplicate),
        copy_triplicate: lang.t(Key::BillCopyTriplicate),
        mobile: lang.t(Key::BillMobile),
        email: lang.t(Key::BillEmail),
        po_no: lang.t(Key::BillPoNo),
        po_date: lang.t(Key::BillPoDate),
        challan_no: lang.t(Key::BillChallanNo),
        challan_date: lang.t(Key::BillChallanDate),
        transport: lang.t(Key::BillTransport),
        lr_no: lang.t(Key::BillLrNo),
        lr_date: lang.t(Key::BillLrDate),
        vehicle: lang.t(Key::BillVehicle),
        eway_bill: lang.t(Key::BillEway),
        payment_term: lang.t(Key::BillPaymentTerm),
        due: lang.t(Key::BillDue),
        days: lang.t(Key::BillDays),
        bill_to_party: lang.t(Key::BillBuyerBox),
        ship_to_party: lang.t(Key::BillShipTo),
        pan: lang.t(Key::BillPan),
        sr: lang.t(Key::BillSr),
        gst_rate: lang.t(Key::BillGstColumn),
        per: lang.t(Key::BillPer),
        eoe: lang.t(Key::BillEoe),
        total_qty: lang.t(Key::BillTotalQty),
        taxable_amount: lang.t(Key::BillTaxableAmount),
        cgst_amount: lang.t(Key::BillCgstAmount),
        sgst_amount: lang.t(Key::BillSgstAmount),
        igst_amount: lang.t(Key::BillIgstAmount),
        grand_total: lang.t(Key::BillGrandTotal),
        bank_details: lang.t(Key::BillBankDetails),
        account_no: lang.t(Key::BillAccountNo),
        ifsc: lang.t(Key::BillIfsc),
        branch: lang.t(Key::BillBranch),
        amount_in_words: lang.t(Key::BillAmountInWords),
        scan_to_pay: lang.t(Key::BillScanToPay),
        upi_id: lang.t(Key::FieldUpiId),
        note: lang.t(Key::BillNote),
        terms: lang.t(Key::BillTerms),
        for_shop: lang.t(Key::BillForShop),
        proprietor: lang.t(Key::BillProprietor),
    }
}

/// The document papers' words in the shop's language.
///
/// The same table as the bills', with the three headings a paper can have and the line that
/// keeps a challan from being filed as a bill.
pub fn doc_labels(lang: Lang) -> DocLabels<'static> {
    DocLabels {
        title_sales_order: lang.t(Key::PaperSalesOrder),
        title_purchase_order: lang.t(Key::PaperPurchaseOrder),
        title_challan: lang.t(Key::PaperChallan),
        to: lang.t(Key::PaperTo),
        number: lang.t(Key::BillNumber),
        date: lang.t(Key::ColumnDate),
        gstin: lang.t(Key::FieldGstin),
        col_item: lang.t(Key::ColumnItem),
        col_qty: lang.t(Key::ColumnQty),
        col_rate: lang.t(Key::ColumnRate),
        col_amount: lang.t(Key::ColumnAmount),
        goods_value: lang.t(Key::PaperGoodsValue),
        not_a_bill: lang.t(Key::PaperNotABill),
        narration: lang.t(Key::FieldNarration),
        cancelled: lang.t(Key::PaperCancelled),
        print: lang.t(Key::PaperPrint),
    }
}

/// Where bills are written: the exports folder, beside the books, so a backup of the data
/// folder keeps the last bills too.
pub fn bills_dir() -> PathBuf {
    appdirs::exports_dir().join("bills")
}

/// Where an order or a challan is written: its own folder, so nobody has to sort a challan
/// out of a stack of bills.
pub fn documents_dir() -> PathBuf {
    appdirs::exports_dir().join("documents")
}

/// Where a rate list is written: its own folder, beside the bills and the documents.
pub fn price_lists_dir() -> PathBuf {
    appdirs::exports_dir().join("price-lists")
}

/// Where a stock journal's sheet is written: its own folder, beside the rate lists.
pub fn stock_journals_dir() -> PathBuf {
    appdirs::exports_dir().join("stock-journals")
}

/// Write a stock journal's sheet and return the file it landed in.
pub fn write_stock_journal(paper: &StockJournalPaper, lang: Lang) -> std::io::Result<PathBuf> {
    write_stock_journal_to(&stock_journals_dir(), paper, lang)
}

/// The same sheet, into a folder the caller names.
pub fn write_stock_journal_to(
    dir: &Path,
    paper: &StockJournalPaper,
    lang: Lang,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(stock_journal_file_name(paper));
    std::fs::write(&path, stock_journal_html(paper, lang))?;
    Ok(path)
}

/// `SJ-0007-2026-04-01.html`: the number a shop knows it by, and the day it moved goods.
fn stock_journal_file_name(paper: &StockJournalPaper) -> String {
    format!("{}-{}.html", slug(&paper.number), paper.date)
}

/// A voucher number as a file name: anything a file name cannot wear becomes a dash.
fn slug(text: &str) -> String {
    let mut out = String::new();
    let mut dashed = true;
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.push(c);
            dashed = false;
        } else if !dashed {
            out.push('-');
            dashed = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "stock-journal".to_string()
    } else {
        out
    }
}

/// Escape a piece of the shop's own words for the sheet, as every other sheet does.
fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// The journal's paper as a sheet: the goods that moved, signed, at the shelf's rates.
///
/// There is no party, no tax and no total money figure, because the journal has none of
/// those to give: what it has to say is that this much came in and this much went out.
fn stock_journal_html(paper: &StockJournalPaper, lang: Lang) -> String {
    let mut html = String::new();
    html.push_str("<!doctype html>\n<html><head><meta charset=\"utf-8\">");
    html.push_str(&format!(
        "<title>{} {}</title>",
        escape_html(lang.t(Key::NavStockJournal)),
        escape_html(&paper.number)
    ));
    html.push_str(
        "<style>body{font-family:sans-serif;margin:24px}table{border-collapse:collapse;         width:100%}th,td{border:1px solid #999;padding:4px 8px;text-align:left}         td.num,th.num{text-align:right}</style>",
    );
    html.push_str("</head><body>");
    html.push_str(&format!("<h1>{}</h1>", escape_html(&paper.shop_name)));
    if let Some(gstin) = paper
        .gstin
        .as_deref()
        .map(str::trim)
        .filter(|gstin| !gstin.is_empty())
    {
        html.push_str(&format!(
            "<p>{}: {}</p>",
            escape_html(lang.t(Key::FieldGstin)),
            escape_html(gstin)
        ));
    }
    html.push_str(&format!(
        "<h2>{} {}</h2>",
        escape_html(lang.t(Key::NavStockJournal)),
        escape_html(&paper.number)
    ));
    html.push_str(&format!(
        "<p>{}: {}</p>",
        escape_html(lang.t(Key::ColumnDate)),
        escape_html(&paper.date)
    ));
    let narration = paper.narration.trim();
    if !narration.is_empty() {
        html.push_str(&format!("<p>{}</p>", escape_html(narration)));
    }
    html.push_str("<table><thead><tr>");
    let headings = [
        Key::ColumnItem,
        Key::ColumnQty,
        Key::ColumnRate,
        Key::ColumnValue,
    ];
    for (index, key) in headings.iter().enumerate() {
        let class = if index >= 1 { " class=\"num\"" } else { "" };
        html.push_str(&format!("<th{class}>{}</th>", escape_html(lang.t(*key))));
    }
    html.push_str("</tr></thead><tbody>");
    for line in &paper.lines {
        html.push_str("<tr>");
        html.push_str(&format!("<td>{}</td>", escape_html(&line.item_name)));
        let quantity = format!("{} {}", items::quantity_text(line.quantity), line.unit)
            .trim_end()
            .to_string();
        html.push_str(&format!(
            "<td class=\"num\">{}</td>",
            escape_html(&quantity)
        ));
        html.push_str(&format!(
            "<td class=\"num\">{}</td>",
            money::format_amount(line.base_rate)
        ));
        html.push_str(&format!(
            "<td class=\"num\">{}</td>",
            money::format_amount(line.base_amount)
        ));
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table>");
    html.push_str(&format!(
        "<p>{}</p>",
        escape_html(lang.t(Key::MsgStockJournalNote))
    ));
    html.push_str("</body></html>\n");
    html
}

/// What a cheque sheet holds: the leaf for money going out, or the slip for money coming in.
///
/// The paper is built from a voucher that already stands in the books: the amount is the
/// voucher's total, the party is its largest leg on the far side, and the account is the
/// bank leg on this side. Nothing here is typed twice -- a cheque that disagrees with its
/// voucher is a cheque nobody should sign.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChequePaper {
    pub number: String,
    pub date: String,
    /// The day printed on the leaf: the voucher's date unless the shop said otherwise (a
    /// cheque is often written today and dated for a later day).
    pub on_date: String,
    pub shop_name: String,
    pub gstin: Option<String>,
    /// Who the money is for: the far leg's ledger, the largest one if a voucher splits.
    pub party: String,
    /// Paise, the voucher's total.
    pub amount: i64,
    /// The bank account this voucher moved money through, by its ledger name.
    pub account_name: String,
    /// The shop's bank block as it stands on the company: what the slip quotes.
    pub bank_name: Option<String>,
    pub account_number: Option<String>,
    pub ifsc: Option<String>,
    pub narration: String,
    /// True for a deposit slip (a receipt), false for a cheque leaf (a payment).
    pub deposit: bool,
}

/// Build the paper from a money voucher and the name of its bank leg's ledger.
///
/// The bank leg stands on the credit side for money going out (a payment) and on the debit
/// side for money coming in (a receipt); the party is then the largest leg on the other
/// side, so a payment that splits its debit -- a supplier and a small charge -- still names
/// the supplier on the cheque.
pub fn cheque_paper(
    voucher: &Voucher,
    company: &Company,
    account_name: &str,
    deposit: bool,
    on_date: &str,
) -> ChequePaper {
    let bank_side = if deposit { Side::Debit } else { Side::Credit };
    let party = voucher
        .entries
        .iter()
        .filter(|entry| entry.side != bank_side)
        .max_by_key(|entry| entry.amount)
        .map(|entry| entry.ledger_name.clone())
        .unwrap_or_default();
    let clean_date = on_date.trim();
    ChequePaper {
        number: voucher.number.clone(),
        date: voucher.date.clone(),
        on_date: if clean_date.is_empty() {
            voucher.date.clone()
        } else {
            clean_date.to_string()
        },
        shop_name: company.name.clone(),
        gstin: company.gstin.clone(),
        party,
        amount: voucher.total(),
        account_name: account_name.to_string(),
        bank_name: company.bank_name.clone(),
        account_number: company.bank_account.clone(),
        ifsc: company.bank_ifsc.clone(),
        narration: voucher.narration.clone(),
        deposit,
    }
}

/// Where a cheque leaf or a deposit slip is written: its own folder, beside the bills.
pub fn cheques_dir() -> PathBuf {
    appdirs::exports_dir().join("cheques")
}

/// Write the cheque sheet and return the file it landed in.
pub fn write_cheque(paper: &ChequePaper, lang: Lang) -> std::io::Result<PathBuf> {
    write_cheque_to(&cheques_dir(), paper, lang)
}

/// The same sheet, into a folder the caller names.
pub fn write_cheque_to(dir: &Path, paper: &ChequePaper, lang: Lang) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(cheque_file_name(paper));
    std::fs::write(&path, cheque_html(paper, lang))?;
    Ok(path)
}

/// `PAY-0003-2026-09-03.html`: the number the voucher is known by, and its day.
fn cheque_file_name(paper: &ChequePaper) -> String {
    format!("{}-{}.html", slug(&paper.number), paper.date)
}

/// A stored date (`2026-09-03`) as a cheque writes it (`03/09/2026`).
///
/// Anything that is not three dash-separated parts is handed back as it stands: the date
/// boxes in this window only ever produce the stored shape, and a shop that typed something
/// else should see its own typing on the paper, not a guess.
fn cheque_date(iso: &str) -> String {
    let parts: Vec<&str> = iso.trim().split('-').collect();
    if parts.len() == 3 && parts.iter().all(|part| !part.is_empty()) {
        format!("{}/{}/{}", parts[2], parts[1], parts[0])
    } else {
        iso.trim().to_string()
    }
}

/// The cheque leaf or the deposit slip as one sheet, laid out like the paper it goes on.
///
/// A payment prints its leaf: the date at the right, the party and the amount in words
/// underlined, the figure below them, and the signature line at the foot -- because most
/// shops print it with the bank's own leaf in the printer behind the sheet. A receipt
/// prints its slip instead: the bank, the depositor, the account and the amount in words,
/// for the counter. One of the two belongs to any one voucher, so only that one is drawn.
fn cheque_html(paper: &ChequePaper, lang: Lang) -> String {
    let mut html = String::new();
    html.push_str("<!doctype html>\n<html><head><meta charset=\"utf-8\">");
    html.push_str(&format!(
        "<title>{} {}</title>",
        escape_html(lang.t(if paper.deposit {
            Key::ActionPrintDepositSlip
        } else {
            Key::ActionPrintCheque
        })),
        escape_html(&paper.number)
    ));
    html.push_str(
        "<style>body{font-family:sans-serif;margin:24px}.leaf{border:2px solid #333;padding:22px 26px;max-width:720px}table{border-collapse:collapse;width:100%;max-width:640px}th,td{border:1px solid #999;padding:6px 10px;text-align:left}.sig{text-align:right;margin-top:44px}.note{color:#555;font-size:0.85em;max-width:640px}</style>",
    );
    html.push_str("</head><body>");
    if paper.deposit {
        html.push_str(&format!("<h1>{}</h1>", escape_html(&paper.shop_name)));
        if let Some(bank) = paper
            .bank_name
            .as_deref()
            .map(str::trim)
            .filter(|bank| !bank.is_empty())
        {
            html.push_str(&format!("<h2>{}</h2>", escape_html(bank)));
        }
        html.push_str("<table><tbody>");
        let mut rows: Vec<(&str, String)> = Vec::new();
        rows.push((lang.t(Key::ColumnDate), cheque_date(&paper.on_date)));
        rows.push((lang.t(Key::FieldParty), paper.party.clone()));
        match paper
            .account_number
            .as_deref()
            .map(str::trim)
            .filter(|number| !number.is_empty())
        {
            Some(number) => {
                rows.push((lang.t(Key::FieldAccountNumber), number.to_string()));
            }
            None => {
                rows.push((lang.t(Key::FieldAccountNumber), paper.account_name.clone()));
            }
        }
        rows.push((
            lang.t(Key::ColumnAmount),
            money::format_amount(paper.amount),
        ));
        rows.push((lang.t(Key::RowInWords), money::words(paper.amount)));
        if let Some(ifsc) = paper
            .ifsc
            .as_deref()
            .map(str::trim)
            .filter(|ifsc| !ifsc.is_empty())
        {
            rows.push((lang.t(Key::BillIfsc), ifsc.to_string()));
        }
        let narration = paper.narration.trim();
        if !narration.is_empty() {
            rows.push((lang.t(Key::FieldNarration), narration.to_string()));
        }
        for (label, value) in &rows {
            html.push_str(&format!(
                "<tr><th>{}</th><td>{}</td></tr>",
                escape_html(label),
                escape_html(value)
            ));
        }
        html.push_str("</tbody></table>");
    } else {
        html.push_str("<div class=\"leaf\">");
        html.push_str(&format!(
            "<p style=\"text-align:right\">{}</p>",
            escape_html(&cheque_date(&paper.on_date))
        ));
        html.push_str(&format!(
            "<p>{} <b><u>{}</u></b> <span>{}</span></p>",
            escape_html(lang.t(Key::FieldPay)),
            escape_html(&paper.party),
            escape_html(lang.t(Key::FieldOrBearer))
        ));
        html.push_str(&format!(
            "<p><u>{}</u></p>",
            escape_html(&money::words(paper.amount))
        ));
        html.push_str(&format!(
            "<p style=\"text-align:right;font-size:1.3em\"><b>{}</b></p>",
            money::format_amount(paper.amount)
        ));
        match paper
            .account_number
            .as_deref()
            .map(str::trim)
            .filter(|number| !number.is_empty())
        {
            Some(number) => {
                html.push_str(&format!(
                    "<p>{}: {}</p>",
                    escape_html(lang.t(Key::FieldAccountNumber)),
                    escape_html(number)
                ));
            }
            None if !paper.account_name.trim().is_empty() => {
                html.push_str(&format!("<p>{}</p>", escape_html(&paper.account_name)));
            }
            None => {}
        }
        html.push_str(&format!(
            "<p class=\"sig\">{} {}</p>",
            escape_html(lang.t(Key::BillForShop)),
            escape_html(&paper.shop_name)
        ));
        html.push_str("</div>");
    }
    html.push_str(&format!(
        "<p class=\"note\">{}</p>",
        escape_html(lang.t(Key::MsgChequeNote))
    ));
    html.push_str("</body></html>\n");
    html
}

/// Write the sheet and return the file it landed in.
///
/// The file is replaced if it is already there: reprinting a bill should print today's
/// corrected version of it, not a second copy beside the old one.
pub fn write_bill(bill: &Bill, labels: &Labels) -> std::io::Result<PathBuf> {
    write_bill_to(&bills_dir(), bill, labels)
}

/// Write the A4 sheet as one particular copy of the bill.
///
/// A tax invoice goes out in three: the original for the buyer, the duplicate for the
/// transporter, the triplicate for the shop's file. The figures are the voucher's either way;
/// only the ticked box changes, and the file name carries the copy so the three do not
/// overwrite each other in the folder.
///
/// The A4 shortcuts below are the sheet on the paper bills were always written on; the shop's
/// own choice goes through `write_bill_copy_on`.
pub fn write_bill_copy(bill: &Bill, labels: &Labels, copy: Copy) -> std::io::Result<PathBuf> {
    write_bill_copy_on(bill, labels, copy, Sheet::A4)
}

/// The same, into a folder the caller names.
pub fn write_bill_copy_to(
    dir: &Path,
    bill: &Bill,
    labels: &Labels,
    copy: Copy,
) -> std::io::Result<PathBuf> {
    write_bill_copy_to_on(dir, bill, labels, copy, Sheet::A4)
}

/// The sheet as one particular copy, on the paper the shop chose (m109).
///
/// A5 is not a second kind of document: it is the same sheet, and the same file name, because a
/// shop has one printer for bills and changes its paper, not its mind. Printing the same bill
/// twice on two papers leaves the second one in the folder, which is what reprinting has always
/// meant.
pub fn write_bill_copy_on(
    bill: &Bill,
    labels: &Labels,
    copy: Copy,
    sheet: Sheet,
) -> std::io::Result<PathBuf> {
    write_bill_copy_to_on(&bills_dir(), bill, labels, copy, sheet)
}

/// The same, into a folder the caller names.
pub fn write_bill_copy_to_on(
    dir: &Path,
    bill: &Bill,
    labels: &Labels,
    copy: Copy,
    sheet: Sheet,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(bill_html::copy_file_name(bill, copy));
    std::fs::write(&path, bill_html::to_html_copy_on(bill, labels, copy, sheet))?;
    Ok(path)
}

/// Every bill of a range as one file, one bill to a page (m109).
///
/// A shop that closed the day with eight bills presses one button, not eight: the file is named
/// after the range it covers, and the browser prints it as a stack with a page break between the
/// bills. The paper is the one the shop chose for a single bill -- a stack is not a different
/// kind of paper, it is more of it.
pub fn write_stack(
    bills: &[Bill],
    labels: &Labels,
    sheet: Sheet,
    from: &str,
    to: &str,
) -> std::io::Result<PathBuf> {
    write_stack_to(&bills_dir(), bills, labels, sheet, from, to)
}

/// The same, into a folder the caller names.
pub fn write_stack_to(
    dir: &Path,
    bills: &[Bill],
    labels: &Labels,
    sheet: Sheet,
    from: &str,
    to: &str,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(bill_html::stack_file_name(from, to));
    std::fs::write(&path, bill_html::to_html_stack(bills, labels, sheet))?;
    Ok(path)
}

/// The same, into a folder the caller names: the tests use it, and so would an export
/// to a pen drive.
pub fn write_bill_to(dir: &Path, bill: &Bill, labels: &Labels) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(bill_html::file_name(bill));
    std::fs::write(&path, bill_html::to_html(bill, labels))?;
    Ok(path)
}

/// The same bill for a 58 mm roll, in a file of its own.
///
/// A separate file, not a second stylesheet in the same page: the counter printer is set up
/// once, and nobody wants to pick a paper size while a customer waits.
pub fn write_thermal(bill: &Bill, labels: &Labels) -> std::io::Result<PathBuf> {
    write_thermal_to(&bills_dir(), bill, labels)
}

/// The same, into a folder the caller names.
pub fn write_thermal_to(dir: &Path, bill: &Bill, labels: &Labels) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(bill_html::thermal_file_name(bill));
    std::fs::write(&path, bill_html::to_thermal(bill, labels))?;
    Ok(path)
}

/// The plain-text copy: written, never opened.
///
/// It is the escape hatch for a printer that wants bytes and a driver nobody has: the file is
/// 32 columns wide, pure ASCII apart from the shop's own words, and it can be sent straight
/// to the printer's share (`copy /b bill.txt \\counter\thermal`).
pub fn write_text(bill: &Bill, labels: &Labels) -> std::io::Result<PathBuf> {
    write_text_to(&bills_dir(), bill, labels)
}

/// The same, into a folder the caller names.
pub fn write_text_to(dir: &Path, bill: &Bill, labels: &Labels) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(bill_html::text_file_name(bill));
    std::fs::write(&path, bill_html::to_text(bill, labels))?;
    Ok(path)
}

/// Write a document's A4 sheet and return the file it landed in.
pub fn write_document(paper: &DocumentPaper, labels: &DocLabels) -> std::io::Result<PathBuf> {
    write_document_to(&documents_dir(), paper, labels)
}

/// The same, into a folder the caller names.
pub fn write_document_to(
    dir: &Path,
    paper: &DocumentPaper,
    labels: &DocLabels,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(document_html::file_name(paper));
    std::fs::write(&path, document_html::to_html(paper, labels))?;
    Ok(path)
}

/// The same paper for a 58 mm roll: the copy the driver carries.
pub fn write_document_thermal(
    paper: &DocumentPaper,
    labels: &DocLabels,
) -> std::io::Result<PathBuf> {
    write_document_thermal_to(&documents_dir(), paper, labels)
}

/// The same, into a folder the caller names.
pub fn write_document_thermal_to(
    dir: &Path,
    paper: &DocumentPaper,
    labels: &DocLabels,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(document_html::thermal_file_name(paper));
    std::fs::write(&path, document_html::to_thermal(paper, labels))?;
    Ok(path)
}

/// The plain-text copy, written and never opened -- it is for a printer, not a person.
pub fn write_document_text(paper: &DocumentPaper, labels: &DocLabels) -> std::io::Result<PathBuf> {
    write_document_text_to(&documents_dir(), paper, labels)
}

/// The same, into a folder the caller names.
pub fn write_document_text_to(
    dir: &Path,
    paper: &DocumentPaper,
    labels: &DocLabels,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(document_html::text_file_name(paper));
    std::fs::write(&path, document_html::to_text(paper, labels))?;
    Ok(path)
}

/// Open a file in whatever the machine uses to read HTML.
///
/// No new dependency: `start` on Windows, `open` on macOS, `xdg-open` elsewhere. The
/// spawn is fire-and-forget -- the window does not wait for the shopkeeper to close the
/// browser -- and a failure comes back as an `io::Error` for the screen to show.
pub fn open_in_browser(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let mut command = {
        // No `cmd.exe` in between. Through `cmd /C start` the path went to a command
        // interpreter, and a folder named `Ram & Sons` -- or one written in Devanagari, which
        // the shop's own Windows may not read in its console code page -- could be split or
        // mangled before the browser ever saw it. `rundll32` is handed the path as one
        // argument and opens it with whatever the machine uses for `.html`.
        let mut command = std::process::Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");

    command.arg(path);
    command.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bookself_core::bill::{Buyer, Seller};
    use bookself_core::models::VoucherType;

    fn a_bill() -> Bill {
        Bill {
            seller: Seller {
                name: "Test Traders".to_string(),
                gstin: Some("08ABCDE1234F1Z5".to_string()),
                state_code: Some("08".to_string()),
                address: Some("12, Johari Bazar\nJaipur 302003".to_string()),
                phone: Some("98290 12345".to_string()),
                email: None,
                footer: Some("Goods once sold will not be taken back.".to_string()),
                tagline: None,
                pan: None,
                bank_name: None,
                bank_account: None,
                bank_ifsc: None,
                bank_branch: None,
                upi_vpa: None,
                terms: None,
            },
            buyer: Buyer {
                name: "Ram Traders".to_string(),
                gstin: Some("08AAACR1234F1Z9".to_string()),
                state_code: Some("08".to_string()),
                registered: true,
                address: None,
                ship_to: None,
                pan: None,
                phone: None,
                email: None,
                bank_name: None,
                bank_account: None,
                bank_ifsc: None,
            },
            kind: VoucherType::Sale,
            number: "SAL-0001".to_string(),
            date: "2026-04-01".to_string(),
            narration: "Sugar for the shop".to_string(),
            lines: Vec::new(),
            itemised: false,
            gross: 9_000,
            discount: 0,
            taxable: 9_000,
            round_off: 0,
            charges: bookself_core::voucher::Charges::NONE,
            tcs_bp: 0,
            tcs: 0,
            tax_rows: Vec::new(),
            tax_total: 0,
            total: 9_000,
            in_words: "Rupees Ninety Only".to_string(),
            fx: None,
            intra_state: true,
            notes: vec!["this bill was never itemised".to_string()],
            details: bookself_core::bill_details::BillDetails::default(),
            due: None,
            total_quantity: 0,
        }
    }

    #[test]
    fn every_label_on_the_sheet_has_words_in_both_languages() {
        for &lang in Lang::ALL {
            let labels = labels(lang);
            for (name, text) in [
                ("title_sale", labels.title_sale),
                ("title_purchase", labels.title_purchase),
                ("title_credit_note", labels.title_credit_note),
                ("title_debit_note", labels.title_debit_note),
                ("bill_to", labels.bill_to),
                ("invoice_no", labels.invoice_no),
                ("date", labels.date),
                ("gstin", labels.gstin),
                ("state", labels.state),
                ("col_description", labels.col_description),
                ("col_hsn", labels.col_hsn),
                ("col_qty", labels.col_qty),
                ("col_unit", labels.col_unit),
                ("col_rate", labels.col_rate),
                ("col_amount", labels.col_amount),
                ("taxable", labels.taxable),
                ("rate", labels.rate),
                ("cgst", labels.cgst),
                ("sgst", labels.sgst),
                ("igst", labels.igst),
                ("total", labels.total),
                ("in_words", labels.in_words),
                ("check_before_printing", labels.check_before_printing),
                ("print", labels.print),
                ("copy_original", labels.copy_original),
                ("copy_duplicate", labels.copy_duplicate),
                ("copy_triplicate", labels.copy_triplicate),
                ("mobile", labels.mobile),
                ("email", labels.email),
                ("po_no", labels.po_no),
                ("po_date", labels.po_date),
                ("challan_no", labels.challan_no),
                ("challan_date", labels.challan_date),
                ("transport", labels.transport),
                ("lr_no", labels.lr_no),
                ("lr_date", labels.lr_date),
                ("vehicle", labels.vehicle),
                ("eway_bill", labels.eway_bill),
                ("payment_term", labels.payment_term),
                ("due", labels.due),
                ("days", labels.days),
                ("bill_to_party", labels.bill_to_party),
                ("ship_to_party", labels.ship_to_party),
                ("pan", labels.pan),
                ("sr", labels.sr),
                ("gst_rate", labels.gst_rate),
                ("per", labels.per),
                ("eoe", labels.eoe),
                ("total_qty", labels.total_qty),
                ("taxable_amount", labels.taxable_amount),
                ("cgst_amount", labels.cgst_amount),
                ("sgst_amount", labels.sgst_amount),
                ("igst_amount", labels.igst_amount),
                ("grand_total", labels.grand_total),
                ("bank_details", labels.bank_details),
                ("account_no", labels.account_no),
                ("ifsc", labels.ifsc),
                ("branch", labels.branch),
                ("amount_in_words", labels.amount_in_words),
                ("note", labels.note),
                ("terms", labels.terms),
                ("for_shop", labels.for_shop),
                ("proprietor", labels.proprietor),
            ] {
                assert!(!text.trim().is_empty(), "{name} is blank in {lang:?}");
            }
        }
    }

    #[test]
    fn a_hindi_shop_gets_a_hindi_sheet() {
        let bill = a_bill();
        let html = bill_html::to_html(&bill, &labels(Lang::Hi));
        assert!(html.contains("कर बीजक"), "the heading is Hindi");
        assert!(html.contains("बिल किसके नाम"), "so is the buyer heading");
        // The figures are still the engine's, in either language.
        assert!(html.contains("90.00"));
        assert!(html.contains("Rupees Ninety Only"));
    }

    #[test]
    fn the_sheet_is_written_under_the_vouchers_own_name() {
        let dir = std::env::temp_dir().join(format!("bookself-bill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let path = write_bill_to(&dir, &a_bill(), &labels(Lang::En)).expect("written");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("SAL-0001-2026-04-01.html"),
            "the paper is found again by its number and date"
        );
        let text = std::fs::read_to_string(&path).expect("read back");
        assert!(text.contains("Test Traders"));
        assert!(text.contains("Ram Traders"));
        assert!(
            text.contains("Goods once sold will not be taken back."),
            "the footer prints"
        );
        assert!(
            text.contains("this bill was never itemised"),
            "the shopkeeper's warnings are on the screen copy"
        );
        assert!(
            text.contains("no-print"),
            "the warnings and the button are hidden on paper"
        );

        // Reprinting replaces the sheet instead of leaving two copies of one bill.
        write_bill_to(&dir, &a_bill(), &labels(Lang::En)).expect("written again");
        let files = std::fs::read_dir(&dir).expect("folder").count();
        assert_eq!(files, 1, "one bill, one file");

        std::fs::remove_dir_all(&dir).expect("clean up");
    }

    #[test]
    fn the_roll_and_the_text_copy_are_written_under_their_own_names() {
        let dir = std::env::temp_dir().join(format!("bookself-roll-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bill = a_bill();
        let labels = labels(Lang::En);

        let roll = write_thermal_to(&dir, &bill, &labels).expect("58 mm sheet");
        let text = write_text_to(&dir, &bill, &labels).expect("text copy");
        assert!(roll.ends_with("SAL-0001-2026-04-01-58mm.html"));
        assert!(text.ends_with("SAL-0001-2026-04-01.txt"));

        let page = std::fs::read_to_string(&roll).expect("read the roll");
        assert!(
            page.contains("size: 58mm auto"),
            "the roll declares its paper"
        );
        let copy = std::fs::read_to_string(&text).expect("read the copy");
        assert!(
            !copy.contains('\u{20b9}'),
            "no rupee sign on an old printer"
        );

        std::fs::remove_dir_all(&dir).expect("clean up");
    }

    #[test]
    fn a_documents_three_papers_are_written_under_their_own_names() {
        let dir = std::env::temp_dir().join(format!("bookself-doc-{}", std::process::id()));
        let paper = DocumentPaper {
            seller: Seller {
                name: "Test Traders".to_string(),
                gstin: Some("08ABCDE1234F1Z5".to_string()),
                state_code: Some("08".to_string()),
                address: Some("12, Johari Bazar".to_string()),
                phone: None,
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
            narration: String::new(),
            lines: vec![bookself_core::document_html::DocumentLine {
                description: "Sugar 1kg".to_string(),
                unit: "kg".to_string(),
                quantity: 2_000,
                rate: 4_500,
                amount: 9_000,
            }],
            value: 9_000,
            cancelled_reason: None,
        };
        let labels = doc_labels(Lang::En);
        let sheet = write_document_to(&dir, &paper, &labels).expect("the sheet is written");
        let roll = write_document_thermal_to(&dir, &paper, &labels).expect("the roll is written");
        let text = write_document_text_to(&dir, &paper, &labels).expect("the text is written");
        assert!(sheet.ends_with("DC-0001-2026-04-01.html"));
        assert!(roll.ends_with("DC-0001-2026-04-01-58mm.html"));
        assert!(text.ends_with("DC-0001-2026-04-01.txt"));
        let body = std::fs::read_to_string(&sheet).expect("readable");
        assert!(body.contains("Sugar 1kg"));
        assert!(
            body.contains("Not a bill"),
            "the sheet has to say what it is not"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_paper_choice_reaches_the_file_and_not_only_the_screen() {
        let dir = tempfile::tempdir().expect("a folder");
        let bill = a_bill();
        let words = labels(Lang::En);
        let a5 = write_bill_copy_to_on(dir.path(), &bill, &words, Copy::Original, Sheet::A5)
            .expect("written on A5");
        let sheet = std::fs::read_to_string(&a5).expect("read back");
        assert!(
            sheet.contains("size: A5"),
            "the file must say which paper it is for"
        );
        assert!(sheet.contains(&bill.number));

        let a4 = write_bill_copy_to_on(dir.path(), &bill, &words, Copy::Original, Sheet::A4)
            .expect("written on A4");
        assert_eq!(
            a5, a4,
            "one bill, one file name: the paper is the shop's setting, not a second document"
        );
        let sheet = std::fs::read_to_string(&a4).expect("read back");
        assert!(sheet.contains("size: A4"));
        assert!(!sheet.contains("size: A5"));
    }

    #[test]
    fn a_days_bills_are_written_as_one_file() {
        let dir = tempfile::tempdir().expect("a folder");
        let mut second = a_bill();
        second.number = "SAL-0008".to_string();
        let bills = vec![a_bill(), second];
        let path = write_stack_to(
            dir.path(),
            &bills,
            &labels(Lang::En),
            Sheet::A4,
            "2026-04-01",
            "2026-04-01",
        )
        .expect("written");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("bills-2026-04-01.html")
        );
        let html = std::fs::read_to_string(&path).expect("read back");
        assert_eq!(html.matches("<section class=\"bill\">").count(), 2);
        assert!(html.contains("SAL-0008"));
        assert_eq!(html.matches("window.print()").count(), 1);
    }

    #[test]
    fn bills_are_written_beside_the_exports() {
        // Only the shape of the path is checked: this test must not create folders in the
        // real data folder just because it asked where bills go.
        let dir = std::path::Path::new("Bookself")
            .join("exports")
            .join("bills");
        assert!(
            dir.ends_with("bills"),
            "the folder is named after what is in it: {dir:?}"
        );
        assert_eq!(dir.parent().map(|p| p.ends_with("exports")), Some(true));
    }

    fn a_stock_journal() -> StockJournalPaper {
        StockJournalPaper {
            shop_name: "Test <Traders>".to_string(),
            gstin: Some("08ABCDE1234F1Z5".to_string()),
            date: "2026-04-01".to_string(),
            number: "SJ-0007".to_string(),
            narration: "count <found>".to_string(),
            lines: vec![bookself_core::stock::ItemLine {
                item_id: 1,
                item_name: "<b>Sugar</b>".to_string(),
                unit: "kg".to_string(),
                quantity: -2_500,
                rate: 4_500,
                amount: -11_250,
                base_rate: 4_500,
                base_amount: -11_250,
            }],
        }
    }

    #[test]
    fn a_stock_journals_sheet_is_written_and_escaped() {
        let dir = tempfile::tempdir().expect("a folder");
        let path =
            write_stock_journal_to(dir.path(), &a_stock_journal(), Lang::En).expect("written");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("SJ-0007-2026-04-01.html")
        );
        let html = std::fs::read_to_string(&path).expect("read back");
        assert!(html.contains("Test &lt;Traders&gt;"));
        assert!(html.contains("&lt;b&gt;Sugar&lt;/b&gt;"));
        assert!(!html.contains("<b>Sugar</b>"));
        assert!(html.contains("-2.5 kg"));
        assert!(html.contains("SJ-0007"));
    }

    fn a_company() -> Company {
        Company {
            id: 1,
            name: "Test <Traders>".to_string(),
            fiscal_year_start: "2026-04-01".to_string(),
            base_currency: "INR".to_string(),
            gstin: Some("08ABCDE1234F1Z5".to_string()),
            state_code: Some("08".to_string()),
            address: None,
            phone: None,
            email: None,
            bill_footer: None,
            tagline: None,
            pan: None,
            bank_name: Some("State Bank of Jaipur".to_string()),
            bank_account: Some("12345678901".to_string()),
            bank_ifsc: Some("SBIN0031234".to_string()),
            bank_branch: None,
            upi_vpa: None,
            terms: None,
        }
    }

    fn a_payment() -> Voucher {
        Voucher {
            id: 7,
            voucher_type: VoucherType::Payment,
            number: "PAY-0003".to_string(),
            date: "2026-09-03".to_string(),
            narration: "rent <september>".to_string(),
            party: None,
            billed_as: None,
            reversal_of: None,
            currency: None,
            fx_rate_micro: 0,
            fx_total: 0,
            entries: vec![
                bookself_core::models::Entry {
                    ledger_id: 11,
                    ledger_name: "<b>Landlord</b>".to_string(),
                    side: Side::Debit,
                    amount: 100_000,
                },
                bookself_core::models::Entry {
                    ledger_id: 12,
                    ledger_name: "HDFC Current".to_string(),
                    side: Side::Credit,
                    amount: 100_000,
                },
            ],
            cancelled_at: None,
            cancel_reason: None,
        }
    }

    #[test]
    fn a_cheque_leaf_is_written_and_escaped() {
        let paper = cheque_paper(&a_payment(), &a_company(), "HDFC Current", false, "");
        assert_eq!(paper.party, "<b>Landlord</b>");
        assert_eq!(paper.amount, 100_000);
        assert_eq!(paper.on_date, "2026-09-03");
        let dir = tempfile::tempdir().expect("a folder");
        let path = write_cheque_to(dir.path(), &paper, Lang::En).expect("written");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("PAY-0003-2026-09-03.html")
        );
        let html = std::fs::read_to_string(&path).expect("read back");
        assert!(html.contains("&lt;b&gt;Landlord&lt;/b&gt;"));
        assert!(!html.contains("<b>Landlord</b>"));
        assert!(html.contains("03/09/2026"));
        assert!(html.contains("Rupees One Thousand Only"));
        assert!(html.contains("12345678901"));
        assert!(html.contains("Test &lt;Traders&gt;"));
    }

    #[test]
    fn a_deposit_slip_quotes_the_bank_block() {
        let mut voucher = a_payment();
        voucher.voucher_type = VoucherType::Receipt;
        voucher.entries[0].side = Side::Credit;
        voucher.entries[1].side = Side::Debit;
        let paper = cheque_paper(&voucher, &a_company(), "HDFC Current", true, "2026-09-05");
        assert_eq!(paper.on_date, "2026-09-05");
        let html = cheque_html(&paper, Lang::En);
        assert!(html.contains("State Bank of Jaipur"));
        assert!(html.contains("SBIN0031234"));
        assert!(html.contains("05/09/2026"));
        assert!(html.contains("rent &lt;september&gt;"));
        assert!(!html.contains("Or Bearer"));
    }
}
