//! Masters out: the chart of accounts and its ledgers as a portable document.
//!
//! This is the half of "move a shop's books" that leaves the machine: a JSON file a
//! person can read, diff and hand to somebody else. It carries names, never database
//! ids -- an id means nothing on another install -- and no timestamp, so the same books
//! always produce the same bytes and two exports can be compared with `fc`.
//!
//! What it does **not** carry: vouchers. Masters are the vocabulary; the transactions
//! that use it are exported separately, and importing masters into a company that
//! already has vouchers has to be refused rather than guessed at.

use crate::error::{BookselfError, Result};
use crate::ledger;
use crate::models::Company;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// What the file says it is, so a voucher export is never mistaken for a masters file.
pub const FORMAT: &str = "bookself.masters";

/// Bumped when the shape changes in a way an older reader cannot survive.
pub const VERSION: u32 = 1;

/// The company the masters belong to: everything that decides how a voucher is read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MastersCompany {
    pub name: String,
    /// `None` when the shop has not registered, which is a legal state in India below
    /// the threshold and must survive a round trip.
    pub gstin: Option<String>,
    pub state_code: Option<String>,
    pub fiscal_year_start: String,
    pub base_currency: String,
}

/// One account group: its name, the group it hangs under, and its nature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MastersGroup {
    pub name: String,
    /// `None` for a group at the top of the tree.
    pub parent: Option<String>,
    /// `asset`, `liability`, `equity`, `income` or `expense` -- the field that decides
    /// which side of the balance sheet a ledger lands on.
    pub nature: String,
}

/// One ledger: where it sits and what it started with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MastersLedger {
    pub name: String,
    pub group: String,
    /// Signed paise; positive means a debit balance. Integers, so nothing is lost to a
    /// float the way rupees-and-paise in a spreadsheet would lose it.
    pub opening_balance: i64,
    pub gstin: Option<String>,
    pub state_code: Option<String>,
}

/// A company's vocabulary: who it is, which groups it has, which ledgers sit in them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Masters {
    pub format: String,
    pub version: u32,
    pub company: MastersCompany,
    /// In the order the chart was seeded, so the file reads like the chart of accounts.
    pub groups: Vec<MastersGroup>,
    /// Sorted by name, case-insensitively: the same books always produce the same bytes.
    pub ledgers: Vec<MastersLedger>,
}

impl Masters {
    /// Read a company's masters out of the books.
    pub fn read(conn: &Connection, company: &Company) -> Result<Masters> {
        let groups = ledger::list_groups(conn, company.id)?
            .into_iter()
            .map(|group| MastersGroup {
                name: group.name,
                parent: group.parent,
                nature: group.nature,
            })
            .collect();

        let mut ledgers: Vec<MastersLedger> = ledger::list(conn, company.id, None)?
            .into_iter()
            .map(|entry| MastersLedger {
                name: entry.name,
                group: entry.group_name,
                opening_balance: entry.opening_balance,
                gstin: entry.gstin,
                state_code: entry.state_code,
            })
            .collect();
        ledgers.sort_by_key(|entry| entry.name.to_lowercase());

        Ok(Masters {
            format: FORMAT.to_string(),
            version: VERSION,
            company: MastersCompany {
                name: company.name.clone(),
                gstin: company.gstin.clone(),
                state_code: company.state_code.clone(),
                fiscal_year_start: company.fiscal_year_start.clone(),
                base_currency: company.base_currency.clone(),
            },
            groups,
            ledgers,
        })
    }

    /// The document as pretty JSON, so a person can read it and a diff stays small.
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|error| BookselfError::json(error.to_string()))
    }

    /// Read a document back, refusing anything that is not a masters file of a version
    /// this build understands.
    ///
    /// The checks live here rather than at the call site so that the importer cannot
    /// forget them: a file with the wrong `format` is a voucher export or a spreadsheet,
    /// and a newer `version` may mean fields this build would silently drop.
    pub fn from_json(text: &str) -> Result<Masters> {
        let masters: Masters =
            serde_json::from_str(text).map_err(|error| BookselfError::json(error.to_string()))?;
        if masters.format != FORMAT {
            return Err(BookselfError::validation(format!(
                "not a masters file: {}",
                masters.format
            )));
        }
        if masters.version != VERSION {
            return Err(BookselfError::validation(format!(
                "masters version {} is not version {}",
                masters.version, VERSION
            )));
        }
        for group in &masters.groups {
            if group.name.trim().is_empty() {
                return Err(BookselfError::validation("a group with no name"));
            }
        }
        for entry in &masters.ledgers {
            if entry.name.trim().is_empty() {
                return Err(BookselfError::validation("a ledger with no name"));
            }
            if entry.group.trim().is_empty() {
                return Err(BookselfError::validation(format!(
                    "ledger {} has no group",
                    entry.name
                )));
            }
        }
        Ok(masters)
    }

    /// The file name the export folder uses: `masters-2026-12-27.json`.
    pub fn file_name(&self, date: &str, extension: &str) -> String {
        format!("masters-{}.{}", date.trim(), extension)
    }
}
