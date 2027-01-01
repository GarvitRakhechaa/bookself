//! The JSON an Indian e-invoice portal expects, built from a bill and checked before
//! it is written (m135).
//!
//! This is **not** IRN generation. An IRN is a signed receipt the GST network issues
//! after it receives a payload over the internet, with the taxpayer's credentials; this
//! module does only what can be proved offline: turn the bill the shop already posted
//! into the NIC schema, with every number tied back to the books and the checks that
//! can be proved offline made first. The shopkeeper uploads the file on the portal -- or
//! hands it to a GST operator -- and the IRN comes back from there.
//!
//! Two rules run through the whole file:
//!
//! 1. **No money is invented.** Every figure comes from [`crate::bill::Bill`], which
//!    read it off the voucher's ledger legs. Where the NIC wants tax split across item
//!    lines and the bill only knows the total tax, the split is an exact integer
//!    allocation whose sum is *guaranteed* to equal the bill's tax -- never a rounded
//!    per-line recomputation that quietly drifts by a paisa.
//! 2. **A refusal beats a rejected upload.** A missing PIN, a mistyped GSTIN, an
//!    unitemised bill: the portal would bounce all of them after the shopkeeper spent
//!    time logging in. We say so here, in the shop's own words, and write no file.
//!
//! Only B2B outward documents are eligible in this schema version: B2C is refused,
//! because the NIC does not request an IRN for it. Active GSTIN status, duplicate IRNs
//! and PIN/state matching still need the portal; this module never claims otherwise.
//!
//! Decimal fields are required by the NIC schema, but no float arithmetic is used:
//! paise are formatted into an exact decimal token and handed to `serde_json` as a
//! number (see [`rupees`] and [`decimal`]).

use crate::bill::Bill;
use crate::error::{BookselfError, Result};
use crate::models::VoucherType;
use crate::{dates, hsn};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The NIC e-invoice schema version this file writes.
pub const VERSION: &str = "1.1";

/// Base-36 alphabet used by GSTIN check digits and by the check digit itself.
const CHARS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// State codes that can appear in the first two characters of a GSTIN.
const STATE_CODES: &[&str] = &[
    "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14", "15", "16",
    "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32",
    "33", "34", "35", "36", "37", "38", "97",
];

/// The base-36 check character of the first fourteen characters of a GSTIN.
///
/// Characters take their code (`0`..`9`, `A`..`Z`), are multiplied alternately by 1
/// and 2 starting from the left, each product is folded as `p / 36 + p % 36`, and the
/// check character is what brings the total to a multiple of 36. It catches mistyped
/// numbers; it does **not** say whether a GSTIN was ever issued or is still active.
pub fn check_digit(first14: &str) -> Option<char> {
    let bytes = first14.as_bytes();
    if bytes.len() != 14 {
        return None;
    }
    let mut sum: u32 = 0;
    for (i, byte) in bytes.iter().enumerate() {
        let code = CHARS.iter().position(|c| c == byte)? as u32;
        let product = code * if i % 2 == 0 { 1 } else { 2 };
        sum += product / 36 + product % 36;
    }
    let check = (36 - (sum % 36)) % 36;
    Some(CHARS[check as usize] as char)
}

/// Whether a string is a well-formed, checksum-valid GSTIN.
///
/// Checks the state code, the ten-character PAN block (`AAAAA9999A`), the entity
/// code, the reserved `Z`, and the check digit. Format validation is all an offline
/// program can do; a well-formed GSTIN may still be cancelled or suspended.
pub fn valid_gstin(gstin: &str) -> bool {
    let bytes = gstin.as_bytes();
    // Check ASCII before slicing: a UTF-8 string can have fifteen bytes without
    // having fifteen character boundaries.
    if bytes.len() != 15 || !gstin.is_ascii() {
        return false;
    }
    let state = &gstin[0..2];
    if !STATE_CODES.contains(&state) {
        return false;
    }
    if !bytes[2..7].iter().all(|b| b.is_ascii_uppercase())
        || !bytes[7..11].iter().all(|b| b.is_ascii_digit())
        || !bytes[11].is_ascii_uppercase()
        || !((bytes[12].is_ascii_digit() && bytes[12] != b'0') || bytes[12].is_ascii_uppercase())
        || bytes[13] != b'Z'
    {
        return false;
    }
    check_digit(&gstin[0..14]) == Some(bytes[14] as char)
}

/// A decimal rupee number *without* float arithmetic: paise `12_345` -> `123.45`.
fn rupees(paise: i64) -> Value {
    decimal(paise, 2)
}

/// An exact decimal token `/ 10^scale`, handed to `serde_json` as a JSON number.
fn decimal(units: i64, scale: u32) -> Value {
    let divisor = 10_i64.pow(scale);
    let sign = if units < 0 { "-" } else { "" };
    let text = format!(
        "{}{}.{:0width$}",
        sign,
        (units / divisor).abs(),
        (units % divisor).abs(),
        width = scale as usize
    );
    // `text` is always a valid JSON number; parsing it keeps the exact decimal
    // places the NIC schema asks for instead of letting serde choose its own.
    serde_json::from_str(&text).expect("formatted decimal is valid JSON")
}

/// Largest-remainder allocation of `total` paise across `weights`.
///
/// The bills carry one tax total, while the NIC wants tax on each item line. Splitting
/// by line value with the largest remainder keeps every share an integer and makes the
/// shares add up to `total` exactly -- the portal checks that sum.
fn allocate(total: i64, weights: &[i64]) -> Vec<i64> {
    let sum: i128 = weights.iter().map(|weight| i128::from(*weight)).sum();
    if sum <= 0 || weights.is_empty() {
        return vec![0; weights.len()];
    }
    let mut shares = Vec::with_capacity(weights.len());
    let mut remainders = Vec::with_capacity(weights.len());
    for weight in weights {
        let numerator = i128::from(total) * i128::from(*weight);
        shares.push((numerator / sum) as i64);
        remainders.push((numerator % sum).abs());
    }
    let mut left = i128::from(total) - shares.iter().map(|share| i128::from(*share)).sum::<i128>();
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(remainders[i]), i));
    for i in order {
        if left == 0 {
            break;
        }
        let step: i64 = if left > 0 { 1 } else { -1 };
        shares[i] += step;
        left -= i128::from(step);
    }
    shares
}

/// A six-digit PIN code read out of a free-text address.
///
/// Addresses on the shop and party masters are three lines of prose, so the PIN is
/// found rather than assumed: the last six consecutive digits bounded by non-digits.
pub fn pin_of(address: Option<&str>) -> Option<i64> {
    let text = address?;
    let mut found = None;
    let mut run = String::new();
    for ch in text.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_digit() {
            run.push(ch);
        } else {
            if run.len() == 6 {
                found = run.parse::<i64>().ok();
            }
            run.clear();
        }
    }
    found.filter(|pin| (100_000..=999_999).contains(pin))
}

/// The first line of an address, and everything after it, as the NIC's `Addr1`/`Addr2`.
fn addr_parts(address: Option<&str>) -> (String, String) {
    let mut lines = address
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let one = lines.next().unwrap_or("").to_string();
    let two = lines.collect::<Vec<_>>().join(", ");
    (one, two)
}

/// Remove a trailing six-digit PIN from one address part, leaving the town behind.
fn without_pin(part: &str) -> String {
    let mut words: Vec<&str> = part.split_whitespace().collect();
    if words
        .last()
        .and_then(|word| word.parse::<i64>().ok())
        .is_some_and(|pin| (100_000..=999_999).contains(&pin))
    {
        words.pop();
    }
    words.join(" ")
}

/// The NIC's `Loc`: the last useful town or city in the address, with the PIN dropped.
fn locality_of(address: Option<&str>) -> String {
    for line in address
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        for part in line.split(',').rev() {
            let part = without_pin(part.trim());
            if !part.is_empty() && part.chars().any(|c| c.is_alphabetic()) {
                return part;
            }
        }
    }
    String::new()
}

/// `DD/MM/YYYY`, as the NIC writes dates.
fn nic_date(iso: &str) -> Option<String> {
    let clean = dates::validate(iso).ok()?;
    let mut parts = clean.split('-');
    let year = parts.next()?;
    let month = parts.next()?;
    let day = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    Some(format!("{day}/{month}/{year}"))
}

fn refuse(message: impl Into<String>) -> BookselfError {
    BookselfError::validation(message)
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

fn tax_legs(bill: &Bill) -> (i64, i64, i64) {
    (
        bill.tax_rows.iter().map(|row| row.cgst).sum(),
        bill.tax_rows.iter().map(|row| row.sgst).sum(),
        bill.tax_rows.iter().map(|row| row.igst).sum(),
    )
}

/// The parts of a bill that validation has already established, owned so the JSON
/// builder does not have to repeat the GSTIN and state parsing.
struct Checked {
    doc_type: &'static str,
    pos: String,
    seller_gstin: String,
    buyer_gstin: String,
    seller_state: String,
    buyer_state: String,
}

fn checked(bill: &Bill) -> Result<Checked> {
    if !matches!(bill.kind, VoucherType::Sale | VoucherType::CreditNote) {
        return Err(refuse(format!(
            "{} {} is not an outward supply: e-invoices are generated for sales and credit notes only",
            bill.kind.prefix(),
            bill.number
        )));
    }
    if bill.fx.is_some() {
        return Err(refuse(
            "this bill was written in a foreign currency; the e-invoice schema takes rupees only",
        ));
    }
    if bill.tcs != 0 || bill.tcs_bp != 0 {
        return Err(refuse(
            "this bill collected TCS; the e-invoice value excludes TCS, so it needs manual handling",
        ));
    }
    if bill.total <= 0 || bill.gross <= 0 || bill.taxable <= 0 {
        return Err(refuse(
            "a bill with a non-positive value cannot be e-invoiced",
        ));
    }
    bill.charges.checked()?;
    if bill.discount < 0 || bill.discount > bill.gross {
        return Err(refuse("the bill discount is outside the goods value"));
    }
    if bill.taxable != bill.gross - bill.discount + bill.charges.total() {
        return Err(refuse(
            "the bill's taxable value does not equal goods less discount plus charges",
        ));
    }
    let (cgst, sgst, igst) = tax_legs(bill);
    if cgst < 0 || sgst < 0 || igst < 0 || bill.tax_total < 0 {
        return Err(refuse("negative tax legs cannot be sent as an e-invoice"));
    }
    if bill.tax_total != cgst + sgst + igst {
        return Err(refuse(
            "the bill's tax rows do not add up to its posted tax total",
        ));
    }
    if igst > 0 && cgst + sgst > 0 {
        return Err(refuse(
            "one bill cannot mix IGST with CGST and SGST for this offline export",
        ));
    }
    // With TCS refused above, the posted party leg is exactly taxable + GST + round-off.
    if bill.total != bill.taxable + bill.tax_total + bill.round_off {
        return Err(refuse(format!(
            "this bill's figures do not add up to its posted total ({} vs {}); \
             the e-invoice would not match the books",
            crate::money::format_paise(bill.taxable + bill.tax_total + bill.round_off),
            crate::money::format_paise(bill.total)
        )));
    }

    let seller_gstin = nonempty(bill.seller.gstin.as_deref())
        .unwrap_or("")
        .to_uppercase();
    if !valid_gstin(&seller_gstin) {
        return Err(refuse(
            "the shop has no valid GSTIN (with the correct check digit): set one on My shop before generating an e-invoice",
        ));
    }
    let seller_state = match nonempty(bill.seller.state_code.as_deref()) {
        Some(state) => state.to_string(),
        None => seller_gstin[0..2].to_string(),
    };
    if !STATE_CODES.contains(&seller_state.as_str()) || seller_state.as_str() != &seller_gstin[0..2]
    {
        return Err(refuse(
            "the shop's state code does not match the first two characters of its GSTIN",
        ));
    }

    // NIC does not request an IRN for B2C. Refuse it here rather than writing a
    // payload with a made-up supply type or a buyer GSTIN the portal will reject.
    let buyer_gstin = nonempty(bill.buyer.gstin.as_deref())
        .unwrap_or("")
        .to_uppercase();
    if buyer_gstin.is_empty() {
        return Err(refuse(format!(
            "{} is a B2C bill; NIC does not consider B2C for IRN generation",
            bill.buyer.name
        )));
    }
    if !valid_gstin(&buyer_gstin) {
        return Err(refuse(format!(
            "{}'s GSTIN fails the format and check-digit check; fix it on the party master",
            bill.buyer.name
        )));
    }
    let buyer_state = match nonempty(bill.buyer.state_code.as_deref()) {
        Some(state) => state.to_string(),
        None => buyer_gstin[0..2].to_string(),
    };
    if !STATE_CODES.contains(&buyer_state.as_str()) || buyer_state.as_str() != &buyer_gstin[0..2] {
        return Err(refuse(format!(
            "{}'s state code does not match its GSTIN",
            bill.buyer.name
        )));
    }
    let pos = buyer_state.clone();
    if bill.tax_total > 0 {
        if pos.as_str() == seller_state.as_str() && igst > 0 {
            return Err(refuse(
                "IGST is charged although the place of supply is the seller's own state",
            ));
        }
        if pos.as_str() != seller_state.as_str() && igst == 0 {
            return Err(refuse(
                "CGST and SGST are charged although the place of supply is another state",
            ));
        }
    }

    if bill.seller.name.trim().chars().count() < 3 || bill.buyer.name.trim().chars().count() < 3 {
        return Err(refuse(
            "seller and buyer legal names need at least three characters",
        ));
    }
    if pin_of(bill.seller.address.as_deref()).is_none() {
        return Err(refuse(
            "the shop's address has no 6-digit PIN code: add one on My shop for the e-invoice",
        ));
    }
    if locality_of(bill.seller.address.as_deref()).is_empty() {
        return Err(refuse(
            "the shop's address has no town or city: add one on My shop for the e-invoice",
        ));
    }
    if pin_of(bill.buyer.address.as_deref()).is_none() {
        return Err(refuse(format!(
            "{}'s address has no 6-digit PIN code: add one on the party master",
            bill.buyer.name
        )));
    }
    if locality_of(bill.buyer.address.as_deref()).is_empty() {
        return Err(refuse(format!(
            "{}'s address has no town or city: add one on the party master",
            bill.buyer.name
        )));
    }
    if nonempty(bill.buyer.ship_to.as_deref()).is_some() {
        return Err(refuse(
            "this bill has a separate ship-to address; its state code is needed before e-invoicing",
        ));
    }

    let number = bill.number.trim();
    let first = number.chars().next();
    if number.is_empty()
        || number.len() > 16
        || first.is_some_and(|c| c == '0' || c == '/' || c == '-')
        || !number
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-' || c == '/')
    {
        return Err(refuse(
            "the bill number must be 1-16 uppercase letters, digits, '-' or '/', and cannot start with 0, '/' or '-'",
        ));
    }
    nic_date(&bill.date)
        .ok_or_else(|| refuse(format!("{} is not a valid ISO bill date", bill.date)))?;
    if bill.date.as_str() < "2023-04-01" {
        return Err(refuse(
            "NIC accepts IRN requests for document dates from 01/04/2023 onward",
        ));
    }

    if !bill.itemised || bill.lines.is_empty() {
        return Err(refuse(
            "this bill was never itemised; an e-invoice needs item lines with HSN codes",
        ));
    }
    if bill.lines.len() > 1000 {
        return Err(refuse("an e-invoice can contain at most 1000 item lines"));
    }
    let written: i64 = bill.lines.iter().map(|line| line.amount).sum();
    if written != bill.gross {
        return Err(refuse(
            "the item lines do not add up to the goods value on the bill; correct the bill first",
        ));
    }
    let bill_rate = if bill.tax_total > 0 {
        crate::gstr1::rate_for(bill.taxable, cgst, sgst, igst)
    } else {
        0
    };
    for (i, line) in bill.lines.iter().enumerate() {
        let hsn_code = line.hsn.as_deref().unwrap_or("").trim();
        if !(hsn_code.len() == 4 || hsn_code.len() == 6 || hsn_code.len() == 8)
            || !hsn_code.chars().all(|c| c.is_ascii_digit())
        {
            return Err(refuse(format!(
                "item {} ({:?}) needs a 4, 6 or 8 digit HSN code for an e-invoice",
                i + 1,
                line.description
            )));
        }
        let description = line.description.trim();
        if description.chars().count() < 3
            || description.chars().count() > 300
            || description.contains('\"')
            || description.contains('\\')
        {
            return Err(refuse(format!(
                "item {} has a description the e-invoice schema does not allow",
                i + 1
            )));
        }
        if line.amount <= 0 {
            return Err(refuse(format!(
                "item {} ({:?}) needs a positive line amount",
                i + 1,
                line.description
            )));
        }
        if line.quantity.is_none_or(|quantity| quantity <= 0) {
            return Err(refuse(format!(
                "item {} ({:?}) needs a positive quantity",
                i + 1,
                line.description
            )));
        }
        if line.rate.is_none_or(|rate| rate < 0) {
            return Err(refuse(format!(
                "item {} ({:?}) needs a rate",
                i + 1,
                line.description
            )));
        }
        if bill.tax_total > 0 && line.gst_rate_bp != bill_rate {
            return Err(refuse(format!(
                "item {} ({:?}) is at a different GST rate from the bill",
                i + 1,
                line.description
            )));
        }
    }

    Ok(Checked {
        doc_type: if bill.kind == VoucherType::CreditNote {
            "CRN"
        } else {
            "INV"
        },
        pos,
        seller_gstin,
        buyer_gstin,
        seller_state,
        buyer_state,
    })
}

/// Check everything that can be checked without contacting the GST network.
///
/// A successful return means the bill has the shape and arithmetic the NIC schema
/// needs; it does **not** prove that a GSTIN is active or that the portal has not
/// already seen this document number.
pub fn validate(bill: &Bill) -> Result<()> {
    checked(bill).map(|_| ())
}

/// The optional transport block, using only details the bill actually carries.
/// E-way bill generation itself belongs to the next milestone; no distance, mode or
/// transporter ID is invented here.
fn eway_details(bill: &Bill) -> Result<Option<Value>> {
    let details = &bill.details;
    let mut block = Map::new();
    if let Some(name) = nonempty(details.transport.as_deref()) {
        block.insert("TransName".into(), Value::String(name.to_string()));
    }
    if let Some(number) = nonempty(details.lr_no.as_deref()) {
        block.insert("TransDocNo".into(), Value::String(number.to_string()));
    }
    if let Some(date) = nonempty(details.lr_date.as_deref()) {
        let date = nic_date(date).ok_or_else(|| refuse("the lorry receipt date is not valid"))?;
        block.insert("TransDocDt".into(), Value::String(date));
    }
    if let Some(vehicle) = nonempty(details.vehicle.as_deref()) {
        block.insert("VehNo".into(), Value::String(vehicle.to_string()));
    }
    if block.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Value::Object(block)))
    }
}

/// Build the NIC e-invoice JSON for one bill, or say exactly why it cannot be built.
///
/// The result is a formatted JSON string ready to upload on the GST portal. No IRN,
/// QR or signature is added: those are issued by the portal, not by this program.
pub fn invoice_json(bill: &Bill) -> Result<String> {
    let checked = checked(bill)?;
    let (cgst, sgst, igst) = tax_legs(bill);
    let weights: Vec<i64> = bill.lines.iter().map(|line| line.amount).collect();
    let discount_shares = allocate(bill.discount, &weights);
    let charge_shares = allocate(bill.charges.total(), &weights);

    // GST-charged freight and packing are part of the taxable value in the books.
    // Put their allocated share in TotAmt/AssAmt rather than in OthChrg, which the
    // NIC adds after tax. Discount is allocated to the item lines for the same reason:
    // ValDtls.Discount would otherwise subtract it a second time.
    let totals: Vec<i64> = bill
        .lines
        .iter()
        .zip(&charge_shares)
        .map(|(line, charge)| line.amount + *charge)
        .collect();
    let assessable: Vec<i64> = totals
        .iter()
        .zip(&discount_shares)
        .map(|(total, discount)| *total - *discount)
        .collect();
    if assessable.iter().any(|amount| *amount < 0) {
        return Err(refuse(
            "the discount leaves a negative item value; correct the bill before e-invoicing",
        ));
    }
    let cgst_shares = allocate(cgst, &assessable);
    let sgst_shares = allocate(sgst, &assessable);
    let igst_shares = allocate(igst, &assessable);

    let mut item_list = Vec::with_capacity(bill.lines.len());
    for (i, line) in bill.lines.iter().enumerate() {
        let quantity = line.quantity.unwrap();
        let rate = line.rate.unwrap();
        // Usually this is exactly the item-master rate. When an allocated charge is
        // present, the NIC's unit price includes that taxable charge; three decimals
        // are enough for the schema and the posted TotAmt remains the books' figure.
        let unit_price = if charge_shares[i] == 0 {
            rupees(rate)
        } else {
            let milli =
                (i128::from(totals[i]) * 10_000 + i128::from(quantity) / 2) / i128::from(quantity);
            decimal(milli as i64, 3)
        };
        let item_tax = cgst_shares[i] + sgst_shares[i] + igst_shares[i];
        item_list.push(json!({
            "SlNo": (i + 1).to_string(),
            "PrdDesc": line.description.trim(),
            "IsServc": "N",
            "HsnCd": line.hsn.as_deref().unwrap_or("").trim(),
            "Unit": hsn::uqc_for(line.unit.as_deref().unwrap_or("")),
            "Qty": decimal(quantity, 3),
            "FreeQty": 0,
            "UnitPrice": unit_price,
            "TotAmt": rupees(totals[i]),
            "Discount": rupees(discount_shares[i]),
            "PreTaxVal": rupees(assessable[i]),
            "AssAmt": rupees(assessable[i]),
            "GstRt": decimal(if bill.tax_total == 0 { 0 } else { line.gst_rate_bp }, 2),
            "IgstAmt": rupees(igst_shares[i]),
            "CgstAmt": rupees(cgst_shares[i]),
            "SgstAmt": rupees(sgst_shares[i]),
            "CesRt": 0,
            "CesAmt": 0,
            "CesNonAdvlAmt": 0,
            "StateCesRt": 0,
            "StateCesAmt": 0,
            "StateCesNonAdvlAmt": 0,
            "OthChrg": 0,
            "TotItemVal": rupees(assessable[i] + item_tax),
        }));
    }

    let (seller_addr1, seller_addr2) = addr_parts(bill.seller.address.as_deref());
    let mut seller = Map::new();
    seller.insert("Gstin".into(), Value::String(checked.seller_gstin.clone()));
    seller.insert(
        "LglNm".into(),
        Value::String(bill.seller.name.trim().to_string()),
    );
    seller.insert(
        "TrdNm".into(),
        Value::String(bill.seller.name.trim().to_string()),
    );
    seller.insert("Addr1".into(), Value::String(seller_addr1));
    if !seller_addr2.is_empty() {
        seller.insert("Addr2".into(), Value::String(seller_addr2));
    }
    seller.insert(
        "Loc".into(),
        Value::String(locality_of(bill.seller.address.as_deref())),
    );
    seller.insert(
        "Pin".into(),
        json!(pin_of(bill.seller.address.as_deref()).unwrap()),
    );
    seller.insert("Stcd".into(), Value::String(checked.seller_state.clone()));
    if let Some(phone) = nonempty(bill.seller.phone.as_deref()) {
        seller.insert("Ph".into(), Value::String(phone.to_string()));
    }
    if let Some(email) = nonempty(bill.seller.email.as_deref()) {
        seller.insert("Em".into(), Value::String(email.to_string()));
    }

    let (buyer_addr1, buyer_addr2) = addr_parts(bill.buyer.address.as_deref());
    let mut buyer = Map::new();
    buyer.insert("Gstin".into(), Value::String(checked.buyer_gstin.clone()));
    buyer.insert(
        "LglNm".into(),
        Value::String(bill.buyer.name.trim().to_string()),
    );
    buyer.insert(
        "TrdNm".into(),
        Value::String(bill.buyer.name.trim().to_string()),
    );
    buyer.insert("Pos".into(), Value::String(checked.pos.clone()));
    buyer.insert("Addr1".into(), Value::String(buyer_addr1));
    if !buyer_addr2.is_empty() {
        buyer.insert("Addr2".into(), Value::String(buyer_addr2));
    }
    buyer.insert(
        "Loc".into(),
        Value::String(locality_of(bill.buyer.address.as_deref())),
    );
    buyer.insert(
        "Pin".into(),
        json!(pin_of(bill.buyer.address.as_deref()).unwrap()),
    );
    buyer.insert("Stcd".into(), Value::String(checked.buyer_state.clone()));
    let mut root = json!({
        "Version": VERSION,
        "TranDtls": {
            "TaxSch": "GST",
            "SupTyp": "B2B",
            "RegRev": "N",
            "IgstOnIntra": "N",
        },
        "DocDtls": {
            "Typ": checked.doc_type,
            "No": bill.number.trim(),
            "Dt": nic_date(&bill.date).unwrap(),
        },
        "SellerDtls": Value::Object(seller),
        "BuyerDtls": Value::Object(buyer),
        "ItemList": item_list,
        "ValDtls": {
            "AssVal": rupees(bill.taxable),
            "CgstVal": rupees(cgst),
            "SgstVal": rupees(sgst),
            "IgstVal": rupees(igst),
            "CesVal": 0,
            "StCesVal": 0,
            // Both adjustments are already in the item lines; see the comment above.
            "Discount": 0,
            "OthChrg": 0,
            "RndOffAmt": rupees(bill.round_off),
            "TotInvVal": rupees(bill.total),
        },
    });
    if let Some(details) = eway_details(bill)? {
        root.as_object_mut()
            .expect("the invoice root is an object")
            .insert("EwbDtls".into(), details);
    }
    serde_json::to_string_pretty(&root)
        .map_err(|error| refuse(format!("could not write e-invoice JSON: {error}")))
}

/// Validate and write one bill's JSON into `dir`, returning the path it landed in.
///
/// Validation happens before the directory or file is created, so a refused bill
/// leaves no half-written export behind. Rewriting the same bill replaces its file;
/// it never creates a second copy beside the old one.
pub fn write_json(dir: &Path, bill: &Bill) -> Result<PathBuf> {
    let body = invoice_json(bill)?;
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file_name(bill));
    std::fs::write(&path, body)?;
    Ok(path)
}

/// The file name for one bill's e-invoice: `einvoice-<number>-<date>.json`.
///
/// Characters outside the bill number's allowed set are replaced, so two bills can
/// never write to the same name because of a filesystem character.
pub fn file_name(bill: &Bill) -> String {
    let number: String = bill
        .number
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let date = bill.date.replace('-', "");
    format!("einvoice-{number}-{date}.json")
}
