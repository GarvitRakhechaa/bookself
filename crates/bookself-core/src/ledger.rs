//! Ledger master data: create, find, list.

use crate::db;
use crate::error::{BookselfError, Result};
use crate::models::{Group, Ledger};
use rusqlite::{params, Connection, OptionalExtension, Row};

const LEDGER_SELECT: &str = "
SELECT l.id, l.company_id, l.name, l.group_id, g.name AS group_name, g.nature,
       l.opening_balance, l.gstin, l.state_code, l.is_bank
FROM ledger l
JOIN account_group g ON g.id = l.group_id
";

fn map_ledger(row: &Row<'_>) -> rusqlite::Result<Ledger> {
    Ok(Ledger {
        id: row.get("id")?,
        company_id: row.get("company_id")?,
        name: row.get("name")?,
        group_id: row.get("group_id")?,
        group_name: row.get("group_name")?,
        nature: row.get("nature")?,
        opening_balance: row.get("opening_balance")?,
        gstin: row.get("gstin")?,
        state_code: row.get("state_code")?,
        is_bank: row.get::<_, i64>("is_bank")? != 0,
    })
}

/// Fields needed to create a ledger. `opening` is signed paise (positive = debit).
#[derive(Debug, Clone)]
pub struct NewLedger<'a> {
    pub name: &'a str,
    pub group: &'a str,
    pub opening: i64,
    pub gstin: Option<&'a str>,
    pub state_code: Option<&'a str>,
}

impl<'a> NewLedger<'a> {
    pub fn new(name: &'a str, group: &'a str) -> Self {
        Self {
            name,
            group,
            opening: 0,
            gstin: None,
            state_code: None,
        }
    }
}

pub fn create(conn: &Connection, company_id: i64, input: &NewLedger<'_>) -> Result<Ledger> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(BookselfError::validation("ledger name cannot be empty"));
    }
    if find(conn, company_id, name)?.is_some() {
        return Err(BookselfError::Duplicate(format!(
            "ledger {name:?} already exists in this company"
        )));
    }

    let (group_id, _nature) = crate::company::group_lookup(conn, company_id, input.group)?
        .ok_or_else(|| {
            let known = crate::chart::group_names().join(", ");
            BookselfError::not_found(format!(
                "group {:?} not found. Known groups: {known}",
                input.group
            ))
        })?;

    let is_bank = if input.group.trim().eq_ignore_ascii_case("Bank Accounts") {
        1
    } else {
        0
    };
    let gstin = clean(input.gstin);
    let state_code = clean(input.state_code);

    conn.execute(
        "INSERT INTO ledger
         (company_id, name, group_id, opening_balance, gstin, state_code, is_bank, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            company_id,
            name,
            group_id,
            input.opening,
            gstin,
            state_code,
            is_bank,
            db::now_iso()
        ],
    )?;
    get(conn, company_id, name)
}

fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Case-insensitive lookup that returns `None` when the ledger does not exist.
pub fn find(conn: &Connection, company_id: i64, name: &str) -> Result<Option<Ledger>> {
    let sql = format!("{LEDGER_SELECT} WHERE l.company_id = ?1 AND l.name = ?2 COLLATE NOCASE");
    let ledger = conn
        .query_row(&sql, params![company_id, name.trim()], map_ledger)
        .optional()?;
    Ok(ledger)
}

/// Like [`find`] but returns a helpful error when missing.
pub fn get(conn: &Connection, company_id: i64, name: &str) -> Result<Ledger> {
    find(conn, company_id, name)?.ok_or_else(|| {
        BookselfError::not_found(format!(
            "ledger {:?} not found — create it in the ledgers screen first",
            name.trim()
        ))
    })
}

pub fn get_by_id(conn: &Connection, ledger_id: i64) -> Result<Ledger> {
    let sql = format!("{LEDGER_SELECT} WHERE l.id = ?1");
    conn.query_row(&sql, [ledger_id], map_ledger)
        .optional()?
        .ok_or_else(|| BookselfError::not_found(format!("ledger #{ledger_id} not found")))
}

/// Return `(ledger, created)`, creating the ledger under `group` when absent.
/// Used so typing a new customer name in a sale does not dead-end the user.
pub fn ensure(
    conn: &Connection,
    company_id: i64,
    name: &str,
    group: &str,
    state_code: Option<&str>,
    gstin: Option<&str>,
) -> Result<(Ledger, bool)> {
    if let Some(existing) = find(conn, company_id, name)? {
        return Ok((existing, false));
    }
    let input = NewLedger {
        name,
        group,
        opening: 0,
        gstin,
        state_code,
    };
    Ok((create(conn, company_id, &input)?, true))
}

pub fn list(conn: &Connection, company_id: i64, group: Option<&str>) -> Result<Vec<Ledger>> {
    let mut sql = format!("{LEDGER_SELECT} WHERE l.company_id = ?1");
    if group.is_some() {
        sql.push_str(" AND g.name = ?2 COLLATE NOCASE");
    }
    sql.push_str(" ORDER BY g.id, l.name");

    let mut stmt = conn.prepare(&sql)?;
    let rows = match group {
        Some(group_name) => stmt.query_map(params![company_id, group_name.trim()], map_ledger)?,
        None => stmt.query_map(params![company_id], map_ledger)?,
    };
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn list_groups(conn: &Connection, company_id: i64) -> Result<Vec<Group>> {
    let mut stmt = conn.prepare(
        "SELECT g.id, g.name, g.nature, p.name AS parent
         FROM account_group g
         LEFT JOIN account_group p ON p.id = g.parent_id
         WHERE g.company_id = ?1
         ORDER BY g.id",
    )?;
    let rows = stmt.query_map([company_id], |row| {
        Ok(Group {
            id: row.get("id")?,
            name: row.get("name")?,
            nature: row.get("nature")?,
            parent: row.get("parent")?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}
