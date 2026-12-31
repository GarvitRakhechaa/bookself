//! UPI on the bill: the one QR a customer scans to pay.
//!
//! A shop's bill already says what is owed. This adds the other half -- *how to pay it* -- as a
//! code the customer's phone reads and acts on. The payload is the one the National Payments
//! Corporation of India defines, so every bank's app already understands it:
//!
//! ```text
//! upi://pay?pa=shop@okhdfcbank&pn=Shop%20Name&am=1180.00&cu=INR&tn=SAL-0001
//! ```
//!
//! Three decisions this module makes, and the reason for each:
//!
//! * **The shop owns the ID, the engine owns the code.** A UPI ID is a fact about the shop, so
//!   it is a column on the company, typed once on the My Shop screen. The code is arithmetic,
//!   so it is drawn here, from that column and the bill's own total -- never from a figure the
//!   window thought of on its own.
//! * **`am` is the total, in rupees and paise.** A customer who scans a bill must be asked for
//!   the bill, not for the taxable value and not for a rounded rupee: the number on the phone
//!   has to be the number on the paper, or the shop is arguing about a paisa at the counter.
//! * **The code is inline SVG.** A bill is a file on a shop's disk, printed with no internet in
//!   sight; a picture fetched from a server is a bill that prints with a hole in it the day the
//!   line is down. So the paper carries the code itself.
//!
//! Nothing here is a voucher and nothing here is money: an unpaid bill is unpaid whether or not
//! the customer scanned anything. The QR says how to pay, and the shop still reconciles the
//! receipt against the bank, the way it always did.

use crate::company;
use crate::editlog;
use crate::error::{BookselfError, Result};
use crate::models::Company;
use crate::money;
use rusqlite::{params, Connection};

/// The scheme every UPI app answers to.
pub const SCHEME: &str = "upi://pay";

/// The currency a UPI payment is in. The books have one currency and this is it.
pub const CURRENCY: &str = "INR";

/// How many characters of the bill's number the `tn` field may carry. The scheme allows fifty,
/// and a bank that gets more cuts the rest off wherever it likes.
pub const NOTE_LIMIT: usize = 50;

/// A UPI ID, checked and stored the way it will be printed.
///
/// A UPI ID is `handle@psp` -- one `@`, something before it and something after. The check is
/// deliberately narrow, because the field ends up on money: a handle with a space in it, or a
/// second `@`, is a QR that scans and then pays nobody.
pub fn validate(vpa: &str) -> Result<String> {
    let clean = vpa.trim();
    if clean.is_empty() {
        return Err(BookselfError::validation(
            "a UPI ID cannot be blank: type it as handle@bank (shop@okhdfcbank), or clear the \
             box to print no QR at all",
        ));
    }
    if clean.chars().count() > 255 {
        return Err(BookselfError::validation(format!(
            "UPI ID {clean:?} is too long: a UPI ID is at most 255 characters"
        )));
    }
    let mut parts = clean.split('@');
    let handle = parts.next().unwrap_or_default();
    let psp = parts.next().unwrap_or_default();
    if parts.next().is_some() || handle.is_empty() || psp.is_empty() {
        return Err(BookselfError::validation(format!(
            "UPI ID {clean:?} is not a UPI ID: it is handle@bank, with exactly one @, like \
             shop@okhdfcbank"
        )));
    }
    let handle_ok = handle
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'));
    let psp_ok = psp
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'));
    if !handle_ok || !psp_ok {
        return Err(BookselfError::validation(format!(
            "UPI ID {clean:?} has a character a UPI ID cannot carry: letters, digits, dot, \
             hyphen and underscore only"
        )));
    }
    Ok(clean.to_string())
}

/// Set the shop's UPI ID (a blank clears it), and hand back the company as it now stands.
///
/// `None` leaves the field exactly as it was, the way every other field on the My Shop screen
/// works: only what the shop typed can change what the shop prints.
pub fn set(conn: &Connection, company_id: i64, vpa: Option<&str>) -> Result<Company> {
    let current = company::get_by_id(conn, company_id)?;
    let next = match vpa {
        Some(text) if !text.trim().is_empty() => Some(validate(text)?),
        Some(_) => None,
        None => current.upi_vpa.clone(),
    };
    if next == current.upi_vpa {
        // Nothing moved, so nothing is written and the log stays quiet: a save that changed no
        // figure should not read like a change.
        return Ok(current);
    }
    conn.execute(
        "UPDATE company SET upi_vpa = ?1 WHERE id = ?2",
        params![next, company_id],
    )?;
    // Where a shop's money goes is exactly the kind of change somebody asks about later, so it
    // leaves a line even though it changes no figure in the books.
    let detail = match &next {
        Some(id) => format!("the QR on every bill now pays {id}"),
        None => "the bill prints no QR now".to_string(),
    };
    editlog::record(
        conn,
        company_id,
        editlog::Kind::Company,
        editlog::Action::Altered,
        "upi id",
        &detail,
    )?;
    company::get_by_id(conn, company_id)
}

/// The string a UPI app reads: who is paid, how much, and which bill it was.
///
/// Built by hand and encoded by hand -- a shop's name has spaces and an ampersand in it, and
/// `tn` carries the bill's number -- so the query is written the way the scheme wants it, in
/// the order a person's bank app expects to read it.
pub fn payload(shop: &str, vpa: &str, amount: i64, note: &str) -> String {
    format!(
        "{SCHEME}?pa={}&pn={}&am={}&cu={CURRENCY}&tn={}",
        encode(vpa),
        encode(shop),
        money::format_plain(amount),
        encode(&shorten(note))
    )
}

/// The code, drawn as inline SVG at least `side` pixels square.
///
/// An inline element and not a data URI: the browser draws it as part of the page, so the sheet
/// prints the same whether the shop's machine is online, offline, or behind the shop's own
/// firewall. Quiet zone kept, because a scanner needs a margin of white around the code.
pub fn qr_svg(data: &str, side: u32) -> Result<String> {
    let code = qrcode::QrCode::new(data.as_bytes()).map_err(|error| {
        BookselfError::validation(format!("the QR could not be drawn: {error}"))
    })?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(side, side)
        .build())
}

/// Text as a URL query value: everything a query does not allow becomes `%XX` of its UTF-8
/// bytes, so a shop called "Ram & Sons" pays the right shop.
///
/// The `@` is deliberately left alone. It is allowed in a query, and it is the one character
/// that says which bank an id belongs to: `pa=shop@okhdfcbank` is what every UPI app in the
/// country is handed, and `pa=shop%40okhdfcbank` is the same string only to an app that decodes
/// before it looks. The ids are handed over the way the banks hand them over.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        let plain =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'@');
        if plain {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The note, cut to what the scheme carries, on a character boundary so a Hindi bill number is
/// never cut in half.
fn shorten(note: &str) -> String {
    let trimmed = note.trim();
    if trimmed.chars().count() <= NOTE_LIMIT {
        return trimmed.to_string();
    }
    trimmed.chars().take(NOTE_LIMIT).collect()
}
