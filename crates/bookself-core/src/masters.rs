//! Masters out: the chart of accounts and its ledgers as a portable document.
//!
//! This is the half of "move a shop's books" that leaves the machine: a JSON file a
//! person can read, diff and hand to somebody else. It carries names, never database
//! ids -- an id means nothing on another install -- and no timestamp, so the same books
//! always produce the same bytes and two exports can be compared with `fc`.
//!
//! It carries the whole vocabulary, including the **stock master**: a bill's lines name
//! items, so an item that does not travel is an item the other install has never heard of.
//! (An older file written before items came along has no `items` key and still reads -- it
//! simply brings fewer masters.)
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

/// One item from the stock master: what the shop counts, and what it started with.
///
/// Quantities are **milli-units** (`2.5 kg` is `2500`) and rates are **paise per whole
/// unit** -- the same integers the rest of the app counts in, so nothing is lost to a float.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MastersItem {
    pub name: String,
    /// `pcs`, `kg`, `box` -- free text, because every shop names its own units.
    pub unit: String,
    /// 4, 6 or 8 digits, or nothing.
    pub hsn: Option<String>,
    /// Basis points: 1800 = 18%.
    pub gst_rate_bp: i64,
    /// Milli-units the shop started with.
    pub opening_qty: i64,
    /// Paise per whole unit.
    pub opening_rate: i64,
    /// Milli-units the shop wants to be told at; zero means no level was set. Defaulted, so a
    /// masters file written before the level travelled still reads and simply has none.
    #[serde(default)]
    pub reorder_qty: i64,
    /// A retired item keeps its history but stops being offered in the picker.
    pub is_active: bool,
}

/// A company's vocabulary: who it is, which groups it has, which ledgers and items it keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Masters {
    pub format: String,
    pub version: u32,
    pub company: MastersCompany,
    /// In the order the chart was seeded, so the file reads like the chart of accounts.
    pub groups: Vec<MastersGroup>,
    /// Sorted by name, case-insensitively: the same books always produce the same bytes.
    pub ledgers: Vec<MastersLedger>,
    /// The stock master, sorted the same way. Defaulted, so a masters file written before
    /// items travelled -- an `0.9.0` export, say -- still reads, and brings fewer masters.
    #[serde(default)]
    pub items: Vec<MastersItem>,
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

        let mut items: Vec<MastersItem> = crate::items::list(conn, company.id, false)?
            .into_iter()
            .map(|item| MastersItem {
                name: item.name,
                unit: item.unit,
                hsn: item.hsn,
                gst_rate_bp: item.gst_rate_bp,
                opening_qty: item.opening_qty,
                opening_rate: item.opening_rate,
                reorder_qty: item.reorder_qty,
                is_active: item.is_active,
            })
            .collect();
        items.sort_by_key(|item| item.name.to_lowercase());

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
            items,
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
        for item in &masters.items {
            if item.name.trim().is_empty() {
                return Err(BookselfError::validation("an item with no name"));
            }
            if item.unit.trim().is_empty() {
                return Err(BookselfError::validation(format!(
                    "item {} has no unit",
                    item.name
                )));
            }
            if item.opening_qty < 0 {
                return Err(BookselfError::validation(format!(
                    "item {} opens with a negative quantity",
                    item.name
                )));
            }
            if item.reorder_qty < 0 {
                return Err(BookselfError::validation(format!(
                    "item {} has a negative reorder level",
                    item.name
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

/// What an import did, so the screen can say something true about it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportOutcome {
    /// Groups in the file that were checked against this build's chart.
    pub groups_checked: usize,
    /// Ledgers that were not here before.
    pub ledgers_added: usize,
    /// Ledgers that were already here, identical to the file.
    pub ledgers_unchanged: usize,
    /// Items from the stock master that were not here before.
    pub items_added: usize,
    /// Items that were already here, identical to the file.
    pub items_unchanged: usize,
}

/// Bring a document into a company's books.
///
/// The rules are the engine's own, checked here rather than in the window, and they are
/// deliberately strict: an import that has to guess is an import that quietly moves a
/// ledger to the wrong side of the balance sheet.
///
/// * **Empty books only.** The company must have no vouchers. Masters are the
///   vocabulary a voucher is read against, so rewriting the vocabulary under existing
///   vouchers would change what those vouchers mean.
/// * **The same shop.** Company name, financial year start and state code must match,
///   and the GSTIN too when both sides have one.
/// * **The chart comes from the build, not from the file.** A group this build does not
///   have is refused, and a group whose nature or parent disagrees with the chart is
///   refused -- a hand-edited file cannot turn Duties & Taxes into an asset.
/// * **No surprises in the ledgers.** A ledger that is already here with different
///   numbers is refused rather than overwritten; a ledger that is already here and
///   identical is counted and left alone, so running the import twice is harmless.
/// * **All or nothing.** Everything happens in one transaction; a refusal half way
///   through leaves the books exactly as they were.
pub fn import(conn: &Connection, company: &Company, document: &Masters) -> Result<ImportOutcome> {
    if document.format != FORMAT {
        return Err(BookselfError::validation(format!(
            "not a masters file: {}",
            document.format
        )));
    }
    if document.version != VERSION {
        return Err(BookselfError::validation(format!(
            "masters version {} is not version {}",
            document.version, VERSION
        )));
    }

    // Cancelled vouchers count too: their entries are still in the database, and they
    // still point at ledger ids, so the books are not empty even when nothing is live.
    let posted = crate::voucher::count(conn, company.id)?
        + crate::voucher::count_cancelled(conn, company.id)?;
    if posted > 0 {
        return Err(BookselfError::validation(format!(
            "this company already has {posted} voucher(s); masters can only be imported into empty books"
        )));
    }

    same_shop(company, &document.company)?;

    // The chart this build has, by name, so a file cannot invent a group.
    let here = ledger::list_groups(conn, company.id)?;
    let mut known: std::collections::HashMap<String, &crate::models::Group> =
        std::collections::HashMap::new();
    for group in &here {
        known.insert(group.name.trim().to_lowercase(), group);
    }

    for group in &document.groups {
        let wanted = group.name.trim().to_lowercase();
        let Some(existing) = known.get(&wanted) else {
            return Err(BookselfError::validation(format!(
                "group {:?} is not in this build's chart of accounts",
                group.name
            )));
        };
        if !existing.nature.eq_ignore_ascii_case(group.nature.trim()) {
            return Err(BookselfError::validation(format!(
                "group {:?} is {} here but {} in the file",
                group.name, existing.nature, group.nature
            )));
        }
        let file_parent = group
            .parent
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty());
        let our_parent = existing
            .parent
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty());
        let same = match (file_parent, our_parent) {
            (None, None) => true,
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        };
        if !same {
            return Err(BookselfError::validation(format!(
                "group {:?} hangs under a different group in this build",
                group.name
            )));
        }
    }

    // Ledgers already in the books, by name.
    let existing: Vec<crate::models::Ledger> = ledger::list(conn, company.id, None)?;
    let mut by_name: std::collections::HashMap<String, &crate::models::Ledger> =
        std::collections::HashMap::new();
    for entry in &existing {
        by_name.insert(entry.name.trim().to_lowercase(), entry);
    }

    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut outcome = ImportOutcome {
        groups_checked: document.groups.len(),
        ..Default::default()
    };

    let tx = conn.unchecked_transaction()?;
    for entry in &document.ledgers {
        let name = entry.name.trim();
        if name.is_empty() {
            return Err(BookselfError::validation("a ledger with no name"));
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(BookselfError::Duplicate(format!(
                "{name:?} appears twice in the file"
            )));
        }
        let group = entry.group.trim();
        if !known.contains_key(&group.to_lowercase()) {
            return Err(BookselfError::validation(format!(
                "ledger {name:?} sits in group {group:?}, which this build does not have"
            )));
        }

        match by_name.get(&name.to_lowercase()) {
            Some(already) => {
                if !already.group_name.eq_ignore_ascii_case(group)
                    || already.opening_balance != entry.opening_balance
                    || already.gstin.as_deref() != tidy(entry.gstin.as_deref())
                    || already.state_code.as_deref() != tidy(entry.state_code.as_deref())
                {
                    return Err(BookselfError::validation(format!(
                        "ledger {name:?} is already here with different details; \
                         clear it or import into a new company"
                    )));
                }
                outcome.ledgers_unchanged += 1;
            }
            None => {
                ledger::create(
                    &tx,
                    company.id,
                    &ledger::NewLedger {
                        name,
                        group,
                        opening: entry.opening_balance,
                        gstin: tidy(entry.gstin.as_deref()),
                        state_code: tidy(entry.state_code.as_deref()),
                    },
                )?;
                outcome.ledgers_added += 1;
            }
        }
    }
    // The stock master, on the same terms as the ledgers: a file cannot invent a rate this
    // build does not charge, an item that is already here with different figures is refused
    // rather than overwritten, and an identical one is counted and left alone -- so running
    // the same import twice is harmless.
    let mut seen_items: std::collections::HashSet<String> = std::collections::HashSet::new();
    for entry in &document.items {
        let name = entry.name.trim();
        if name.is_empty() {
            return Err(BookselfError::validation("an item with no name"));
        }
        if !seen_items.insert(name.to_lowercase()) {
            return Err(BookselfError::Duplicate(format!(
                "{name:?} appears twice in the item list"
            )));
        }
        if entry.opening_qty < 0 {
            return Err(BookselfError::validation(format!(
                "item {name:?} opens with a negative quantity"
            )));
        }
        if entry.reorder_qty < 0 {
            return Err(BookselfError::validation(format!(
                "item {name:?} has a negative reorder level"
            )));
        }

        match crate::items::find(&tx, company.id, name)? {
            Some(already) => {
                if !already.unit.eq_ignore_ascii_case(entry.unit.trim())
                    || already.hsn.as_deref() != tidy(entry.hsn.as_deref())
                    || already.gst_rate_bp != entry.gst_rate_bp
                    || already.opening_qty != entry.opening_qty
                    || already.opening_rate != entry.opening_rate
                    || already.reorder_qty != entry.reorder_qty
                    || already.is_active != entry.is_active
                {
                    return Err(BookselfError::validation(format!(
                        "item {name:?} is already here with different details; \
                         clear it or import into a new company"
                    )));
                }
                outcome.items_unchanged += 1;
            }
            None => {
                let created = crate::items::create(
                    &tx,
                    company.id,
                    &crate::items::NewItem {
                        name,
                        unit: entry.unit.trim(),
                        hsn: tidy(entry.hsn.as_deref()),
                        gst_rate_bp: entry.gst_rate_bp,
                        opening_qty: entry.opening_qty,
                        opening_rate: entry.opening_rate,
                    },
                )?;
                // The level travels the same way it is set: on the item, after it exists.
                if entry.reorder_qty != 0 {
                    crate::items::set_reorder_level(&tx, created.id, entry.reorder_qty)?;
                }
                // A retired item travels retired: its history is in the books, and the picker
                // is where a shop expects it gone.
                if !entry.is_active {
                    crate::items::update(
                        &tx,
                        created.id,
                        &crate::items::ItemUpdate {
                            is_active: Some(false),
                            ..Default::default()
                        },
                    )?;
                }
                outcome.items_added += 1;
            }
        }
    }
    tx.commit()?;

    Ok(outcome)
}

/// A blank string in the file means "not given", which is what the column stores.
fn tidy(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

/// The file must be about this shop: a document moved into the wrong company would read
/// every future voucher against another state's rules.
///
/// Shared with [`crate::vouchers`], which carries the same company block and needs the same
/// four checks -- one place for the rule, so the two files cannot drift.
pub(crate) fn same_shop(company: &Company, file: &MastersCompany) -> Result<()> {
    if !company.name.trim().eq_ignore_ascii_case(file.name.trim()) {
        return Err(BookselfError::validation(format!(
            "this file is for {:?}, not {:?}",
            file.name, company.name
        )));
    }
    if company.fiscal_year_start.trim() != file.fiscal_year_start.trim() {
        return Err(BookselfError::validation(format!(
            "this file starts its year on {} but the books start on {}",
            file.fiscal_year_start, company.fiscal_year_start
        )));
    }
    if tidy(company.state_code.as_deref()) != tidy(file.state_code.as_deref()) {
        return Err(BookselfError::validation(
            "this file is for a different state code",
        ));
    }
    match (tidy(company.gstin.as_deref()), tidy(file.gstin.as_deref())) {
        (Some(here), Some(there)) if !here.eq_ignore_ascii_case(there) => Err(
            BookselfError::validation("this file is for a different GSTIN"),
        ),
        _ => Ok(()),
    }
}
