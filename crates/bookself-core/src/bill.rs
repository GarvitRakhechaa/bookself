//! The bill as data: what prints on paper, gathered from the books.
//!
//! A bill is not a second set of books and it is not a report either. It is one voucher
//! read the way the customer's copy reads -- who sold, who bought, what was on it, what
//! tax was charged, and what the buyer pays -- plus the few lines that belong only on
//! paper (the shop's address, its footer).
//!
//! Nothing here draws anything: [`Bill`] is the ingredients, and the HTML sheet that the
//! shopkeeper prints is written from it (`docs/bill-scope.md`, m45). Keeping the two apart
//! is what lets the figures be tested without a browser and the paper change without
//! touching the books.
//!
//! Three rules shape the gathering:
//!
//! * **The books are the truth, not the item master.** The taxable value and the tax come
//!   from the voucher's own legs. Item lines are fetched to *describe* the goods, and when
//!   they disagree with the ledger the bill says so in [`Bill::notes`] instead of quietly
//!   correcting either side.
//! * **A bill that cannot be a tax invoice still prints.** A shop with no GSTIN gets a
//!   bill, a note saying it is not a tax invoice, and no refusal -- the shopkeeper has to
//!   hand the customer something.
//! * **A cancelled or non-bill voucher is refused**, by number, in words a shopkeeper
//!   understands.

use crate::chart;
use crate::company;
use crate::error::{BookselfError, Result};
use crate::gstr1;
use crate::ledger;
use crate::models::{Company, Entry, Ledger, Side, Voucher, VoucherType};
use crate::money;
use rusqlite::{params, Connection};

/// The shop's own side of the bill: the lines that print above and below the goods.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seller {
    pub name: String,
    pub gstin: Option<String>,
    pub state_code: Option<String>,
    /// As typed on the My shop screen; line breaks kept, because an address has lines.
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    /// Terms, bank details, a thank-you -- whatever the shop prints above the fold.
    pub footer: Option<String>,
    /// The line under the shop's name: what it deals in. Printed on a tax invoice, and the
    /// first thing a buyer reads, so it belongs to the shop and not to the paper.
    pub tagline: Option<String>,
    /// The shop's own PAN. Beside the GSTIN it is what makes a bill a document an accountant
    /// files, and the prefix of a GSTIN *is* a PAN -- which is why the paper can fall back to
    /// one when the shop never typed the other.
    pub pan: Option<String>,
    pub bank_name: Option<String>,
    pub bank_account: Option<String>,
    pub bank_ifsc: Option<String>,
    pub bank_branch: Option<String>,
    /// The UPI ID the bill's QR pays (m134). `None` prints no QR at all: a code that pays
    /// nobody is worse than no code, because the customer finds out after scanning it.
    pub upi_vpa: Option<String>,
    /// One term per line. Numbering them is the paper's job.
    pub terms: Option<String>,
}

/// Who the bill is against.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Buyer {
    pub name: String,
    pub gstin: Option<String>,
    pub state_code: Option<String>,
    /// True when the buyer is registered, which is what makes this a B2B bill.
    pub registered: bool,
    /// Where the buyer is, from the party master. A bill-to block without it is a bill a
    /// transporter will not carry.
    pub address: Option<String>,
    /// Where the goods go, when that is not the same place. Falls back to [`Self::address`]
    /// on the paper, because goods go where the buyer is unless the shop says otherwise.
    pub ship_to: Option<String>,
    /// The buyer's PAN: typed on the party master, or read off the GSTIN -- characters three
    /// to twelve of `27AABCCIS91G1ZR` are `AABCCIS91G`.
    pub pan: Option<String>,
    /// How the shop reaches the buyer, from the party master (schema v21): printed in the
    /// buyer block under the PAN when they are there.
    pub phone: Option<String>,
    pub email: Option<String>,
    /// The buyer's own bank, from the party master: printed under the contact lines when
    /// the shop has filled it in -- on a purchase bill, where the buyer is the supplier,
    /// it is the account the payment goes to.
    pub bank_name: Option<String>,
    pub bank_account: Option<String>,
    pub bank_ifsc: Option<String>,
}

/// One line of goods on the paper.
///
/// `quantity` and `rate` are `None` on a lump-sum bill: the shop sold "goods worth
/// 5,000" and never wrote down what or how much, and the paper says that instead of
/// inventing a quantity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillLine {
    pub description: String,
    pub hsn: Option<String>,
    pub unit: Option<String>,
    /// Milli-units; `2_500` is 2.5 of whatever the unit says.
    pub quantity: Option<i64>,
    /// Paise per whole unit.
    pub rate: Option<i64>,
    /// Paise; what this line is worth before tax.
    pub amount: i64,
    /// The item's own rate, in basis points. Shown so a wrong line can be spotted.
    pub gst_rate_bp: i64,
}

/// One rate's worth of tax: the row a bill's summary is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaxRow {
    pub rate_bp: i64,
    /// Paise this rate was charged on.
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
}

impl TaxRow {
    /// What this row adds to the bill.
    pub fn tax(&self) -> i64 {
        self.cgst + self.sgst + self.igst
    }
}

/// A voucher read as the customer's copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bill {
    pub seller: Seller,
    pub buyer: Buyer,
    /// Sale, purchase, credit note or debit note -- the four that have a paper.
    pub kind: VoucherType,
    pub number: String,
    /// ISO date, as the books keep it.
    pub date: String,
    pub narration: String,
    pub lines: Vec<BillLine>,
    /// True when the voucher carried item lines at all.
    pub itemised: bool,
    /// Paise; what the goods were worth before the bill's discount: `taxable + discount`.
    pub gross: i64,
    /// Paise; the discount taken off the top before the tax. Zero when the bill gave none.
    /// Not a ledger leg -- it is money the shop never asked for, not money it spent.
    pub discount: i64,
    /// Paise; the taxable value, straight from the sales (or purchase) leg. This is the
    /// figure the tax was charged on: the gross value less the discount, **plus the charges**
    /// the bill added (m103) -- which is why the paper prints them above the tax.
    pub taxable: i64,
    /// Paise the bill added on top of the goods: freight, packing and forwarding, testing.
    /// Zero on nearly every bill. Inside `taxable`, so the tax on them is ordinary GST.
    pub charges: crate::voucher::Charges,
    /// The TCS rate the bill collected at, in basis points, and the paise it came to. Not part
    /// of `taxable` and not GST: money the buyer pays the shop to deposit for the government.
    /// `0` and `0` on nearly every bill -- and the paper still prints the row, at 0.00, because
    /// a form number that only sometimes appears is a form the shopkeeper cannot trust (m103).
    pub tcs_bp: i64,
    pub tcs: i64,
    /// Paise the rounded total moved, positive when it was rounded up. This one is a leg,
    /// on the Round Off ledger.
    pub round_off: i64,
    /// Empty when no tax was charged.
    pub tax_rows: Vec<TaxRow>,
    pub tax_total: i64,
    /// Paise; what the buyer pays. The party's own leg, so the paper and the ledger agree.
    pub total: i64,
    /// The total in words, the way an Indian bill ends.
    pub in_words: String,
    /// The currency the bill was **written** in, when it was not rupees: which one, at what
    /// rate, and the customer's own total. `None` on a rupee bill. `total` above is the rupees
    /// that were posted either way, so the paper can say both without recomputing the second
    /// (docs/forex-scope.md, F3).
    pub fx: Option<crate::fx::Foreign>,
    /// True when CGST + SGST are charged instead of IGST.
    pub intra_state: bool,
    /// Everything the paper should confess to: a missing GSTIN, lines with no HSN, an
    /// item taxed at another rate than the bill charged.
    pub notes: Vec<String>,
    /// The block across the top of a tax invoice: the buyer's PO, the challan, the
    /// transporter, the lorry receipt, the e-way bill and the credit days. Empty when the
    /// shop has never filled it in, and an empty block prints as dashes.
    pub details: crate::bill_details::BillDetails,
    /// The date the money is due: the bill's own date plus the credit days, worked out rather
    /// than stored, so the two cannot disagree. `None` on a cash bill.
    pub due: Option<String>,
    /// Milli-units: how much went out of the shop, added up across the lines that have a
    /// quantity. Zero on a lump-sum bill, which is the truth about a bill nobody itemised.
    pub total_quantity: i64,
}

impl Bill {
    /// Read one voucher as a bill.
    ///
    /// Reads only. Refuses a voucher from another company, a cancelled voucher, and the
    /// four kinds that are not documents (payment, receipt, contra, journal).
    pub fn build(conn: &Connection, company: &Company, voucher_id: i64) -> Result<Self> {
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
        if !matches!(
            kind,
            VoucherType::Sale
                | VoucherType::Purchase
                | VoucherType::CreditNote
                | VoucherType::DebitNote
        ) {
            return Err(BookselfError::validation(format!(
                "{} {} is a {} voucher -- there is no bill to print",
                kind.prefix(),
                voucher.number,
                kind.as_str().replace('_', " ")
            )));
        }
        if voucher.is_cancelled() {
            let reason = voucher.cancel_reason_text();
            return Err(BookselfError::validation(format!(
                "{} {} was cancelled{} -- a cancelled bill is not printed",
                kind.prefix(),
                voucher.number,
                if reason.is_empty() {
                    String::new()
                } else {
                    format!(": {reason:?}")
                }
            )));
        }

        let mut notes = Vec::new();
        // Read from the file, not from the company value the window is holding: a bill must
        // carry what the My shop screen saved a minute ago.
        let seller = seller_of(conn, company.id)?;
        if seller.gstin.is_none() {
            notes.push(
                "the shop has no GSTIN: this is a bill, not a tax invoice -- set it and the \
                 next print carries it"
                    .to_string(),
            );
        }

        // The party: debtors for a sale, creditors for a purchase.
        let party_group = if matches!(kind, VoucherType::Sale | VoucherType::CreditNote) {
            chart::GROUP_DEBTORS
        } else {
            chart::GROUP_CREDITORS
        };
        let party = party_of(conn, &voucher, party_group)?;
        let buyer = Buyer {
            name: party.name.clone(),
            gstin: party.gstin.clone(),
            state_code: party.state_code.clone(),
            registered: party.gstin.is_some(),
            pan: party
                .pan
                .clone()
                .or_else(|| pan_from_gstin(party.gstin.as_deref())),
            address: party.address.clone(),
            ship_to: party.ship_to.clone(),
            phone: party.phone.clone(),
            email: party.email.clone(),
            bank_name: party.bank_name.clone(),
            bank_account: party.bank_account.clone(),
            bank_ifsc: party.bank_ifsc.clone(),
        };
        if !buyer.registered {
            notes.push(format!(
                "{} has no GSTIN, so this is a B2C bill and the tax cannot be claimed by them",
                buyer.name
            ));
        }

        // What the bill took off the top, what it added on top and what the rounding moved, as
        // the post wrote them. A books file from before them reports zeros, which is true.
        let (discount, round_off, charges, tcs_bp, tcs) = conn.query_row(
            "SELECT discount_paise, round_off_paise,
                    transport_paise, pf_paise, testing_paise, tcs_bp, tcs_paise
             FROM voucher WHERE id = ?1",
            params![voucher_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    crate::voucher::Charges {
                        transport: row.get(2)?,
                        packing: row.get(3)?,
                        testing: row.get(4)?,
                    },
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )?;

        let taxable = trading_value(conn, &voucher, kind)?;
        // The goods alone: the taxable value has the charges inside it, so they come back out
        // for this line -- and the paper's own rows put them back above the tax.
        let gross = taxable - charges.total() + discount;
        let (cgst, sgst, igst) = tax_legs(&voucher.entries);
        let tax_total = cgst + sgst + igst;
        let rate_bp = gstr1::rate_for(taxable, cgst, sgst, igst);
        let tax_rows = if tax_total == 0 {
            Vec::new()
        } else {
            vec![TaxRow {
                rate_bp,
                taxable,
                cgst,
                sgst,
                igst,
            }]
        };

        let total = party_leg(&voucher.entries, &party.name, kind);
        if total <= 0 {
            return Err(BookselfError::validation(format!(
                "{} {} has no leg on {}'s side with a figure on it, so there is no total to \
                 print",
                kind.prefix(),
                voucher.number,
                party.name
            )));
        }

        let (lines, itemised) = lines_of(conn, &voucher, gross, &mut notes)?;
        let total_quantity = lines.iter().filter_map(|line| line.quantity).sum();
        // Only an itemised bill can be wrong about a particular item: a lump-sum line has no
        // HSN to be missing and no rate of its own to disagree with.
        if itemised {
            for line in &lines {
                if line.hsn.is_none() {
                    notes.push(format!(
                        "item {:?} has no HSN code, so the bill prints without one",
                        line.description
                    ));
                }
                if tax_total > 0 && line.gst_rate_bp != rate_bp {
                    notes.push(format!(
                        "item {:?} is at {}% but this bill charged {}% -- one of the two is wrong",
                        line.description,
                        money::rate_text(line.gst_rate_bp),
                        money::rate_text(rate_bp)
                    ));
                }
            }
        }

        // What the bill was written in, read beside the rupees it posted. A cancelled or
        // rupee voucher has none, and neither has one written before this column existed.
        let fx = crate::fx::foreign(
            conn,
            voucher.currency.as_deref(),
            voucher.fx_rate_micro,
            voucher.fx_total,
        );

        // The block across the top, and the due date worked out from it. A shop that has
        // never filled the block in gets an empty one, which prints as dashes -- not a bill
        // with a wrong date on it.
        let details = crate::bill_details::get(conn, voucher_id)?.unwrap_or_default();
        let due = match details.payment_days {
            Some(days) => crate::bill_details::due_date(&voucher.date, days).ok(),
            None => None,
        };

        Ok(Self {
            seller,
            buyer,
            kind,
            number: voucher.number.clone(),
            date: voucher.date.clone(),
            narration: voucher.narration.clone(),
            lines,
            itemised,
            gross,
            discount,
            taxable,
            charges,
            tcs_bp,
            tcs,
            round_off,
            tax_rows,
            tax_total,
            total,
            in_words: money::words(total),
            fx,
            intra_state: igst == 0,
            notes,
            details,
            due,
            total_quantity,
        })
    }
}

/// The party ledger behind the voucher, by group.
///
/// Shared with [`crate::fx::settle`], which has to find the same leg to clear it.
pub(crate) fn party_of(conn: &Connection, voucher: &Voucher, group: &str) -> Result<Ledger> {
    for entry in &voucher.entries {
        let account = ledger::get_by_id(conn, entry.ledger_id)?;
        if account.group_name == group {
            return Ok(account);
        }
    }
    Err(BookselfError::validation(format!(
        "{} {} has no {group} ledger, so there is nobody to address the bill to",
        voucher.voucher_type.prefix(),
        voucher.number
    )))
}

/// The taxable value: the trading leg of the voucher (sales for a sale or a credit note,
/// purchase for a purchase or a debit note).
fn trading_value(conn: &Connection, voucher: &Voucher, kind: VoucherType) -> Result<i64> {
    let nature = if matches!(kind, VoucherType::Sale | VoucherType::CreditNote) {
        "income"
    } else {
        "expense"
    };
    let mut total = 0;
    for entry in &voucher.entries {
        let account = ledger::get_by_id(conn, entry.ledger_id)?;
        if account.nature == nature && !is_tax_ledger(&entry.ledger_name) {
            total += entry.amount;
        }
    }
    if total == 0 {
        return Err(BookselfError::validation(format!(
            "{} {} has no {nature} leg to take a taxable value from",
            kind.prefix(),
            voucher.number
        )));
    }
    Ok(total)
}

fn is_tax_ledger(name: &str) -> bool {
    matches!(
        name,
        chart::LEDGER_CGST_OUTPUT
            | chart::LEDGER_SGST_OUTPUT
            | chart::LEDGER_IGST_OUTPUT
            | chart::LEDGER_CGST_INPUT
            | chart::LEDGER_SGST_INPUT
            | chart::LEDGER_IGST_INPUT
    )
}

/// CGST, SGST and IGST carried by the voucher's legs, whichever side they sit on.
fn tax_legs(entries: &[Entry]) -> (i64, i64, i64) {
    let mut cgst = 0;
    let mut sgst = 0;
    let mut igst = 0;
    for entry in entries {
        match entry.ledger_name.as_str() {
            chart::LEDGER_CGST_OUTPUT | chart::LEDGER_CGST_INPUT => cgst += entry.amount,
            chart::LEDGER_SGST_OUTPUT | chart::LEDGER_SGST_INPUT => sgst += entry.amount,
            chart::LEDGER_IGST_OUTPUT | chart::LEDGER_IGST_INPUT => igst += entry.amount,
            _ => {}
        }
    }
    (cgst, sgst, igst)
}

/// What the party pays (a sale) or is owed (a purchase): its own leg, not a sum.
fn party_leg(entries: &[Entry], party: &str, kind: VoucherType) -> i64 {
    let wanted = if matches!(kind, VoucherType::Sale | VoucherType::DebitNote) {
        Side::Debit
    } else {
        Side::Credit
    };
    entries
        .iter()
        .filter(|entry| entry.ledger_name == party && entry.side == wanted)
        .map(|entry| entry.amount)
        .sum()
}

/// The goods, described as the paper needs them.
///
/// A voucher with no item lines is not an error: it prints as one lump-sum line worth the
/// taxable value, and the bill says it was never itemised so nobody reads the blank
/// quantity column as a mistake.
fn lines_of(
    conn: &Connection,
    voucher: &Voucher,
    gross: i64,
    notes: &mut Vec<String>,
) -> Result<(Vec<BillLine>, bool)> {
    // The paper is a rupee document, so a bill written in dollars prints the rupees its lines
    // became -- and the one line above the table says which dollars it was written in
    // (docs/forex-scope.md, F2 and F3).
    let mut stmt = conn.prepare(
        "SELECT i.name, i.unit, i.hsn, i.gst_rate_bp, l.quantity,
                CASE WHEN l.base_rate <> 0 THEN l.base_rate ELSE l.rate END,
                CASE WHEN l.base_amount <> 0 THEN l.base_amount ELSE l.amount END
         FROM voucher_line l JOIN item i ON i.id = l.item_id
         WHERE l.voucher_id = ?1 ORDER BY l.position, l.id",
    )?;
    let rows = stmt.query_map(params![voucher.id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, i64>(5)?,
            row.get::<_, i64>(6)?,
        ))
    })?;
    let mut lines = Vec::new();
    for row in rows {
        let (name, unit, hsn, gst_rate_bp, quantity, rate, amount) = row?;
        lines.push(BillLine {
            description: name,
            hsn,
            unit: Some(unit),
            // The stock book keeps a sale outward as a negative quantity; on the paper the
            // goods are simply two of something.
            quantity: Some(quantity.abs()),
            rate: Some(rate),
            amount,
            gst_rate_bp,
        });
    }

    if lines.is_empty() {
        notes.push(
            "this bill was never itemised: it prints without quantity, rate or HSN".to_string(),
        );
        lines.push(BillLine {
            description: if voucher.narration.trim().is_empty() {
                "Goods".to_string()
            } else {
                voucher.narration.trim().to_string()
            },
            hsn: None,
            unit: None,
            quantity: None,
            rate: None,
            amount: gross,
            gst_rate_bp: 0,
        });
        return Ok((lines, false));
    }

    let written: i64 = lines.iter().map(|line| line.amount).sum();
    if written != gross {
        notes.push(format!(
            "the item lines add up to {} but the goods were billed at {} before any \
             discount -- the ledger figure is what prints",
            money::format_paise(written),
            money::format_paise(gross)
        ));
    }
    Ok((lines, true))
}

/// The shop's own details, read fresh from the books.
///
/// The window holds a company it loaded long ago; a bill must carry what the My shop
/// screen saved a minute ago, not what the window remembers.
pub fn seller_of(conn: &Connection, company_id: i64) -> Result<Seller> {
    let fresh = company::get_by_id(conn, company_id)?;
    Ok(Seller {
        name: fresh.name,
        gstin: fresh.gstin,
        state_code: fresh.state_code,
        address: fresh.address,
        phone: fresh.phone,
        email: fresh.email,
        footer: fresh.bill_footer,
        tagline: fresh.tagline,
        pan: fresh.pan,
        bank_name: fresh.bank_name,
        bank_account: fresh.bank_account,
        bank_ifsc: fresh.bank_ifsc,
        bank_branch: fresh.bank_branch,
        upi_vpa: fresh.upi_vpa,
        terms: fresh.terms,
    })
}

/// The PAN inside a GSTIN, when there is one.
///
/// A GSTIN is fifteen characters: a two-digit state code, then the ten-character PAN, then the
/// entity number, a `Z` and a check digit. `27AABCCIS91G1ZR` therefore carries `AABCCIS91G` --
/// and `27AABCCIS91GZR`, which is fourteen characters, carries nothing at all.
/// A shop that has typed its buyer's GSTIN has already given the paper the PAN, so asking for
/// it twice would only be a way to get it wrong once.
pub(crate) fn pan_from_gstin(gstin: Option<&str>) -> Option<String> {
    let gstin = gstin?.trim();
    if gstin.len() != 15 {
        return None;
    }
    let pan = gstin.get(2..12)?;
    if pan.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        Some(pan.to_ascii_uppercase())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tax_row_knows_what_it_adds() {
        let row = TaxRow {
            rate_bp: 1800,
            taxable: 10_000,
            cgst: 900,
            sgst: 900,
            igst: 0,
        };
        assert_eq!(row.tax(), 1800);
    }

    #[test]
    fn only_the_six_tax_ledgers_are_tax_ledgers() {
        assert!(is_tax_ledger(chart::LEDGER_CGST_OUTPUT));
        assert!(is_tax_ledger(chart::LEDGER_IGST_INPUT));
        assert!(!is_tax_ledger(chart::LEDGER_SALES));
        assert!(!is_tax_ledger("CGST Output (old)"));
    }

    #[test]
    fn the_pan_a_bill_prints_is_typed_or_it_is_the_middle_of_the_gstin() {
        // A GSTIN is state(2) + PAN(10) + entity, Z and a check digit.
        assert_eq!(
            pan_from_gstin(Some("27AABCCIS91G1ZR")).as_deref(),
            Some("AABCCIS91G")
        );
        assert_eq!(
            pan_from_gstin(Some(" 08ABCDE1234F1Z5 ")).as_deref(),
            Some("ABCDE1234F"),
            "spaces are not part of it"
        );
        assert_eq!(pan_from_gstin(None), None, "no GSTIN, no PAN");
        assert_eq!(pan_from_gstin(Some("08ABCDE1234")), None, "not a GSTIN");
        assert_eq!(
            pan_from_gstin(Some("08ABCDE1234F1Z")),
            None,
            "fourteen characters is not a GSTIN"
        );
    }

    #[test]
    fn a_party_leg_is_read_from_the_side_the_kind_puts_it_on() {
        let entries = vec![
            Entry {
                ledger_id: 1,
                ledger_name: "Ram Traders".to_string(),
                side: Side::Debit,
                amount: 11_800,
            },
            Entry {
                ledger_id: 2,
                ledger_name: "Sales A/c".to_string(),
                side: Side::Credit,
                amount: 10_000,
            },
        ];
        assert_eq!(
            party_leg(&entries, "Ram Traders", VoucherType::Sale),
            11_800
        );
        // A credit note puts the party on the other side; asking the sale's side finds
        // nothing rather than a wrong number.
        assert_eq!(
            party_leg(&entries, "Ram Traders", VoucherType::CreditNote),
            0
        );
    }
}
