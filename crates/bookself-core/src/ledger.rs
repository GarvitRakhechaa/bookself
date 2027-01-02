//! Ledger master data: create, find, list.

use crate::db;
use crate::editlog;
use crate::error::{BookselfError, Result};
use crate::models::{Group, Ledger, Side};
use crate::money;
use rusqlite::{params, Connection, OptionalExtension, Row};

const LEDGER_SELECT: &str = "
SELECT l.id, l.company_id, l.name, l.group_id, g.name AS group_name, g.nature,
       l.opening_balance, l.gstin, l.state_code, l.is_bank, l.address, l.ship_to, l.pan,
       l.credit_limit, l.interest_rate, l.phone, l.email, l.bank_name,
       l.bank_account, l.bank_ifsc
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
        address: row.get("address")?,
        ship_to: row.get("ship_to")?,
        pan: row.get("pan")?,
        credit_limit: row.get("credit_limit")?,
        interest_rate: row.get("interest_rate")?,
        phone: row.get("phone")?,
        email: row.get("email")?,
        bank_name: row.get("bank_name")?,
        bank_account: row.get("bank_account")?,
        bank_ifsc: row.get("bank_ifsc")?,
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
    let ledger = get(conn, company_id, name)?;
    // The file changed, so the log says so -- with the group, because that is the thing about
    // a ledger that decides which report it lands in.
    editlog::record(
        conn,
        company_id,
        editlog::Kind::Ledger,
        editlog::Action::Created,
        &ledger.name,
        &format!("group {}", ledger.group_name),
    )?;
    Ok(ledger)
}

/// Set a party's credit terms: the limit and the interest (m113).
///
/// Both live on the ledger and neither is a book figure: the limit is a warning the bill screen
/// shows before it bills over it, and the interest is charged by the shop as its own journal on
/// the day it charges it. Zero means none, in either column, and that is what every party says
/// until the shop fills the form in.
pub fn set_credit_terms(
    conn: &Connection,
    company_id: i64,
    name: &str,
    credit_limit: i64,
    interest_rate: i64,
) -> Result<Ledger> {
    if credit_limit < 0 {
        return Err(BookselfError::validation(
            "a credit limit cannot be negative: zero says there is no limit",
        ));
    }
    if interest_rate < 0 {
        return Err(BookselfError::validation(
            "an interest rate cannot be negative",
        ));
    }
    let ledger = get(conn, company_id, name)?;
    conn.execute(
        "UPDATE ledger SET credit_limit = ?1, interest_rate = ?2 WHERE id = ?3",
        params![credit_limit, interest_rate, ledger.id],
    )?;
    // Basis points are hundredths of a percent, so the money formatter already prints them the
    // way a shopkeeper says them: 1800 is 18.00 a year.
    editlog::record(
        conn,
        company_id,
        editlog::Kind::Ledger,
        editlog::Action::Altered,
        &ledger.name,
        &format!(
            "credit limit {} · interest {}% a year",
            money::format_amount(credit_limit),
            money::format_amount(interest_rate)
        ),
    )?;
    get_by_id(conn, ledger.id)
}

/// Where a party stands against its credit limit: what it owed before this bill, what the bill
/// puts on the account, and where that leaves it (m113 wrote both columns; this is the reading
/// of them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditPosition {
    pub party: String,
    /// The limit the shop set, in paise. Always above zero by the time one of these exists.
    pub limit: i64,
    /// What the party owed on its own side before this bill: its opening balance and every live
    /// voucher on it, read off the running balance (schema v18) rather than off the legs.
    pub outstanding: i64,
    /// What this bill adds to the account, in paise: the party's own leg, after any conversion.
    pub bill: i64,
    /// `outstanding + bill`, the figure the shop is being warned about.
    pub after: i64,
}

impl CreditPosition {
    /// The line the bill screen shows, in the plain English the engine's other notes use.
    pub fn note(&self) -> String {
        format!(
            "{} is over its credit limit of {}: {} owed before this bill, {} after it",
            self.party,
            money::format_amount(self.limit),
            money::format_amount(self.outstanding),
            money::format_amount(self.after)
        )
    }
}

/// The limit this bill is about to cross, or `None` when there is nothing to say.
///
/// Nothing to say means one of three things: the party has no limit (`0`, which is where every
/// party starts), the bill still leaves it inside the limit, or the party is not in the books at
/// all -- a bill to a new name creates the ledger on the way in, and a ledger that did not exist
/// a moment ago has no limit to cross.
///
/// `side` is which way the limit counts: a customer's limit is what the customer owes the shop, so
/// it is read from the debit side of their balance; a supplier's is what the shop owes them,
/// which is the same figure the other way up. The bill itself is always a positive amount.
///
/// The engine does not refuse the bill. A limit is the shop's own rule about its own money, and
/// the shopkeeper typing the bill is the one deciding to break it: the note says where the
/// account stood, and the bill posts.
pub fn credit_check(
    conn: &Connection,
    company_id: i64,
    party: &str,
    bill: i64,
    side: Side,
) -> Result<Option<CreditPosition>> {
    let Some(row) = find(conn, company_id, party)? else {
        return Ok(None);
    };
    if row.credit_limit <= 0 {
        return Ok(None);
    }

    let kept = conn
        .query_row(
            "SELECT debit_paise, credit_paise FROM ledger_balance WHERE ledger_id = ?1",
            [row.id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()?;
    let (debit, credit) = kept.unwrap_or((0, 0));
    // The opening balance is signed the way a ledger reads it (positive = debit) and the running
    // balance is kept in two columns, so the two only add up once they are on the same side.
    let net = row.opening_balance + debit - credit;
    let outstanding = match side {
        Side::Debit => net,
        Side::Credit => -net,
    };
    let after = outstanding + bill;
    if after <= row.credit_limit {
        return Ok(None);
    }

    Ok(Some(CreditPosition {
        party: row.name,
        limit: row.credit_limit,
        outstanding,
        bill,
        after,
    }))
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

/// What a bill prints about the party: where it is, where the goods go, and its PAN.
///
/// Kept out of [`NewLedger`] on purpose. A ledger is created while a voucher is being posted --
/// `ensure` makes one for a party nobody has named before -- and that path has no business
/// asking for an address. This is filled in on the party master, when there is one.
#[derive(Debug, Clone, Default)]
pub struct PartyPaper<'a> {
    /// As typed, line breaks kept: an address is lines.
    pub address: Option<&'a str>,
    pub ship_to: Option<&'a str>,
    pub pan: Option<&'a str>,
    /// One line each, checked the way the shop's own phone and email are.
    pub phone: Option<&'a str>,
    pub email: Option<&'a str>,
    /// The party's own bank: where a payment to them goes. The IFSC is checked and stored
    /// upper case, like a PAN.
    pub bank_name: Option<&'a str>,
    pub bank_account: Option<&'a str>,
    pub bank_ifsc: Option<&'a str>,
}

/// Set what prints on a bill about the party, and hand the ledger back as it now stands.
///
/// `None` leaves a field alone and `Some("")` clears it, the same rule the shop's own details
/// follow. A PAN, a phone, an email, a bank account and an IFSC are checked when one
/// is given, and a refused one writes nothing at all.
pub fn set_party_paper(
    conn: &Connection,
    ledger_id: i64,
    paper: &PartyPaper<'_>,
) -> Result<Ledger> {
    let current = get_by_id(conn, ledger_id)?;

    let pan = match paper.pan {
        Some(text) if !text.trim().is_empty() => Some(crate::company::check_pan(text)?),
        Some(_) => None,
        None => current.pan,
    };
    let bank_ifsc = match paper.bank_ifsc {
        Some(text) if !text.trim().is_empty() => Some(crate::company::check_ifsc(text)?),
        Some(_) => None,
        None => current.bank_ifsc,
    };
    let address = paper_text(paper.address, current.address);
    let ship_to = paper_text(paper.ship_to, current.ship_to);
    let phone = paper_text(paper.phone, current.phone);
    let email = paper_text(paper.email, current.email);
    let bank_name = paper_text(paper.bank_name, current.bank_name);
    let bank_account = paper_text(paper.bank_account, current.bank_account);
    if let Some(value) = phone.as_deref() {
        crate::company::check_phone(value)?;
    }
    if let Some(value) = email.as_deref() {
        crate::company::check_email(value)?;
    }
    if let Some(value) = bank_account.as_deref() {
        crate::company::check_bank_account(value)?;
    }

    conn.execute(
        "UPDATE ledger SET address = ?1, ship_to = ?2, pan = ?3, phone = ?4, email = ?5, \
         bank_name = ?6, bank_account = ?7, bank_ifsc = ?8 WHERE id = ?9",
        params![
            address,
            ship_to,
            pan,
            phone,
            email,
            bank_name,
            bank_account,
            bank_ifsc,
            ledger_id
        ],
    )?;
    get_by_id(conn, ledger_id)
}

/// `Some(text)` replaces the field (a blank clears it); `None` keeps what is already there.
fn paper_text(given: Option<&str>, current: Option<String>) -> Option<String> {
    match given {
        Some(text) => {
            let clean = text.trim();
            if clean.is_empty() {
                None
            } else {
                Some(clean.to_string())
            }
        }
        None => current,
    }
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

// ---------------------------------------------------------------------------
// editing and deleting masters
// ---------------------------------------------------------------------------

/// Fields [`update`] may change. `None` leaves a field alone; `Some("")` on the
/// optional text fields clears it.
#[derive(Debug, Clone, Default)]
pub struct LedgerUpdate<'a> {
    pub name: Option<&'a str>,
    pub group: Option<&'a str>,
    /// Signed paise; positive means a debit balance.
    pub opening: Option<i64>,
    pub gstin: Option<&'a str>,
    pub state_code: Option<&'a str>,
}

/// How many voucher lines touch this ledger — cancelled vouchers included, because
/// their entries stay in the database for the audit trail.
pub fn entry_count(conn: &Connection, ledger_id: i64) -> Result<i64> {
    let count = conn.query_row(
        "SELECT COUNT(*) FROM voucher_entry WHERE ledger_id = ?1",
        [ledger_id],
        |row| row.get(0),
    )?;
    Ok(count)
}

/// Rename a ledger, move it to another group, or correct its opening balance.
///
/// A rename is always safe: entries point at the ledger id, so reports follow along.
/// Moving a ledger to a group of a *different nature* is refused once the ledger has
/// entries — that would silently move its balance from the profit & loss statement to
/// the balance sheet (or back), which is not an edit, it is a rewrite of history.
pub fn update(conn: &Connection, ledger_id: i64, input: &LedgerUpdate<'_>) -> Result<Ledger> {
    let current = get_by_id(conn, ledger_id)?;

    let mut name = current.name.clone();
    if let Some(requested) = input.name {
        let requested = requested.trim();
        if requested.is_empty() {
            return Err(BookselfError::validation("ledger name cannot be empty"));
        }
        if !requested.eq_ignore_ascii_case(&current.name)
            && find(conn, current.company_id, requested)?.is_some()
        {
            return Err(BookselfError::Duplicate(format!(
                "ledger {requested:?} already exists in this company"
            )));
        }
        name = requested.to_string();
    }

    let mut group_id = current.group_id;
    let mut is_bank = current.is_bank;
    if let Some(group) = input.group {
        let group = group.trim();
        let (new_group_id, new_nature) =
            crate::company::group_lookup(conn, current.company_id, group)?.ok_or_else(|| {
                let known = crate::chart::group_names().join(", ");
                BookselfError::not_found(format!(
                    "group {group:?} not found. Known groups: {known}"
                ))
            })?;
        if new_group_id != current.group_id {
            let lines = entry_count(conn, ledger_id)?;
            if lines > 0 && !new_nature.eq_ignore_ascii_case(&current.nature) {
                return Err(BookselfError::validation(format!(
                    "ledger {:?} has {lines} voucher line(s): moving it from {} to {} would shift \
                     its balance between the profit & loss and the balance sheet. Post a correcting \
                     journal instead.",
                    current.name, current.nature, new_nature
                )));
            }
            group_id = new_group_id;
        }
        is_bank = group.eq_ignore_ascii_case("Bank Accounts");
    }

    let gstin = match input.gstin {
        Some(value) => clean(Some(value)),
        None => current.gstin.clone(),
    };
    let state_code = match input.state_code {
        Some(value) => clean(Some(value)),
        None => current.state_code.clone(),
    };
    let opening = input.opening.unwrap_or(current.opening_balance);

    conn.execute(
        "UPDATE ledger
         SET name = ?1, group_id = ?2, opening_balance = ?3, gstin = ?4, state_code = ?5,
             is_bank = ?6
         WHERE id = ?7",
        params![
            name,
            group_id,
            opening,
            gstin,
            state_code,
            if is_bank { 1 } else { 0 },
            ledger_id
        ],
    )?;
    let updated = get_by_id(conn, ledger_id)?;
    // What actually changed, field by field: "altered" on its own would make the log a rumour.
    let mut changes: Vec<String> = Vec::new();
    if updated.name != current.name {
        changes.push(format!("name {:?} -> {:?}", current.name, updated.name));
    }
    if updated.group_name != current.group_name {
        changes.push(format!(
            "group {:?} -> {:?}",
            current.group_name, updated.group_name
        ));
    }
    if updated.opening_balance != current.opening_balance {
        changes.push(format!(
            "opening {} -> {}",
            money::format_plain(current.opening_balance),
            money::format_plain(updated.opening_balance)
        ));
    }
    if updated.gstin != current.gstin {
        changes.push(format!("gstin {:?} -> {:?}", current.gstin, updated.gstin));
    }
    if updated.state_code != current.state_code {
        changes.push(format!(
            "state code {:?} -> {:?}",
            current.state_code, updated.state_code
        ));
    }
    if updated.is_bank != current.is_bank {
        changes.push(format!("bank {} -> {}", current.is_bank, updated.is_bank));
    }
    if !changes.is_empty() {
        editlog::record(
            conn,
            current.company_id,
            editlog::Kind::Ledger,
            editlog::Action::Altered,
            &updated.name,
            &changes.join("; "),
        )?;
    }
    Ok(updated)
}

/// Delete a ledger that has never been used in a voucher.
///
/// A ledger with entries cannot be deleted: the entries would have to disappear too,
/// and the books never lose an entry — not even a cancelled one. The fix for a wrong
/// opening balance or a typo is [`update`]; the fix for a wrong balance is a journal
/// voucher.
pub fn delete(conn: &Connection, ledger_id: i64) -> Result<()> {
    let ledger = get_by_id(conn, ledger_id)?;
    let lines = entry_count(conn, ledger_id)?;
    if lines > 0 {
        return Err(BookselfError::validation(format!(
            "ledger {:?} is used by {lines} voucher line(s), so it cannot be deleted — \
             cancelling a voucher keeps its lines too. Nil the balance with a journal voucher \
             instead.",
            ledger.name
        )));
    }
    conn.execute("DELETE FROM ledger WHERE id = ?1", [ledger_id])?;
    editlog::record(
        conn,
        ledger.company_id,
        editlog::Kind::Ledger,
        editlog::Action::Deleted,
        &ledger.name,
        &format!("group {}", ledger.group_name),
    )?;
    Ok(())
}
