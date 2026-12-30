//! Vouchers out: the transactions as a portable document, and the way back in.
//!
//! This is the other half of moving a shop's books. [`crate::masters`] carries the vocabulary
//! -- the chart, the ledgers and the items; this carries what the shop did with it. Like the
//! masters, the file holds **names, never database ids**, and no timestamp, so the same books
//! always produce the same bytes and two exports can be compared with `fc`.
//!
//! Three decisions shape it, and they are written down in `docs/vouchers-file-scope.md`:
//!
//! * **The legs are the legs.** A voucher goes out with its ledger legs and its goods
//!   exactly as they were posted, and comes back through [`crate::voucher::replay`], which
//!   re-derives nothing. A sale of 1,000 is a sale of 1,000 on the other side, not a sale
//!   this build would have calculated differently today.
//! * **Documents are reported, not carried.** An order and a challan are paper in flight --
//!   they hold no money. Leaving them behind cannot change a single rupee, and carrying them
//!   would mean carrying a half-billed challan that moves stock twice. The import says how
//!   many it left.
//! * **A cancelled voucher arrives cancelled,** with the reason it was cancelled for. The
//!   audit trail is part of the books, and a migration that quietly dropped it would be
//!   lying about the shop's history.

use crate::error::{BookselfError, Result};
use crate::items;
use crate::masters::MastersCompany;
use crate::models::{Company, Side, VoucherType};
use crate::stock;
use crate::voucher::{self, Adjust, Charges, Fx, LineInput};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

/// What the file says it is, so a masters file is never mistaken for one of these.
pub const FORMAT: &str = "bookself.vouchers";

/// Bumped when the shape changes in a way an older reader cannot survive.
pub const VERSION: u32 = 1;

/// One ledger leg of a voucher, by ledger name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub ledger: String,
    /// `debit` or `credit`.
    pub side: String,
    /// Paise, always positive. The legs of one voucher have to balance, or it is refused.
    pub amount: i64,
}

/// One item line of a voucher, by item name.
///
/// The quantity is **positive** and unsigned on purpose: the voucher type says which way the
/// goods went (a sale out, a purchase in, a credit note back), exactly as it does on the entry
/// form. A signed file would be two ways of saying the same thing, and one of them wrong.
///
/// The one exception is the **stock journal** (m113): its lines are their own directions, so the
/// file keeps the sign it was posted with. Reading it back unsigned would flip every outward
/// line inward and leave the shelf twice as full as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileItem {
    pub item: String,
    /// Milli-units: 2.5 kg is 2500.
    pub quantity: i64,
    /// Paise per whole unit.
    pub rate: i64,
    /// Paise; what the line is worth. Checked against quantity x rate on the way in.
    pub amount: i64,
}

/// One voucher, as the file writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileVoucher {
    /// `sale`, `purchase`, `credit_note`, `debit_note`, `payment`, `receipt`, `contra`,
    /// `journal` -- and the three documents, which the import reports and leaves behind.
    pub voucher_type: String,
    pub number: String,
    pub date: String,
    pub narration: String,
    /// Only a document carries one; `None` on every money voucher.
    pub party: Option<String>,
    /// Paise taken off the top before the tax, and the paisa the total was rounded by.
    pub discount: i64,
    pub round_off: i64,
    /// Paise of charges the bill added on top of the goods -- freight, packing, testing -- which
    /// are inside its taxable value (m103). Zero on every file written before they existed, and
    /// on nearly every voucher in the files written after: hence the defaults, so an older file
    /// still reads.
    #[serde(default)]
    pub transport: i64,
    #[serde(default)]
    pub packing: i64,
    #[serde(default)]
    pub testing: i64,
    /// The TCS rate the bill collected at and the paise it came to. Zero and zero on nearly
    /// every voucher, which is why they carry defaults too.
    #[serde(default)]
    pub tcs_bp: i64,
    #[serde(default)]
    pub tcs: i64,
    pub entries: Vec<FileEntry>,
    pub items: Vec<FileItem>,
    /// The currency the bill was written in, if it was not rupees, and what one unit was worth
    /// in millionths of a rupee (`83.25` is `83250000`), and the bill's own total in that
    /// currency's hundredths. `None`/zero on a rupee voucher -- and on every file written
    /// before v9, which is why they carry a default: an old file is a file of rupee vouchers.
    ///
    /// The legs in [`FileVoucher::entries`] are rupees either way (docs/forex-scope.md).
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub fx_rate_micro: i64,
    #[serde(default)]
    pub fx_total: i64,
    /// `Some` when the voucher was cancelled in the source books, with when and why.
    pub cancelled_at: Option<String>,
    pub cancel_reason: Option<String>,
}

/// A company's vouchers: who it is, and everything it posted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vouchers {
    pub format: String,
    pub version: u32,
    pub company: MastersCompany,
    /// Oldest first, and by number inside a date, so the file reads like a day book.
    pub vouchers: Vec<FileVoucher>,
}

impl Vouchers {
    /// Read a company's vouchers out of the books.
    pub fn read(conn: &Connection, company: &Company) -> Result<Vouchers> {
        let ids: Vec<i64> = {
            let mut statement =
                conn.prepare("SELECT id FROM voucher WHERE company_id = ?1 ORDER BY date, id")?;
            let rows = statement.query_map(params![company.id], |row| row.get::<_, i64>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let mut vouchers = Vec::with_capacity(ids.len());
        for id in ids {
            let posted = voucher::get(conn, id)?;
            let adjust = voucher::adjust_of(conn, id)?;
            let lines = stock::lines_of(conn, id)?;

            let entries = posted
                .entries
                .iter()
                .map(|entry| FileEntry {
                    ledger: entry.ledger_name.clone(),
                    side: entry.side.as_str().to_string(),
                    amount: entry.amount,
                })
                .collect();
            let items = lines
                .iter()
                .map(|line| FileItem {
                    item: line.item_name.clone(),
                    // The stock book stores the direction in the sign; the file does not -- except
                    // on a stock journal, whose lines are their own directions and stay signed.
                    quantity: if posted.voucher_type.moves_stock_only() {
                        line.quantity
                    } else {
                        line.quantity.abs()
                    },
                    rate: line.rate,
                    amount: line.amount,
                })
                .collect();

            vouchers.push(FileVoucher {
                voucher_type: posted.voucher_type.as_str().to_string(),
                number: posted.number,
                date: posted.date,
                narration: posted.narration,
                party: posted.party,
                discount: adjust.discount,
                round_off: adjust.round_off,
                transport: adjust.charges.transport,
                packing: adjust.charges.packing,
                testing: adjust.charges.testing,
                tcs_bp: adjust.tcs_bp,
                tcs: adjust.tcs,
                entries,
                items,
                currency: posted.currency,
                fx_rate_micro: posted.fx_rate_micro,
                fx_total: posted.fx_total,
                cancelled_at: posted.cancelled_at,
                cancel_reason: posted.cancel_reason,
            });
        }

        Ok(Vouchers {
            format: FORMAT.to_string(),
            version: VERSION,
            company: MastersCompany {
                name: company.name.clone(),
                gstin: company.gstin.clone(),
                state_code: company.state_code.clone(),
                fiscal_year_start: company.fiscal_year_start.clone(),
                base_currency: company.base_currency.clone(),
            },
            vouchers,
        })
    }

    /// The document as pretty JSON, so a person can read it and a diff stays small.
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|error| BookselfError::json(error.to_string()))
    }

    /// Read a document back, refusing anything that is not a vouchers file of a version this
    /// build understands, and refusing a file that could not be posted as it stands.
    ///
    /// The checks live here rather than at the call site so the importer cannot forget them:
    /// a number series with a hole or a repeat is what a half-read file looks like.
    pub fn from_json(text: &str) -> Result<Vouchers> {
        // The `format` first, before the shape. A masters file is not a *broken* vouchers
        // file -- it is a different document, and the shopkeeper should be told which one
        // they have instead of being handed a field that is missing.
        let format = format_of(text)?;
        if format != FORMAT {
            return Err(BookselfError::validation(format!(
                "not a vouchers file: {format}"
            )));
        }
        let document: Vouchers =
            serde_json::from_str(text).map_err(|error| BookselfError::json(error.to_string()))?;
        if document.version != VERSION {
            return Err(BookselfError::validation(format!(
                "vouchers version {} is not version {}",
                document.version, VERSION
            )));
        }

        let mut seen: std::collections::HashSet<(String, String)> =
            std::collections::HashSet::new();
        for posted in &document.vouchers {
            let kind = VoucherType::parse(&posted.voucher_type).ok_or_else(|| {
                BookselfError::validation(format!(
                    "{} is not a voucher type this build knows",
                    posted.voucher_type
                ))
            })?;
            if posted.number.trim().is_empty() {
                return Err(BookselfError::validation(format!(
                    "a {} with no number",
                    kind.as_str().replace('_', " ")
                )));
            }
            crate::dates::validate(&posted.date)?;

            let key = (kind.as_str().to_string(), posted.number.to_lowercase());
            if !seen.insert(key) {
                return Err(BookselfError::Duplicate(format!(
                    "{} {} appears twice in the file",
                    kind.as_str().replace('_', " "),
                    posted.number
                )));
            }

            for entry in &posted.entries {
                if entry.ledger.trim().is_empty() {
                    return Err(BookselfError::validation(format!(
                        "{} {} has a leg with no ledger",
                        kind.as_str().replace('_', " "),
                        posted.number
                    )));
                }
                if Side::parse(entry.side.trim()).is_none() {
                    return Err(BookselfError::validation(format!(
                        "{} {} has a leg on side {:?}, which is neither debit nor credit",
                        kind.as_str().replace('_', " "),
                        posted.number,
                        entry.side
                    )));
                }
                if entry.amount <= 0 {
                    return Err(BookselfError::validation(format!(
                        "{} {} has a leg of {}; a leg is a positive amount",
                        kind.as_str().replace('_', " "),
                        posted.number,
                        crate::money::format_paise(entry.amount)
                    )));
                }
            }

            for line in &posted.items {
                if line.item.trim().is_empty() {
                    return Err(BookselfError::validation(format!(
                        "{} {} has an item line with no item",
                        kind.as_str().replace('_', " "),
                        posted.number
                    )));
                }
                // Zero is never a movement. A negative one is only a stock journal's, where the
                // sign is the line's own direction (m113).
                if line.quantity == 0 || (!kind.moves_stock_only() && line.quantity < 0) {
                    return Err(BookselfError::validation(format!(
                        "{} {} has a line of {:?} with no quantity; the voucher type says which \
                         way the goods went",
                        kind.as_str().replace('_', " "),
                        posted.number,
                        line.item
                    )));
                }
                if line.rate < 0 {
                    return Err(BookselfError::validation(format!(
                        "{} {} has a negative rate for {:?}",
                        kind.as_str().replace('_', " "),
                        posted.number,
                        line.item
                    )));
                }
            }
        }
        Ok(document)
    }

    /// The file name the export folder uses: `vouchers-2026-12-27.json`.
    pub fn file_name(&self, date: &str, extension: &str) -> String {
        format!("vouchers-{}.{}", date.trim(), extension)
    }
}

/// What an import did, so the window can say something true about it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportOutcome {
    /// Live money vouchers posted.
    pub vouchers_imported: usize,
    /// Vouchers that arrived cancelled, posted and then cancelled with the reason the file
    /// gives -- the audit trail travels with the books.
    pub cancelled_imported: usize,
    /// Orders and challans the file carried and the import left behind: paper in flight,
    /// which holds no money and cannot be half-replayed.
    pub documents_left: usize,
}

/// Bring a vouchers document into a company's books.
///
/// The rules are the engine's own, checked here rather than in the window:
///
/// * **Empty books only.** The same rule the masters have, and for the same reason: a
///   voucher number means what it means because nothing else has it yet. A shop moving to a
///   new install has empty books; a shop merging two sets of books needs a decision this
///   patch does not make.
/// * **The same shop.** Company name, financial year start, state code and GSTIN are checked
///   by `masters::same_shop`, because the date of a voucher is read against the year it
///   belongs to.
/// * **Names, and nothing else.** A ledger or an item the target does not have is refused by
///   the engine -- `voucher::replay` will not invent an account.
/// * **The item lines have to add up.** A line's `amount` must be its quantity x rate, so a
///   hand-edited file cannot post a bill whose detail and whose ledger disagree.
/// * **All or nothing.** Every write is in one transaction: a refusal half way through leaves
///   the books exactly as they were.
pub fn import(conn: &Connection, company: &Company, document: &Vouchers) -> Result<ImportOutcome> {
    if document.format != FORMAT {
        return Err(BookselfError::validation(format!(
            "not a vouchers file: {}",
            document.format
        )));
    }
    if document.version != VERSION {
        return Err(BookselfError::validation(format!(
            "vouchers version {} is not version {}",
            document.version, VERSION
        )));
    }

    // Cancelled vouchers count too: their entries are in the database and they hold numbers
    // out of the series, so the books are not empty even when nothing is live.
    let posted = voucher::count(conn, company.id)? + voucher::count_cancelled(conn, company.id)?;
    if posted > 0 {
        return Err(BookselfError::validation(format!(
            "this company already has {posted} voucher(s); a vouchers file can only be imported \
             into empty books"
        )));
    }

    crate::masters::same_shop(company, &document.company)?;

    let mut outcome = ImportOutcome::default();
    let mut seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let tx = conn.unchecked_transaction()?;

    for file in &document.vouchers {
        let kind = VoucherType::parse(&file.voucher_type).ok_or_else(|| {
            BookselfError::validation(format!(
                "{} is not a voucher type this build knows",
                file.voucher_type
            ))
        })?;

        // Paper in flight: an order or a challan holds no money, and a challan that a bill
        // already took over would move the same goods twice. Reported, never replayed.
        if kind.is_document() {
            outcome.documents_left += 1;
            continue;
        }

        let key = (kind.as_str().to_string(), file.number.to_lowercase());
        if !seen.insert(key) {
            return Err(BookselfError::Duplicate(format!(
                "{} {} appears twice in the file",
                kind.as_str().replace('_', " "),
                file.number
            )));
        }

        let mut lines = Vec::with_capacity(file.entries.len());
        for entry in &file.entries {
            let side = Side::parse(entry.side.trim()).ok_or_else(|| {
                BookselfError::validation(format!(
                    "{} {} has a leg on side {:?}",
                    kind.as_str().replace('_', " "),
                    file.number,
                    entry.side
                ))
            })?;
            lines.push(LineInput {
                ledger: entry.ledger.trim(),
                side,
                amount: entry.amount,
            });
        }

        let mut item_lines = Vec::with_capacity(file.items.len());
        for line in &file.items {
            let worth = items::value_of(line.quantity.abs(), line.rate);
            if worth != line.amount {
                return Err(BookselfError::validation(format!(
                    "{} {}: the line for {:?} says {} but its quantity and rate make {}. The \
                     invoice detail and the ledger are the same bill; make them agree.",
                    kind.as_str().replace('_', " "),
                    file.number,
                    line.item,
                    crate::money::format_paise(line.amount),
                    crate::money::format_paise(worth)
                )));
            }
            item_lines.push(stock::NewLine::new(
                line.item.trim(),
                line.quantity,
                line.rate,
            ));
        }

        let posted = voucher::replay(
            &tx,
            company,
            kind,
            Some(&file.date),
            &file.narration,
            Some(&file.number),
            &lines,
            &item_lines,
            file.party.as_deref(),
            Adjust {
                discount: file.discount,
                round_off: file.round_off,
                // Old files carry no charges and no TCS, and their defaults read as what they
                // were: a bill that added nothing on top and collected nothing after.
                charges: Charges {
                    transport: file.transport,
                    packing: file.packing,
                    testing: file.testing,
                },
                tcs_bp: file.tcs_bp,
                tcs: file.tcs,
            },
            // A bill written in another currency arrives with its own figures, and they are
            // carried as columns only: the legs in the file are already rupees, and nothing is
            // converted again on the way in (docs/forex-scope.md, F2).
            Fx {
                currency: file.currency.as_deref(),
                rate_micro: file.fx_rate_micro,
                total: file.fx_total,
            },
        )
        .map_err(|error| match error {
            // A ledger or an item the target has never heard of is not a bug in the file:
            // it is the masters that have not arrived. Say so, and say what to do.
            BookselfError::NotFound(message) => BookselfError::validation(format!(
                "{} {}: {message}. Import this shop's masters file first -- a vouchers file \
                 names ledgers and items, and it will not invent them.",
                kind.as_str().replace('_', " "),
                file.number
            )),
            other => other,
        })?;

        match &file.cancelled_at {
            Some(at) => {
                let reason = file
                    .cancel_reason
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .unwrap_or("cancelled in the source books");
                voucher::cancel_at(&tx, posted.id, reason, at)?;
                outcome.cancelled_imported += 1;
            }
            None => outcome.vouchers_imported += 1,
        }
    }

    tx.commit()?;
    Ok(outcome)
}

/// The `format` a JSON document says it is, without committing to either reader.
///
/// The window uses this to send a file to the right importer: a shopkeeper should not have to
/// know which of two buttons a downloaded file wants.
pub fn format_of(text: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct Head {
        format: String,
    }
    let head: Head =
        serde_json::from_str(text).map_err(|error| BookselfError::json(error.to_string()))?;
    Ok(head.format)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_not_ours_is_refused_by_its_own_format_field() {
        let refused = Vouchers::from_json("{\"format\": \"bookself.masters\", \"version\": 1}");
        assert!(refused.is_err());
        assert_eq!(
            format_of("{\"format\": \"bookself.masters\"}").expect("format"),
            crate::masters::FORMAT
        );
        assert!(!format_of("not json").unwrap_err().to_string().is_empty());
    }

    #[test]
    fn a_voucher_type_this_build_does_not_know_is_refused() {
        let text = serde_json::json!({
            "format": FORMAT,
            "version": VERSION,
            "company": {
                "name": "Test Traders",
                "gstin": null,
                "state_code": "08",
                "fiscal_year_start": "2026-04-01",
                "base_currency": "INR"
            },
            "vouchers": [{
                "voucher_type": "vibes",
                "number": "X-1",
                "date": "2026-04-01",
                "narration": "",
                "party": null,
                "discount": 0,
                "round_off": 0,
                "entries": [],
                "items": [],
                "cancelled_at": null,
                "cancel_reason": null
            }]
        })
        .to_string();
        let refused = Vouchers::from_json(&text).expect_err("refused");
        assert!(
            refused.to_string().contains("not a voucher type"),
            "{refused}"
        );
    }
}
