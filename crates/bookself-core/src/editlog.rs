//! The edit log: what changed, when, and by what.
//!
//! The books already keep one audit trail -- a cancelled voucher stays in the file with its
//! reason -- but nothing says *who renamed a ledger, or moved it to another group, or retired
//! an item that the shelf was still counting*. That is the question a shop asks when two people
//! use one file, and the question an auditor asks when a figure nobody can explain turns up.
//!
//! So every write the engine is willing to make leaves one line here: the kind of thing, what
//! was done to it, the name a person knows it by, and a short note of what actually changed. The
//! line is written **by the write it describes**, after the write has succeeded, so nothing can
//! be logged that was refused -- a refused rename leaves no trace because nothing happened.
//!
//! This is not a financial report: it explains the books, it is not part of them.

use crate::dates;
use crate::db;
use crate::error::Result;
use rusqlite::{params, Connection};

/// How many lines the log shows when the caller does not say.
pub const DEFAULT_LIMIT: usize = 200;

/// What kind of thing changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ledger,
    Item,
    Voucher,
    /// Anything else worth a line: a company's own details, a setting that changes the books.
    Company,
}

impl Kind {
    /// Stable identifier, as stored and as the screen shows it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ledger => "ledger",
            Self::Item => "item",
            Self::Voucher => "voucher",
            Self::Company => "company",
        }
    }

    /// Read one back. `None` for a kind this build does not know.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "ledger" => Some(Self::Ledger),
            "item" => Some(Self::Item),
            "voucher" => Some(Self::Voucher),
            "company" => Some(Self::Company),
            _ => None,
        }
    }
}

/// What was done to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Brought into being: a ledger, an item, a voucher that posted.
    Created,
    /// Changed in place: a rename, a new group, a corrected opening balance.
    Altered,
    /// Taken out of the file.
    Deleted,
    /// Voided: the voucher stays, its money stops counting.
    Cancelled,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Altered => "altered",
            Self::Deleted => "deleted",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "created" => Some(Self::Created),
            "altered" => Some(Self::Altered),
            "deleted" => Some(Self::Deleted),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    /// When it happened: an ISO timestamp, UTC.
    pub at: String,
    /// The business day it happened on, which is what a window is asked in.
    pub day: String,
    pub kind: Kind,
    pub action: Action,
    /// The name a person knows it by: the ledger's, the item's, the voucher's number.
    pub label: String,
    /// What actually changed, in the words the engine can stand behind.
    pub detail: String,
    /// Who did it: the name signed in when the write happened, or empty when nobody was. A
    /// blank is the truth about a file from before the file knew who was typing.
    pub user: String,
}

/// Write one line. The engine calls this from inside the write it describes, after that write
/// has succeeded, so a refused change never leaves a trace.
pub fn record(
    conn: &Connection,
    company_id: i64,
    kind: Kind,
    action: Action,
    label: &str,
    detail: &str,
) -> Result<()> {
    // Who is at the keyboard is a fact about the file, not a parameter threaded through every
    // write in the engine: the sign-in left the name in `app_meta`, and the line reads it there.
    let user = crate::users::current_name(conn)?;
    conn.execute(
        "INSERT INTO edit_log (company_id, at, day, kind, action, label, detail, user_name)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            company_id,
            db::now_iso(),
            dates::today(),
            kind.as_str(),
            action.as_str(),
            label.trim(),
            detail.trim(),
            user
        ],
    )?;
    Ok(())
}

/// The log for one company, newest first, over a window of business days.
///
/// A `from` or a `to` that is blank or absent is an open end, exactly like every other report's
/// window. `limit` of zero means [`DEFAULT_LIMIT`].
pub fn list(
    conn: &Connection,
    company_id: i64,
    from: Option<&str>,
    to: Option<&str>,
    limit: usize,
) -> Result<Vec<Entry>> {
    let from = open_end(from)?;
    let to = open_end(to)?;
    let limit = if limit == 0 { DEFAULT_LIMIT } else { limit } as i64;

    let mut stmt = conn.prepare(
        "SELECT id, at, day, kind, action, label, detail, user_name
         FROM edit_log
         WHERE company_id = ?1
           AND (?2 IS NULL OR day >= ?2)
           AND (?3 IS NULL OR day <= ?3)
         ORDER BY at DESC, id DESC
         LIMIT ?4",
    )?;
    let rows = stmt.query_map(params![company_id, from, to, limit], |row| {
        let kind: String = row.get(3)?;
        let action: String = row.get(4)?;
        Ok(Entry {
            id: row.get(0)?,
            at: row.get(1)?,
            day: row.get(2)?,
            // A kind or an action this build does not know is shown rather than dropped: the
            // line is a fact, and losing it would be worse than naming it plainly.
            kind: Kind::parse(&kind).unwrap_or(Kind::Company),
            action: Action::parse(&action).unwrap_or(Action::Altered),
            label: row.get(5)?,
            detail: row.get(6)?,
            user: row.get(7)?,
        })
    })?;
    let mut entries = Vec::new();
    for row in rows {
        entries.push(row?);
    }
    Ok(entries)
}

/// How many lines the log holds for a company -- the number a screen puts on the tab.
pub fn count(conn: &Connection, company_id: i64) -> Result<i64> {
    let count = conn.query_row(
        "SELECT COUNT(*) FROM edit_log WHERE company_id = ?1",
        [company_id],
        |row| row.get(0),
    )?;
    Ok(count)
}

/// A blank or absent date is an open end, and a real one is validated like every other date.
fn open_end(value: Option<&str>) -> Result<Option<String>> {
    match value.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => Ok(Some(dates::validate(text)?)),
        None => Ok(None),
    }
}
