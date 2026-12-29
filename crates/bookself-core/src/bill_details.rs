//! What a tax invoice carries that the voucher itself does not.
//!
//! A Tally-style invoice has a block across the top: the buyer's order number and its date, the
//! challan the bill was made from, the transporter, the lorry receipt, the truck's number, the
//! e-way bill, and the credit days the buyer was given. None of that is accounting -- none of it
//! moves a rupee -- so none of it belongs on the voucher, where every column is read by the
//! reports. It prints, and that is all it does.
//!
//! So it lives in one row per voucher, written only when a shop fills the form in: a shop that
//! does not use these fields has no rows, and a bill with no row prints the block as blanks the
//! same way a bill with no phone number prints nothing where the phone would be.
//!
//! The dates are held to the engine's own rule (`dates::validate`), because a challan date is a
//! date: `2026-04-31` is refused here rather than discovered on paper. The due date is **not**
//! stored -- it is the bill's date plus the credit days, worked out when the paper is drawn, so
//! the two can never disagree.

use crate::dates;
use crate::error::{BookselfError, Result};
use rusqlite::{params, Connection, OptionalExtension};

/// The block above the goods on a tax invoice. Every field is optional: a cash sale over the
/// counter has none of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BillDetails {
    pub po_no: Option<String>,
    /// ISO date, validated.
    pub po_date: Option<String>,
    pub challan_no: Option<String>,
    /// ISO date, validated.
    pub challan_date: Option<String>,
    /// The transporter's name, as it prints.
    pub transport: Option<String>,
    /// The lorry receipt number.
    pub lr_no: Option<String>,
    /// ISO date, validated.
    pub lr_date: Option<String>,
    /// The truck's number.
    pub vehicle: Option<String>,
    pub eway_bill: Option<String>,
    /// Credit days. The due date is the bill's date plus this, worked out when the paper is
    /// drawn and never stored, so the two cannot disagree.
    pub payment_days: Option<i64>,
}

/// The columns, in one place: the insert and the read have to agree, and this is how they do.
const COLUMNS: &str = "po_no, po_date, challan_no, challan_date, transport, lr_no, lr_date, \
                       vehicle, eway_bill, payment_days";

/// Write the block for a voucher, replacing whatever was there.
///
/// The voucher has to exist: details for nothing are a row nobody can print. Writing an empty
/// [`BillDetails`] is allowed and stores a row of blanks, which prints exactly like no row at
/// all; [`clear`] is the way to say "this bill has none of this".
pub fn save(conn: &Connection, voucher_id: i64, details: &BillDetails) -> Result<()> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT id FROM voucher WHERE id = ?1",
            [voucher_id],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(BookselfError::not_found(format!(
            "no voucher {voucher_id} to put bill details on"
        )));
    }

    let po_date = clean_date(details.po_date.as_deref(), "PO date")?;
    let challan_date = clean_date(details.challan_date.as_deref(), "challan date")?;
    let lr_date = clean_date(details.lr_date.as_deref(), "LR date")?;
    if let Some(days) = details.payment_days {
        if days < 0 {
            return Err(BookselfError::validation(format!(
                "credit days {days} is before the bill; write the days the buyer was given, or \
                 leave it blank for cash"
            )));
        }
    }

    conn.execute(
        &format!(
            "INSERT INTO bill_details (voucher_id, {COLUMNS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(voucher_id) DO UPDATE SET
                 po_no = excluded.po_no, po_date = excluded.po_date,
                 challan_no = excluded.challan_no, challan_date = excluded.challan_date,
                 transport = excluded.transport, lr_no = excluded.lr_no,
                 lr_date = excluded.lr_date, vehicle = excluded.vehicle,
                 eway_bill = excluded.eway_bill, payment_days = excluded.payment_days"
        ),
        params![
            voucher_id,
            text(details.po_no.as_deref()),
            po_date,
            text(details.challan_no.as_deref()),
            challan_date,
            text(details.transport.as_deref()),
            text(details.lr_no.as_deref()),
            lr_date,
            text(details.vehicle.as_deref()),
            text(details.eway_bill.as_deref()),
            details.payment_days,
        ],
    )?;
    Ok(())
}

/// The block for a voucher, or `None` when the shop has never filled it in.
pub fn get(conn: &Connection, voucher_id: i64) -> Result<Option<BillDetails>> {
    let found = conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM bill_details WHERE voucher_id = ?1"),
            [voucher_id],
            |row| {
                Ok(BillDetails {
                    po_no: row.get(0)?,
                    po_date: row.get(1)?,
                    challan_no: row.get(2)?,
                    challan_date: row.get(3)?,
                    transport: row.get(4)?,
                    lr_no: row.get(5)?,
                    lr_date: row.get(6)?,
                    vehicle: row.get(7)?,
                    eway_bill: row.get(8)?,
                    payment_days: row.get(9)?,
                })
            },
        )
        .optional()?;
    Ok(found)
}

/// Take the block off a voucher: the bill prints as though it never had one.
pub fn clear(conn: &Connection, voucher_id: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM bill_details WHERE voucher_id = ?1",
        [voucher_id],
    )?;
    Ok(())
}

/// The due date a bill carries: its own date plus the credit days it was given.
///
/// Worked out rather than stored, so the two cannot drift: change the credit days and the due
/// date on the paper changes with them.
pub fn due_date(bill_date: &str, payment_days: i64) -> Result<String> {
    dates::add_days(bill_date, payment_days)
}

/// A field as stored: blank is nothing, not an empty string. A blank line in the middle of a
/// bill is a bug, not a feature.
fn text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

/// A date is a date, or it is refused with the engine's own words.
fn clean_date(value: Option<&str>, which: &str) -> Result<Option<String>> {
    match value.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => dates::validate(text)
            .map(Some)
            .map_err(|error| BookselfError::validation(format!("{which}: {error}"))),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_field_is_stored_as_nothing() {
        assert_eq!(text(Some("   ")), None);
        assert_eq!(text(None), None);
        assert_eq!(text(Some(" PO-27 ")), Some("PO-27".to_string()));
    }

    #[test]
    fn a_date_that_is_not_a_date_is_refused_by_name() {
        let refused = clean_date(Some("2026-04-31"), "PO date").expect_err("31 April");
        let message = refused.to_string();
        assert!(message.contains("PO date"), "{message}");
        assert_eq!(clean_date(Some("   "), "PO date").unwrap(), None);
        assert_eq!(
            clean_date(Some(" 2026-04-30 "), "PO date").unwrap(),
            Some("2026-04-30".to_string())
        );
    }

    #[test]
    fn the_due_date_is_the_bill_plus_its_credit_days() {
        assert_eq!(due_date("2026-12-24", 30).unwrap(), "2027-01-23");
        assert_eq!(due_date("2026-12-24", 0).unwrap(), "2026-12-24");
        assert!(due_date("2026-02-30", 30).is_err());
    }
}
