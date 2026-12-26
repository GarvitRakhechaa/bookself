//! Companies and the chart of accounts created with them.

use crate::chart::{DEFAULT_LEDGERS, STANDARD_GROUPS};
use crate::dates;
use crate::db;
use crate::error::{BookselfError, Result};
use crate::models::Company;
use crate::CompanyOptions;
use rusqlite::{params, Connection, OptionalExtension, Row};

fn map_company(row: &Row<'_>) -> rusqlite::Result<Company> {
    Ok(Company {
        id: row.get("id")?,
        name: row.get("name")?,
        fiscal_year_start: row.get("fiscal_year_start")?,
        base_currency: row.get("base_currency")?,
        gstin: row.get("gstin")?,
        state_code: row.get("state_code")?,
    })
}

/// Create a company with a ready-to-use chart of accounts.
pub fn create(conn: &Connection, name: &str, options: &CompanyOptions) -> Result<Company> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err(BookselfError::validation("company name cannot be empty"));
    }

    let exists: Option<i64> = conn
        .query_row("SELECT id FROM company WHERE name = ?1", [clean], |row| {
            row.get(0)
        })
        .optional()?;
    if exists.is_some() {
        return Err(BookselfError::Duplicate(format!(
            "a company named {clean:?} already exists"
        )));
    }

    let fiscal_year_start = match options.fiscal_year_start.as_deref() {
        Some(value) => dates::validate(value)?,
        None => dates::fiscal_year_start_for(&dates::today())?,
    };

    if let Some(gstin) = options.gstin.as_deref() {
        let gstin = gstin.trim();
        if !gstin.is_empty() && gstin.len() != 15 {
            return Err(BookselfError::validation(
                "GSTIN must be 15 characters (e.g. 08ABCDE1234F1Z5)",
            ));
        }
    }
    if let Some(state) = options.state_code.as_deref() {
        let state = state.trim();
        if !state.is_empty() && (state.len() != 2 || !state.chars().all(|c| c.is_ascii_digit())) {
            return Err(BookselfError::validation(
                "state code must be a 2-digit GST state code, e.g. 08 for Rajasthan",
            ));
        }
    }

    let gstin = options
        .gstin
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_uppercase());
    let state_code = options
        .state_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    conn.execute(
        "INSERT INTO company (name, fiscal_year_start, gstin, state_code, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![clean, fiscal_year_start, gstin, state_code, db::now_iso()],
    )?;
    let company_id = conn.last_insert_rowid();

    seed_chart_of_accounts(conn, company_id)?;
    get_by_id(conn, company_id)
}

/// Insert the standard group tree and default ledgers for a company.
pub fn seed_chart_of_accounts(conn: &Connection, company_id: i64) -> Result<()> {
    let mut group_ids: std::collections::HashMap<&str, i64> = std::collections::HashMap::new();

    for (name, parent, nature) in STANDARD_GROUPS {
        let parent_id = parent.and_then(|p| group_ids.get(p).copied());
        conn.execute(
            "INSERT INTO account_group (company_id, name, parent_id, nature) VALUES (?1, ?2, ?3, ?4)",
            params![company_id, name, parent_id, nature.as_str()],
        )?;
        group_ids.insert(name, conn.last_insert_rowid());
    }

    let now = db::now_iso();
    for (ledger_name, group_name) in DEFAULT_LEDGERS {
        let group_id = group_ids
            .get(group_name)
            .copied()
            .ok_or_else(|| BookselfError::validation(format!("missing group {group_name}")))?;
        let is_bank = if *group_name == "Bank Accounts" { 1 } else { 0 };
        conn.execute(
            "INSERT INTO ledger (company_id, name, group_id, opening_balance, is_bank, created_at)
             VALUES (?1, ?2, ?3, 0, ?4, ?5)",
            params![company_id, ledger_name, group_id, is_bank, now],
        )?;
    }
    Ok(())
}

pub fn list(conn: &Connection) -> Result<Vec<Company>> {
    let mut stmt = conn.prepare("SELECT * FROM company ORDER BY name")?;
    let rows = stmt.query_map([], map_company)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn get_by_id(conn: &Connection, id: i64) -> Result<Company> {
    conn.query_row("SELECT * FROM company WHERE id = ?1", [id], map_company)
        .optional()?
        .ok_or_else(|| BookselfError::not_found(format!("company #{id} not found")))
}

/// Look up a company by numeric id or by (case-insensitive) name.
pub fn get(conn: &Connection, identifier: &str) -> Result<Company> {
    let trimmed = identifier.trim();
    if trimmed.is_empty() {
        return Err(BookselfError::validation("company name cannot be empty"));
    }
    if let Ok(id) = trimmed.parse::<i64>() {
        return get_by_id(conn, id);
    }
    conn.query_row(
        "SELECT * FROM company WHERE name = ?1 COLLATE NOCASE",
        [trimmed],
        map_company,
    )
    .optional()?
    .ok_or_else(|| {
        BookselfError::not_found(format!(
            "company {trimmed:?} not found — create one from the company screen"
        ))
    })
}

/// The one company in a single-company file, or an error if ambiguous.
pub fn get_single(conn: &Connection) -> Result<Company> {
    let companies = list(conn)?;
    match companies.len() {
        0 => Err(BookselfError::not_found(
            "no companies yet — create one to start keeping books",
        )),
        1 => Ok(companies.into_iter().next().expect("len == 1")),
        _ => {
            let names: Vec<&str> = companies.iter().map(|c| c.name.as_str()).collect();
            Err(BookselfError::validation(format!(
                "multiple companies exist ({}); pass a company id",
                names.join(", ")
            )))
        }
    }
}

/// `(start, end)` ISO dates of the company's financial year.
pub fn fiscal_year_range(company: &Company) -> Result<(String, String)> {
    let start = dates::validate(&company.fiscal_year_start)?;
    let next_start = dates::add_years(&start, 1)?;
    let end = dates::previous_day(&next_start)?;
    Ok((start, end))
}

/// Look up a group's `(id, nature)` inside a company.
pub fn group_lookup(
    conn: &Connection,
    company_id: i64,
    name: &str,
) -> Result<Option<(i64, String)>> {
    let row = conn
        .query_row(
            "SELECT id, nature FROM account_group WHERE company_id = ?1 AND name = ?2 COLLATE NOCASE",
            params![company_id, name.trim()],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    Ok(row)
}
