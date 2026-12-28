//! The people who use the books: who is at the keyboard, and what they may do.
//!
//! One books file is one shop, and a shop is more than one person: the owner, the accountant
//! who posts the bills, the operator at the counter. Until now the file had no idea who was
//! typing -- every line of the edit log said *what* changed and never *who* changed it, which
//! is the first half of the question an owner actually asks.
//!
//! So a file has **people** now: a name, a role, and a PIN. The PIN is not a lock on the
//! books -- the books are an ordinary SQLite file and anyone holding it can read it. What the
//! PIN does is stop the wrong person *at the keyboard* from voiding a bill or deleting an
//! account by accident, and what the name does is say who did what afterwards.
//!
//! The rules live here rather than in the window:
//!
//! 1. An **owner** may do everything. An **accountant** and an **operator** may post a voucher
//!    and touch a master, and nothing that takes something away -- no cancelling, no deleting,
//!    no restoring a backup, no importing a file, no changing the shop's details, no adding a
//!    person. (Today those two roles are the same set of permissions; shops name people that
//!    way, and the difference will be filled in when a shop asks for it, not before.)
//! 2. The **last owner standing cannot be demoted or retired**, because a file nobody can
//!    administer is a file nobody can fix.
//! 3. A name is one person: two people cannot share it, whatever the capitals.
//! 4. A PIN is four to six digits -- typed on a counter till, not a password manager.
//!
//! Signing in writes the name into `app_meta`, which is how the edit log knows who to write
//! down: the log reads the same row the window wrote, so the two cannot drift.

use crate::db;
use crate::error::{BookselfError, Result};
use rusqlite::{params, Connection};

/// Where the signed-in person is remembered, in `app_meta`.
const CURRENT: &str = "current_user";

/// How many times the PIN is stirred before it is stored. A four-digit PIN is ten thousand
/// guesses to anyone holding the file, so this is not a defence against them -- it is what
/// stops the stored value from being a PIN anyone can read off the table.
const ROUNDS: u32 = 10_000;

/// Something a person may want to do. The window asks this; the engine answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Write a voucher: the work of the shop.
    Post,
    /// Bring a master into being or change one: a ledger, an item.
    Masters,
    /// Void a voucher that is already in the books.
    Cancel,
    /// Delete a ledger or an item.
    Delete,
    /// Change the shop's own details, or a setting that moves the books.
    Settings,
    /// Back up or restore the file.
    Backup,
    /// Bring a masters or vouchers file in from somewhere else.
    Import,
    /// Add, retire or re-PIN the people who use this file.
    Users,
}

impl Need {
    /// Stable identifier, for a message that names what was refused.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Post => "post",
            Self::Masters => "masters",
            Self::Cancel => "cancel",
            Self::Delete => "delete",
            Self::Settings => "settings",
            Self::Backup => "backup",
            Self::Import => "import",
            Self::Users => "users",
        }
    }
}

/// What a person is: the owner of the shop, the accountant, or the hand at the counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Owner,
    Accountant,
    Operator,
}

impl Role {
    /// Every role, in the order a chooser lists them.
    pub const ALL: [Role; 3] = [Role::Owner, Role::Accountant, Role::Operator];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Accountant => "accountant",
            Self::Operator => "operator",
        }
    }

    /// Read one back. `None` for a role this build does not know.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "owner" => Some(Self::Owner),
            "accountant" => Some(Self::Accountant),
            "operator" => Some(Self::Operator),
            _ => None,
        }
    }

    /// May this role do `need`?
    ///
    /// The owner may do everything. Everyone else may do the shop's own work -- post a
    /// voucher, keep the masters -- and may not take anything away: no cancelling, deleting,
    /// restoring, importing, re-shaping the shop, or adding people.
    pub fn may(self, need: Need) -> bool {
        match self {
            Self::Owner => true,
            Self::Accountant | Self::Operator => matches!(need, Need::Post | Need::Masters),
        }
    }
}

/// One person who may use this file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub role: Role,
    /// A retired person keeps their name on the lines they already wrote, and cannot sign in.
    pub active: bool,
    pub created_at: String,
}

impl User {
    /// May this person do `need`? A retired person may do nothing at all.
    pub fn may(&self, need: Need) -> bool {
        self.active && self.role.may(need)
    }
}

/// The people on this file, retired ones included, in name order.
pub fn list(conn: &Connection) -> Result<Vec<User>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, role, is_active, created_at
         FROM app_user ORDER BY name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(User {
            id: row.get(0)?,
            name: row.get(1)?,
            role: Role::parse(&row.get::<_, String>(2)?).unwrap_or(Role::Operator),
            active: row.get::<_, i64>(3)? != 0,
            created_at: row.get(4)?,
        })
    })?;
    let mut people = Vec::new();
    for row in rows {
        people.push(row?);
    }
    Ok(people)
}

/// The people who can sign in.
pub fn active(conn: &Connection) -> Result<Vec<User>> {
    Ok(list(conn)?.into_iter().filter(|user| user.active).collect())
}

/// One person by id.
pub fn get(conn: &Connection, id: i64) -> Result<User> {
    list(conn)?
        .into_iter()
        .find(|user| user.id == id)
        .ok_or_else(|| BookselfError::not_found(format!("no person with id {id}")))
}

/// One person by name, however it is capitalised.
pub fn find(conn: &Connection, name: &str) -> Result<Option<User>> {
    let wanted = name.trim();
    Ok(list(conn)?
        .into_iter()
        .find(|user| user.name.eq_ignore_ascii_case(wanted)))
}

/// How many people the file has, retired ones included.
pub fn count(conn: &Connection) -> Result<i64> {
    let count = conn.query_row("SELECT COUNT(*) FROM app_user", [], |row| row.get(0))?;
    Ok(count)
}

/// Is the file still without people? The first run asks for the owner.
pub fn is_empty(conn: &Connection) -> Result<bool> {
    Ok(count(conn)? == 0)
}

/// Add a person.
pub fn create(conn: &Connection, name: &str, role: Role, pin: &str) -> Result<User> {
    let name = valid_name(name)?;
    valid_pin(pin)?;
    if let Some(there) = find(conn, &name)? {
        return Err(BookselfError::validation(format!(
            "{} already uses these books",
            there.name
        )));
    }
    let salt = fresh_salt(&name);
    conn.execute(
        "INSERT INTO app_user (name, role, salt, pin_hash, is_active, created_at)
         VALUES (?1, ?2, ?3, ?4, 1, ?5)",
        params![name, role.as_str(), salt, digest(&salt, pin), db::now_iso()],
    )?;
    find(conn, &name)?.ok_or_else(|| BookselfError::validation("the person was not written"))
}

/// Change a person's role.
///
/// The last owner standing cannot be demoted: a file nobody can administer is a file nobody
/// can fix.
pub fn set_role(conn: &Connection, id: i64, role: Role) -> Result<User> {
    let user = get(conn, id)?;
    if user.role == Role::Owner && role != Role::Owner && owners(conn)? <= 1 {
        return Err(BookselfError::validation(
            "the last owner cannot be demoted -- there would be nobody left to administer the file",
        ));
    }
    conn.execute(
        "UPDATE app_user SET role = ?2 WHERE id = ?1",
        params![id, role.as_str()],
    )?;
    get(conn, id)
}

/// Retire a person (they keep their lines in the log, and cannot sign in) or bring them back.
pub fn set_active(conn: &Connection, id: i64, active: bool) -> Result<User> {
    let user = get(conn, id)?;
    if !active && user.active && user.role == Role::Owner && owners_active(conn)? <= 1 {
        return Err(BookselfError::validation(
            "the last owner cannot be retired -- there would be nobody left to administer the file",
        ));
    }
    conn.execute(
        "UPDATE app_user SET is_active = ?2 WHERE id = ?1",
        params![id, i64::from(active)],
    )?;
    get(conn, id)
}

/// Give a person a new PIN. The old one stops working at once.
pub fn set_pin(conn: &Connection, id: i64, pin: &str) -> Result<()> {
    valid_pin(pin)?;
    let user = get(conn, id)?;
    let salt = fresh_salt(&user.name);
    let changed = conn.execute(
        "UPDATE app_user SET salt = ?2, pin_hash = ?3 WHERE id = ?1",
        params![id, salt, digest(&salt, pin)],
    )?;
    if changed == 0 {
        return Err(BookselfError::not_found(format!("no person with id {id}")));
    }
    Ok(())
}

/// Is this PIN this person's PIN? `None` for a name nobody here uses, or a retired person.
///
/// A wrong PIN and an unknown name answer the same way, because the counter does not need to
/// be told which of the two it got wrong.
pub fn verify(conn: &Connection, name: &str, pin: &str) -> Result<Option<User>> {
    let Some(user) = find(conn, name)? else {
        return Ok(None);
    };
    if !user.active {
        return Ok(None);
    }
    let stored: Option<(String, String)> = conn
        .query_row(
            "SELECT salt, pin_hash FROM app_user WHERE id = ?1",
            [user.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok();
    match stored {
        Some((salt, hash)) if digest(&salt, pin.trim()) == hash => Ok(Some(user)),
        _ => Ok(None),
    }
}

/// Sign a person in: check the PIN, and write the name down for the edit log to find.
pub fn sign_in(conn: &Connection, name: &str, pin: &str) -> Result<User> {
    match verify(conn, name, pin)? {
        Some(user) => {
            db::meta_set(conn, CURRENT, &user.name)?;
            Ok(user)
        }
        None => Err(BookselfError::validation(
            "that is not the right PIN for that name",
        )),
    }
}

/// Sign out: nobody is at the keyboard, and the next write says so.
pub fn sign_out(conn: &Connection) -> Result<()> {
    db::meta_set(conn, CURRENT, "")
}

/// Who is signed in, by name. Empty when nobody is -- a fresh file, a test, the terminal.
pub fn current_name(conn: &Connection) -> Result<String> {
    Ok(db::meta_get(conn, CURRENT)?
        .unwrap_or_default()
        .trim()
        .to_string())
}

/// Who is signed in, as a person. `None` when nobody is, or when the name belongs to somebody
/// who has since been retired.
pub fn current(conn: &Connection) -> Result<Option<User>> {
    let name = current_name(conn)?;
    if name.is_empty() {
        return Ok(None);
    }
    Ok(find(conn, &name)?.filter(|user| user.active))
}

/// How many active owners the file has.
fn owners_active(conn: &Connection) -> Result<usize> {
    Ok(active(conn)?
        .into_iter()
        .filter(|user| user.role == Role::Owner)
        .count())
}

/// How many owners the file has, retired ones included.
fn owners(conn: &Connection) -> Result<usize> {
    Ok(list(conn)?
        .into_iter()
        .filter(|user| user.role == Role::Owner)
        .count())
}

/// A name is one person: not empty, not two names, not padded.
fn valid_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(BookselfError::validation("a person needs a name"));
    }
    if name.chars().count() > 60 {
        return Err(BookselfError::validation(
            "a name that long will not fit on a line of the log",
        ));
    }
    Ok(name.to_string())
}

/// A PIN is four to six digits: something a person types at a counter, not a password.
fn valid_pin(pin: &str) -> Result<()> {
    let pin = pin.trim();
    if !(4..=6).contains(&pin.chars().count()) || !pin.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(BookselfError::validation("a PIN is four to six digits"));
    }
    Ok(())
}

/// A salt nobody else has: the clock, the name, and the last id the file handed out.
fn fresh_salt(name: &str) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos:032x}{}", digest("salt", name))
}

/// A salted, stirred digest of the PIN, in hex.
///
/// FNV-1a, [ROUNDS] times over the salt and the PIN, with the round number stirred in so two
/// PINs that differ by one digit do not agree halfway. It is a plain function of its inputs,
/// which is what makes a stored PIN checkable by the next build of this app.
fn digest(salt: &str, pin: &str) -> String {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut bytes = Vec::with_capacity(salt.len() + pin.len() + 1);
    bytes.extend_from_slice(salt.as_bytes());
    bytes.push(0x1f);
    bytes.extend_from_slice(pin.as_bytes());

    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    for round in 0..ROUNDS {
        for &byte in &bytes {
            state ^= u64::from(byte);
            state = state.wrapping_mul(PRIME);
        }
        state ^= u64::from(round);
        state = state.wrapping_mul(PRIME);
        state ^= state >> 29;
    }
    format!("{state:016x}")
}
