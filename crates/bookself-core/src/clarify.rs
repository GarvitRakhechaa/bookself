//! Clarification: the mark a bookkeeper puts on a voucher once they have looked at it.
//!
//! Two questions a shop asks that the books could not answer until now. *Which of last month's
//! eighty vouchers has anybody actually checked against the paper?* And, for a bank voucher,
//! *which cheque has cleared?* The bank statement screen already lines a CSV up against the
//! books and says which cheques the bank has not seen -- but nothing it found could be written
//! down, so the next person to open the file started from nothing.
//!
//! A mark is that answer, and it is deliberately a small thing:
//!
//! * **It never changes a figure.** No report reads `voucher_clarification`; the trial balance
//!   of a file with every voucher marked is the same figure as one with none marked. A mark is
//!   a statement about the paper, not about the money.
//! * **It is not a voucher.** Nothing is posted, nothing is cancelled, no entry is touched. The
//!   voucher's own legs stay exactly as the engine wrote them.
//! * **One mark per voucher**, replaced when somebody looks again -- a second look at a voucher
//!   that was marked last week is a new answer, and the worksheet should show the new one.
//! * **A cancelled voucher cannot be marked.** It is out of the books; there is nothing left to
//!   check. A mark made before the cancellation stops counting the moment the voucher is
//!   cancelled, because every read here joins `voucher` and skips a cancelled one.
//!
//! Every mark and every removal leaves a line in the edit log (m71), so the worksheet is
//! backed by the same audit trail as the rest of the books.

use crate::dates;
use crate::db;
use crate::editlog::{self, Action, Kind};
use crate::error::{BookselfError, Result};
use crate::models::VoucherSummary;
use crate::voucher::{self, VoucherFilter};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;

/// A voucher that has been looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clarified {
    pub voucher_id: i64,
    /// The day the paper agreed with the books -- the day a cheque cleared, usually. `None`
    /// when the mark is only "looked at": a cash voucher has no clearing day, and a
    /// bookkeeper who is checking narrations has nothing to write here.
    pub cleared_on: Option<String>,
    /// What the person left behind: "cheque 4471 cleared", "rate looks right". Empty is fine.
    pub note: String,
    /// When the mark was last set, ISO timestamp (UTC).
    pub marked_at: String,
}

impl Clarified {
    /// Does this mark name a day the paper agreed on?
    pub fn is_cleared(&self) -> bool {
        self.cleared_on.is_some()
    }

    /// The note, or an empty string.
    pub fn note_text(&self) -> &str {
        &self.note
    }

    /// The clearing day, or an empty string: what a caller shows without matching on `Option`.
    pub fn cleared_text(&self) -> &str {
        self.cleared_on.as_deref().unwrap_or("")
    }
}

/// Which rows of the worksheet to show.
///
/// The counts a [`Sheet`] carries are always for the whole period; the filter only decides
/// which rows are drawn, so "38 of 52 clarified" stays the same line whichever side is on
/// screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// Everything in the period, marked or not.
    #[default]
    All,
    /// Only the vouchers somebody has looked at.
    Marked,
    /// Only the ones still to look at -- the working list.
    Unmarked,
}

impl Filter {
    /// Every filter, in the order the screen offers them.
    pub const ALL: [Filter; 3] = [Filter::All, Filter::Marked, Filter::Unmarked];

    /// Stable identifier, for a file or a test.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Marked => "marked",
            Self::Unmarked => "unmarked",
        }
    }

    /// Read one back. `None` for a filter this build does not know.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "all" => Some(Self::All),
            "marked" => Some(Self::Marked),
            "unmarked" => Some(Self::Unmarked),
            _ => None,
        }
    }

    /// Does a row with this mark belong on the sheet?
    pub fn keeps(self, marked: bool) -> bool {
        match self {
            Self::All => true,
            Self::Marked => marked,
            Self::Unmarked => !marked,
        }
    }
}

/// One line of the worksheet: a voucher and the mark on it, if there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The voucher as the day book knows it: type, number, date, narration, total.
    pub voucher: VoucherSummary,
    /// The mark, when somebody has looked at this one.
    pub mark: Option<Clarified>,
}

impl Row {
    /// Has this voucher been looked at?
    pub fn is_marked(&self) -> bool {
        self.mark.is_some()
    }

    /// The clearing day the mark carries, if the mark carries one.
    pub fn cleared_on(&self) -> Option<&str> {
        self.mark
            .as_ref()
            .and_then(|mark| mark.cleared_on.as_deref())
    }
}

/// The worksheet for one period: the rows the filter asks for, and the two counts for the
/// whole period beside them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sheet {
    pub rows: Vec<Row>,
    /// Vouchers in the period somebody has looked at.
    pub marked: usize,
    /// Vouchers in the period nobody has looked at yet.
    pub unmarked: usize,
}

impl Sheet {
    /// How many money vouchers the period holds.
    pub fn total(&self) -> usize {
        self.marked + self.unmarked
    }

    /// Is every voucher in the period marked? An empty period is not complete: there is
    /// nothing to have looked at, and saying "done" about an empty month is a lie.
    pub fn is_complete(&self) -> bool {
        self.total() > 0 && self.unmarked == 0
    }
}

/// Mark a voucher as looked at.
///
/// `cleared_on` is the day the paper agreed -- optional, and blank means "no day". `note` is
/// whatever the person wants to leave behind, and blank is fine. Marking a voucher that is
/// already marked replaces the mark: a second look is a new answer, and the edit log keeps the
/// line that says it happened.
pub fn mark(
    conn: &Connection,
    company_id: i64,
    voucher_id: i64,
    cleared_on: Option<&str>,
    note: &str,
) -> Result<Clarified> {
    let found: Option<(i64, Option<String>, String)> = conn
        .query_row(
            "SELECT company_id, cancelled_at, number FROM voucher WHERE id = ?1",
            [voucher_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((owner, cancelled_at, number)) = found else {
        return Err(BookselfError::not_found(format!(
            "no voucher with id {voucher_id}"
        )));
    };
    if owner != company_id {
        return Err(BookselfError::validation(
            "that voucher belongs to another company",
        ));
    }
    if cancelled_at.is_some() {
        return Err(BookselfError::validation(
            "a cancelled voucher is out of the books: there is nothing left to clarify",
        ));
    }

    let cleared_on = match cleared_on.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => Some(dates::validate(text)?),
        None => None,
    };
    let note = note.trim();
    let marked_at = db::now_iso();

    conn.execute(
        "INSERT INTO voucher_clarification (voucher_id, cleared_on, note, marked_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(voucher_id) DO UPDATE SET
             cleared_on = excluded.cleared_on,
             note       = excluded.note,
             marked_at  = excluded.marked_at",
        params![voucher_id, cleared_on.as_deref(), note, &marked_at],
    )?;

    let mut detail = String::from("clarified");
    if let Some(day) = &cleared_on {
        detail.push_str(&format!("; cleared on {day}"));
    }
    if !note.is_empty() {
        detail.push_str(&format!("; {note}"));
    }
    editlog::record(
        conn,
        company_id,
        Kind::Voucher,
        Action::Altered,
        &number,
        &detail,
    )?;

    Ok(Clarified {
        voucher_id,
        cleared_on,
        note: note.to_string(),
        marked_at,
    })
}

/// Take the mark off a voucher. Returns whether there was one to take off.
pub fn unmark(conn: &Connection, company_id: i64, voucher_id: i64) -> Result<bool> {
    let changed = conn.execute(
        "DELETE FROM voucher_clarification
         WHERE voucher_id IN (SELECT id FROM voucher WHERE id = ?1 AND company_id = ?2)",
        params![voucher_id, company_id],
    )?;
    if changed == 0 {
        return Ok(false);
    }
    let number: Option<String> = conn
        .query_row(
            "SELECT number FROM voucher WHERE id = ?1",
            [voucher_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(number) = number {
        editlog::record(
            conn,
            company_id,
            Kind::Voucher,
            Action::Altered,
            &number,
            "the clarification mark was taken off",
        )?;
    }
    Ok(true)
}

/// The mark on one voucher, if it has one.
pub fn of(conn: &Connection, company_id: i64, voucher_id: i64) -> Result<Option<Clarified>> {
    conn.query_row(
        "SELECT c.voucher_id, c.cleared_on, c.note, c.marked_at
         FROM voucher_clarification c
         JOIN voucher v ON v.id = c.voucher_id
         WHERE c.voucher_id = ?1 AND v.company_id = ?2",
        params![voucher_id, company_id],
        |row| {
            Ok(Clarified {
                voucher_id: row.get(0)?,
                cleared_on: row.get(1)?,
                note: row.get(2)?,
                marked_at: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

/// Every mark in a period, keyed by voucher, read in one query.
fn marks(
    conn: &Connection,
    company_id: i64,
    from: &str,
    to: &str,
) -> Result<HashMap<i64, Clarified>> {
    let mut stmt = conn.prepare(
        "SELECT c.voucher_id, c.cleared_on, c.note, c.marked_at
         FROM voucher_clarification c
         JOIN voucher v ON v.id = c.voucher_id
         WHERE v.company_id = ?1 AND v.date BETWEEN ?2 AND ?3
           AND v.cancelled_at IS NULL",
    )?;
    let rows = stmt.query_map(params![company_id, from, to], |row| {
        Ok(Clarified {
            voucher_id: row.get(0)?,
            cleared_on: row.get(1)?,
            note: row.get(2)?,
            marked_at: row.get(3)?,
        })
    })?;
    let mut marks = HashMap::new();
    for mark in rows {
        let mark = mark?;
        marks.insert(mark.voucher_id, mark);
    }
    Ok(marks)
}

/// The worksheet for one period.
///
/// Only the money vouchers are on it: an order or a delivery challan posts nothing, so there
/// is no figure for it to agree with. Cancelled vouchers are not on it either -- they are out
/// of the books, and a mark that was made before one was cancelled stops counting.
///
/// `from` and `to` are validated the way every other screen validates a date: a blank start
/// is today, and a date that is not a date is refused rather than guessed at.
pub fn sheet(
    conn: &Connection,
    company_id: i64,
    from: &str,
    to: &str,
    filter: Filter,
) -> Result<Sheet> {
    let from = dates::validate(from)?;
    let to = dates::validate(to)?;
    let summaries = voucher::summaries(
        conn,
        company_id,
        &VoucherFilter {
            kind: None,
            date_from: Some(from.as_str()),
            date_to: Some(to.as_str()),
            limit: None,
            include_cancelled: false,
        },
    )?;
    let by_voucher = marks(conn, company_id, &from, &to)?;

    let mut sheet = Sheet::default();
    for summary in summaries {
        if !summary.voucher_type.posts_ledger() {
            continue;
        }
        let mark = by_voucher.get(&summary.id).cloned();
        if mark.is_some() {
            sheet.marked += 1;
        } else {
            sheet.unmarked += 1;
        }
        if filter.keeps(mark.is_some()) {
            sheet.rows.push(Row {
                voucher: summary,
                mark,
            });
        }
    }
    Ok(sheet)
}

#[cfg(test)]
// A figure such as 1_00_000 is written in lakhs here, the way the shop says it, so the
// grouping is 2-2-3 and not what clippy's three-at-a-time rule expects.
#[allow(clippy::inconsistent_digit_grouping)]
mod tests {
    use super::*;
    use crate::models::{Company, VoucherType};
    use crate::voucher::{self, SaleInput, TransferInput};
    use crate::{company, db, CompanyOptions};
    use std::path::Path;

    /// A file with one company, one sale and one receipt: two money vouchers, which is the
    /// smallest worksheet that can show a marked side and an unmarked one.
    fn books() -> (Connection, Company, Vec<i64>) {
        let conn = db::init(Path::new(":memory:")).expect("db");
        let company = company::create(
            &conn,
            "Clarify Traders",
            &CompanyOptions {
                state_code: Some("08".to_string()),
                fiscal_year_start: Some("2026-04-01".to_string()),
                gstin: None,
            },
        )
        .expect("company");

        let sale = voucher::sale(
            &conn,
            &company,
            &SaleInput {
                party: "Ram Traders",
                taxable: 1_00_000,
                gst_rate_bp: 1800,
                date: Some("2026-05-04"),
                narration: "goods",
                ..SaleInput::default()
            },
        )
        .expect("sale");
        let receipt = voucher::receipt(
            &conn,
            &company,
            &TransferInput {
                from: "Cash",
                to: "Ram Traders",
                amount: 1_18_000,
                date: Some("2026-05-06"),
                narration: "on account",
                number: None,
            },
        )
        .expect("receipt");
        let ids = vec![sale.voucher.id, receipt.voucher.id];
        (conn, company, ids)
    }

    #[test]
    fn a_mark_says_what_was_looked_at_and_when_it_cleared() {
        let (conn, company, ids) = books();
        let mark = mark(
            &conn,
            company.id,
            ids[1],
            Some("2026-05-08"),
            " cheque 4471 ",
        )
        .expect("mark");
        assert_eq!(mark.cleared_on.as_deref(), Some("2026-05-08"));
        assert_eq!(mark.note, "cheque 4471", "the note is trimmed");
        assert!(mark.is_cleared());
        assert!(!mark.marked_at.is_empty());

        let read = of(&conn, company.id, ids[1])
            .expect("read")
            .expect("a mark");
        assert_eq!(read, mark, "what was written is what comes back");
        assert!(of(&conn, company.id, ids[0]).expect("read").is_none());
    }

    #[test]
    fn a_second_look_replaces_the_mark_and_leaves_one_row() {
        let (conn, company, ids) = books();
        mark(&conn, company.id, ids[1], Some("2026-05-08"), "cheque 4471").expect("first");
        let again = mark(&conn, company.id, ids[1], None, "checked again").expect("second");

        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM voucher_clarification", [], |row| {
                row.get(0)
            })
            .expect("count");
        assert_eq!(rows, 1, "one mark per voucher, however often it is set");
        assert_eq!(again.note, "checked again");
        assert_eq!(again.cleared_on, None, "the day is replaced too, not kept");
        assert!(!again.is_cleared());
    }

    #[test]
    fn a_mark_never_changes_a_figure() {
        let (conn, company, ids) = books();
        let before: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(amount), 0) FROM voucher_entry",
                [],
                |row| row.get(0),
            )
            .expect("sum");
        mark(&conn, company.id, ids[0], None, "checked").expect("mark");
        mark(&conn, company.id, ids[1], Some("2026-05-08"), "").expect("mark");
        let after: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(amount), 0) FROM voucher_entry",
                [],
                |row| row.get(0),
            )
            .expect("sum");
        assert_eq!(
            before, after,
            "a mark is about the paper, not about the money"
        );
    }

    #[test]
    fn a_cancelled_voucher_is_out_of_the_books_and_cannot_be_marked() {
        let (conn, company, ids) = books();
        voucher::cancel(&conn, ids[1], "entered twice").expect("cancel");
        let refused = mark(&conn, company.id, ids[1], None, "too late");
        assert!(
            refused.is_err(),
            "a cancelled voucher has nothing left to check"
        );

        // A mark made before the cancellation stops counting.
        mark(&conn, company.id, ids[0], None, "checked").expect("mark");
        let sheet =
            sheet(&conn, company.id, "2026-04-01", "2027-03-31", Filter::All).expect("sheet");
        assert_eq!(
            sheet.total(),
            1,
            "the cancelled receipt is not on the sheet"
        );
        assert_eq!(sheet.marked, 1);
    }

    #[test]
    fn the_counts_are_for_the_period_and_the_filter_only_picks_the_rows() {
        let (conn, company, ids) = books();
        mark(&conn, company.id, ids[0], None, "checked").expect("mark");

        let all = sheet(&conn, company.id, "2026-04-01", "2027-03-31", Filter::All).expect("all");
        assert_eq!((all.marked, all.unmarked), (1, 1));
        assert_eq!(all.total(), 2);
        assert!(!all.is_complete());

        let marked = sheet(
            &conn,
            company.id,
            "2026-04-01",
            "2027-03-31",
            Filter::Marked,
        )
        .expect("marked");
        assert_eq!(marked.rows.len(), 1);
        assert_eq!(marked.rows[0].voucher.id, ids[0]);
        assert!(marked.rows[0].is_marked());
        assert_eq!(
            (marked.marked, marked.unmarked),
            (1, 1),
            "the counts stay the period's own"
        );

        let unmarked = sheet(
            &conn,
            company.id,
            "2026-04-01",
            "2027-03-31",
            Filter::Unmarked,
        )
        .expect("unmarked");
        assert_eq!(unmarked.rows.len(), 1);
        assert_eq!(unmarked.rows[0].voucher.id, ids[1]);
        assert!(!unmarked.rows[0].is_marked());
    }

    #[test]
    fn taking_the_mark_off_puts_the_voucher_back_on_the_working_list() {
        let (conn, company, ids) = books();
        mark(&conn, company.id, ids[0], None, "checked").expect("mark");
        assert!(unmark(&conn, company.id, ids[0]).expect("unmark"));
        let sheet =
            sheet(&conn, company.id, "2026-04-01", "2027-03-31", Filter::All).expect("sheet");
        assert_eq!((sheet.marked, sheet.unmarked), (0, 2));
        assert!(
            !unmark(&conn, company.id, ids[0]).expect("second"),
            "nothing left to remove"
        );
    }

    #[test]
    fn a_period_with_every_voucher_marked_is_complete() {
        let (conn, company, ids) = books();
        for id in ids {
            mark(&conn, company.id, id, None, "").expect("mark");
        }
        // Not called `sheet`: a local with that name would shadow the function the next
        // line has to call.
        let complete =
            sheet(&conn, company.id, "2026-04-01", "2027-03-31", Filter::All).expect("sheet");
        assert!(complete.is_complete());

        let empty =
            sheet(&conn, company.id, "2020-04-01", "2020-04-30", Filter::All).expect("sheet");
        assert_eq!(empty.total(), 0);
        assert!(
            !empty.is_complete(),
            "an empty month is not a month that is done"
        );
    }

    #[test]
    fn a_day_that_is_not_a_day_and_a_voucher_that_is_not_ours_are_both_refused() {
        let (conn, company, ids) = books();
        assert!(mark(&conn, company.id, ids[0], Some("31-12-2026"), "").is_err());
        assert!(mark(&conn, company.id + 999, ids[0], None, "").is_err());
        assert!(mark(&conn, company.id, 9_999, None, "").is_err());
        assert!(sheet(&conn, company.id, "not-a-date", "2027-03-31", Filter::All).is_err());
    }

    #[test]
    fn a_document_is_a_paper_and_never_reaches_the_worksheet() {
        let (conn, company, _) = books();
        // The kinds that post no legs are the three documents; the worksheet holds the rest.
        assert!(!VoucherType::DeliveryChallan.posts_ledger());
        assert!(VoucherType::Sale.posts_ledger());
        let sheet =
            sheet(&conn, company.id, "2026-04-01", "2027-03-31", Filter::All).expect("sheet");
        assert!(sheet
            .rows
            .iter()
            .all(|row| row.voucher.voucher_type.posts_ledger()));
    }

    #[test]
    fn the_filter_reads_back_from_its_own_name() {
        for filter in Filter::ALL {
            assert_eq!(Filter::parse(filter.as_str()), Some(filter));
        }
        assert_eq!(Filter::parse("some day"), None);
    }
}
