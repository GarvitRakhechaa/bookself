//! SQLite connection handling, schema bootstrap and small app_meta helpers.

use crate::appdirs;
use crate::dates;
use crate::error::{BookselfError, Result};
use rusqlite::{Connection, OptionalExtension};
use std::path::{Path, PathBuf};

/// Bumped whenever `schema.sql` changes. `migrate` carries an older file forward to
/// this version, so shipped databases keep opening after an update.
pub const SCHEMA_VERSION: i32 = 21;

const SCHEMA_SQL: &str = include_str!("schema.sql");

/// Open (creating if needed) the database at `path`, with pragmas that matter for
/// a desktop app: foreign keys on, WAL for concurrent reads, and a busy timeout so
/// two windows never fail instantly on a lock.
pub fn open(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    // A book grows, and a grown book is tens or hundreds of megabytes: ten lakh vouchers is
    // 348 MB on the disk and 3.6 million ledger legs. SQLite's own default page cache is 2 MB,
    // so a report that walks the book reads it off the disk again and again -- the same trial
    // balance cost 259 ms at fifty thousand vouchers and nineteen seconds at ten lakh, and most
    // of that is reading, not arithmetic. A quarter of a gigabyte of cache, a memory-mapped file
    // and sorts kept in RAM are small change for a desktop that already runs a windowed app,
    // and they are the difference between a report and a coffee break.
    conn.pragma_update(None, "cache_size", -262_144)?; // kilobytes: 256 MB of pages
    conn.pragma_update(None, "mmap_size", 268_435_456)?; // 256 MB of the file mapped
    conn.pragma_update(None, "temp_store", "MEMORY")?; // sorts and GROUP BY in RAM
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(conn)
}

/// Open the database, make sure the schema exists, and bring an older file up to
/// [`SCHEMA_VERSION`]. Safe to call on every start.
pub fn init(path: &Path) -> Result<Connection> {
    let conn = open(path)?;
    // Every CREATE in schema.sql is IF NOT EXISTS, so this is a no-op on an existing
    // file — it only adds tables/indexes that did not exist yet.
    conn.execute_batch(SCHEMA_SQL)?;
    migrate(&conn)?;
    Ok(conn)
}

/// Apply the upgrades an older books file needs, then stamp the current version.
///
/// `schema.sql` cannot add a column to a table that already exists, so any column
/// added after a release has to be applied here by hand. Every step is idempotent:
/// a step that finds the column already present does nothing.
fn migrate(conn: &Connection) -> Result<()> {
    let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version >= SCHEMA_VERSION {
        return Ok(());
    }

    // v2 -> v3: vouchers became cancellable instead of deletable (see docs/beta-scope.md).
    if version < 3 {
        add_column_if_missing(conn, "voucher", "cancelled_at", "TEXT")?;
        add_column_if_missing(conn, "voucher", "cancel_reason", "TEXT")?;
        // Built here, not in schema.sql: schema.sql runs before this and on an older
        // file the column does not exist yet, so the CREATE INDEX would fail there.
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_voucher_live
             ON voucher (company_id, cancelled_at, date)",
        )?;
    }

    // v3 -> v4: the item master and the voucher lines. Both arrive complete in
    // schema.sql (every CREATE is IF NOT EXISTS, so an older file gains them on open),
    // which is why there is nothing to backfill here -- a books file with no items has
    // no items, and that is a correct state. The step exists to stamp the version, and
    // to be the place where a future backfill would go.
    if version < 4 {
        debug_assert!(
            table_exists(conn, "item").unwrap_or(false),
            "schema.sql must create `item` before migrate runs"
        );
    }

    // v4 -> v5: the shop's own details, the ones that print at the top and the bottom of a
    // bill. A books file from before the printing has none of them, and that is a correct
    // state -- a bill prints with whatever the shop has filled in. schema.sql cannot add a
    // column to a table that already exists, so an older file is carried forward here.
    if version < 5 {
        add_column_if_missing(conn, "company", "address", "TEXT")?;
        add_column_if_missing(conn, "company", "phone", "TEXT")?;
        add_column_if_missing(conn, "company", "email", "TEXT")?;
        add_column_if_missing(conn, "company", "bill_footer", "TEXT")?;
    }

    // v5 -> v6: the bill's discount and its round-off. A books file from before them has
    // neither, and zero is the right figure for both: a voucher posted without a discount
    // took no discount.
    if version < 6 {
        add_column_if_missing(
            conn,
            "voucher",
            "discount_paise",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        add_column_if_missing(
            conn,
            "voucher",
            "round_off_paise",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
    }

    // v6 -> v7: the three documents (an order each way, and the delivery challan) and the two
    // columns they need. SQLite cannot widen a CHECK constraint, so the voucher table is
    // rebuilt once, copying every row as it stands. This is the only migration in the app that
    // rewrites a table, which is why it is one transaction with foreign keys held off.
    if version < 7 {
        rebuild_voucher_for_documents(conn)?;
    }

    // v7 -> v8: the vouchers that come round again. `recurring` arrives complete in
    // schema.sql (every CREATE there is IF NOT EXISTS, so an older books file gains it on
    // open) and there is nothing to backfill -- a shop with no templates has none, and that
    // is a correct state. The step exists to stamp the version, and to be the place where a
    // future backfill would go.
    if version < 8 {
        debug_assert!(
            table_exists(conn, "recurring").unwrap_or(false),
            "schema.sql must create `recurring` before migrate runs"
        );
    }

    // v8 -> v9: a bill written in another currency. Two things arrive: the three columns the
    // voucher carries (the code, the rate, and the bill's own total), and the `currency` table
    // the rate is looked up in. The table comes complete from schema.sql (every CREATE there is
    // IF NOT EXISTS, so an older books file gains it on open) but its rows are written here,
    // because a table of currencies with no currencies in it is not a correct state -- it is an
    // empty one. Zero is the right figure for the three columns: a voucher posted without a
    // currency was written in rupees, which is what they say (docs/forex-scope.md).
    if version < 9 {
        add_column_if_missing(conn, "voucher", "currency", "TEXT")?;
        add_column_if_missing(
            conn,
            "voucher",
            "fx_rate_micro",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        add_column_if_missing(conn, "voucher", "fx_total", "INTEGER NOT NULL DEFAULT 0")?;
        debug_assert!(
            table_exists(conn, "currency").unwrap_or(false),
            "schema.sql must create `currency` before migrate runs"
        );
        crate::fx::seed(conn)?;
    }

    // v9 -> v10: an item line on a bill written in another currency. Two columns arrive on
    // `voucher_line`, the line's rupee rate and its rupee value, and zero is the right figure
    // for both: a line posted before these columns existed was written in rupees, so the
    // figures above it are already rupees and every reader falls back to them
    // (docs/forex-scope.md).
    if version < 10 {
        add_column_if_missing(
            conn,
            "voucher_line",
            "base_rate",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        add_column_if_missing(
            conn,
            "voucher_line",
            "base_amount",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
    }

    // v10 -> v11: the edit log (m71). A new table needs no column surgery -- `schema.sql` has
    // already created it, because every CREATE there is IF NOT EXISTS -- but an older file is
    // stamped here so it is not asked to run these steps again.

    // v11 -> v12: the clarification mark (m74). Same shape of step as the one above: the table
    // arrives complete from `schema.sql`, and an older file has no marks in it, which is a
    // correct state -- a shop that has never ticked a voucher has nothing ticked.
    if version < 12 {
        debug_assert!(
            table_exists(conn, "voucher_clarification").unwrap_or(false),
            "schema.sql must create `voucher_clarification` before migrate runs"
        );
    }

    // v12 -> v13: the people who use the books, and who did what (m79). `app_user` arrives
    // complete from `schema.sql`; a column on an existing table cannot, so the log's new
    // `user_name` is added here. Every line written before this version keeps its blank name,
    // and that is the honest reading: nobody said who it was.
    if version < 13 {
        add_column_if_missing(conn, "edit_log", "user_name", "TEXT NOT NULL DEFAULT ''")?;
        debug_assert!(
            table_exists(conn, "app_user").unwrap_or(false),
            "schema.sql must create `app_user` before migrate runs"
        );
    }

    // v13 -> v14: the reversing journal (m81). The reversal names the entry it takes back, so
    // the pair is a link the books hold rather than a sentence somebody has to read twice. A
    // column cannot arrive from schema.sql on a table that already exists, so it is added here;
    // every voucher written before this version reads NULL, which is the honest reading --
    // nothing was reversing anything.
    if version < 14 {
        add_column_if_missing(conn, "voucher", "reversal_of", "INTEGER")?;
    }

    // v14 -> v15: the rest of a tax invoice (m99). The letterhead gains the tagline, the PAN, the
    // bank block and the numbered terms; a party gains an address, a ship-to address and a PAN;
    // and what a bill carries that the voucher does not gets a table of its own, which
    // schema.sql creates on every open. Columns cannot arrive from schema.sql on a table that
    // already exists, so those are added here; every one of them reads NULL on an older file,
    // which is the honest reading -- a bill printed before these fields existed had none.
    if version < 15 {
        add_column_if_missing(conn, "company", "tagline", "TEXT")?;
        add_column_if_missing(conn, "company", "pan", "TEXT")?;
        add_column_if_missing(conn, "company", "bank_name", "TEXT")?;
        add_column_if_missing(conn, "company", "bank_account", "TEXT")?;
        add_column_if_missing(conn, "company", "bank_ifsc", "TEXT")?;
        add_column_if_missing(conn, "company", "bank_branch", "TEXT")?;
        add_column_if_missing(conn, "company", "terms", "TEXT")?;
        add_column_if_missing(conn, "ledger", "address", "TEXT")?;
        add_column_if_missing(conn, "ledger", "ship_to", "TEXT")?;
        add_column_if_missing(conn, "ledger", "pan", "TEXT")?;
        debug_assert!(
            table_exists(conn, "bill_details").unwrap_or(false),
            "schema.sql must create `bill_details` before migrate runs"
        );
    }
    if version < 16 {
        // Charges and TCS on a bill (m103). Columns only: a bill posted before them keeps its
        // zeros, which read as "this bill carried neither" -- and that is what it did.
        add_column_if_missing(
            conn,
            "voucher",
            "transport_paise",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        add_column_if_missing(conn, "voucher", "pf_paise", "INTEGER NOT NULL DEFAULT 0")?;
        add_column_if_missing(
            conn,
            "voucher",
            "testing_paise",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        add_column_if_missing(conn, "voucher", "tcs_bp", "INTEGER NOT NULL DEFAULT 0")?;
        add_column_if_missing(conn, "voucher", "tcs_paise", "INTEGER NOT NULL DEFAULT 0")?;
    }

    if version < 17 {
        // The stock journal and a party's credit terms (m113). The journal is a new kind in the
        // voucher table's CHECK, and SQLite cannot widen a CHECK in place, so the table is
        // rebuilt once -- the same surgery as v6 -> v7, and skipped when schema.sql has already
        // built a file that names the kind. The two ledger columns are ordinary additions: zero
        // on both is "no limit, no interest", which is what every party said until the shop
        // filled the form in.
        if !voucher_allows_stock_journal(conn)? {
            rebuild_voucher_for_stock_journal(conn)?;
        }
        add_column_if_missing(conn, "ledger", "credit_limit", "INTEGER NOT NULL DEFAULT 0")?;
        add_column_if_missing(
            conn,
            "ledger",
            "interest_rate",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
    }

    if version < 18 {
        // The running balances (schema v18). Two columns on the voucher -- its own jod and how
        // many legs it has -- and two tables of jod, per ledger and per ledger per day. The
        // tables arrive complete from `schema.sql` (every CREATE there is IF NOT EXISTS); the
        // columns cannot, so they are added here, and then the whole book is added up once so
        // the figures are there before the first report reads them. After this step nothing
        // backfills again: `voucher::post` and `voucher::cancel_at` keep it current from then on.
        add_column_if_missing(conn, "voucher", "total_paise", "INTEGER NOT NULL DEFAULT 0")?;
        add_column_if_missing(conn, "voucher", "entry_count", "INTEGER NOT NULL DEFAULT 0")?;
        debug_assert!(
            table_exists(conn, "ledger_balance").unwrap_or(false)
                && table_exists(conn, "ledger_day").unwrap_or(false),
            "schema.sql must create the running-balance tables before migrate runs"
        );
        crate::balances::rebuild_all(conn)?;
    }

    if version < 19 {
        // The reorder level (m132). One column on the item master, in milli-units, and zero is
        // "no level" -- which is what every item in a shop that has never set one is. A file that
        // already has an item table cannot gain it from `schema.sql`, so it is added here.
        add_column_if_missing(conn, "item", "reorder_qty", "INTEGER NOT NULL DEFAULT 0")?;
    }

    if version < 20 {
        // The UPI ID (m134). One column on the company: the handle the QR on every bill pays.
        // NULL is "this shop has no such account", which is every file written before the
        // column existed -- and the bill prints no QR, rather than a QR that goes nowhere.
        add_column_if_missing(conn, "company", "upi_vpa", "TEXT")?;
    }

    if version < 21 {
        // A party's phone, email and bank details (schema v21). Five columns on the ledger
        // master, the same shape as the address/PAN block of v15: NULL is "the shop never
        // filled it in", which is every party in every file written before the column
        // existed -- and the bill prints no contact line rather than a blank one.
        add_column_if_missing(conn, "ledger", "phone", "TEXT")?;
        add_column_if_missing(conn, "ledger", "email", "TEXT")?;
        add_column_if_missing(conn, "ledger", "bank_name", "TEXT")?;
        add_column_if_missing(conn, "ledger", "bank_account", "TEXT")?;
        add_column_if_missing(conn, "ledger", "bank_ifsc", "TEXT")?;
    }

    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

/// Rebuild `voucher` with the document kinds allowed, `party` and `billed_as` added.
///
/// A CHECK constraint cannot be widened in place, so the table is created again under a
/// temporary name, every row is copied, and the old table is dropped in favour of it. The
/// children (`voucher_entry`, `voucher_line`) point at the table **by name**, so they follow
/// the rename; foreign keys are held off for the length of the transaction so the copy is not
/// blocked by a half-written parent, and turned back on before anything else runs.
fn rebuild_voucher_for_documents(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE voucher_v7 (
             id              INTEGER PRIMARY KEY,
             company_id      INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
             voucher_type    TEXT    NOT NULL CHECK (voucher_type IN (
                                 'sale','purchase','payment','receipt','contra','journal',
                                 'credit_note','debit_note',
                                 'purchase_order','sales_order','delivery_challan')),
             number          TEXT    NOT NULL,
             date            TEXT    NOT NULL,
             narration       TEXT    NOT NULL DEFAULT '',
             created_at      TEXT    NOT NULL,
             cancelled_at    TEXT,
             cancel_reason   TEXT,
             discount_paise  INTEGER NOT NULL DEFAULT 0,
             round_off_paise INTEGER NOT NULL DEFAULT 0,
             party           TEXT,
             billed_as       TEXT,
             UNIQUE (company_id, voucher_type, number)
         );
         INSERT INTO voucher_v7
             (id, company_id, voucher_type, number, date, narration, created_at,
              cancelled_at, cancel_reason, discount_paise, round_off_paise)
         SELECT id, company_id, voucher_type, number, date, narration, created_at,
                cancelled_at, cancel_reason, discount_paise, round_off_paise
         FROM voucher;
         DROP TABLE voucher;
         ALTER TABLE voucher_v7 RENAME TO voucher;
         CREATE INDEX IF NOT EXISTS idx_voucher_live
             ON voucher (company_id, cancelled_at, date);",
    )?;
    tx.commit()?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    Ok(())
}

/// Does the `voucher` table already allow the stock journal?
///
/// A fresh file is built from `schema.sql`, which names the kind, so the rebuild would be a
/// copy of nothing. An older file says no, and the table has to be built again. Asking SQLite
/// for the table's own `CREATE` statement is the only honest way to find out: a CHECK cannot be
/// read back as a list.
fn voucher_allows_stock_journal(conn: &Connection) -> Result<bool> {
    let sql: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'voucher'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(sql.unwrap_or_default().contains("stock_journal"))
}

/// Rebuild `voucher` with the stock journal allowed in its CHECK (m113).
///
/// Every column the table has at v16 is copied, in one transaction with foreign keys held off,
/// exactly as [`rebuild_voucher_for_documents`] does it -- the children point at the table by
/// name, so they follow the rename. The only thing that changes is the CHECK.
fn rebuild_voucher_for_stock_journal(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE voucher_v17 (
             id              INTEGER PRIMARY KEY,
             company_id      INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
             voucher_type    TEXT    NOT NULL CHECK (voucher_type IN (
                                 'sale','purchase','payment','receipt','contra','journal',
                                 'credit_note','debit_note',
                                 'purchase_order','sales_order','delivery_challan',
                                 'stock_journal')),
             number          TEXT    NOT NULL,
             date            TEXT    NOT NULL,
             narration       TEXT    NOT NULL DEFAULT '',
             created_at      TEXT    NOT NULL,
             cancelled_at    TEXT,
             cancel_reason   TEXT,
             discount_paise  INTEGER NOT NULL DEFAULT 0,
             round_off_paise INTEGER NOT NULL DEFAULT 0,
             transport_paise INTEGER NOT NULL DEFAULT 0,
             pf_paise        INTEGER NOT NULL DEFAULT 0,
             testing_paise   INTEGER NOT NULL DEFAULT 0,
             tcs_bp          INTEGER NOT NULL DEFAULT 0,
             tcs_paise       INTEGER NOT NULL DEFAULT 0,
             party           TEXT,
             billed_as       TEXT,
             reversal_of     INTEGER REFERENCES voucher(id),
             currency        TEXT,
             fx_rate_micro   INTEGER NOT NULL DEFAULT 0,
             fx_total        INTEGER NOT NULL DEFAULT 0,
             UNIQUE (company_id, voucher_type, number)
         );
         INSERT INTO voucher_v17
             (id, company_id, voucher_type, number, date, narration, created_at,
              cancelled_at, cancel_reason, discount_paise, round_off_paise,
              transport_paise, pf_paise, testing_paise, tcs_bp, tcs_paise,
              party, billed_as, reversal_of, currency, fx_rate_micro, fx_total)
         SELECT id, company_id, voucher_type, number, date, narration, created_at,
                cancelled_at, cancel_reason, discount_paise, round_off_paise,
                transport_paise, pf_paise, testing_paise, tcs_bp, tcs_paise,
                party, billed_as, reversal_of, currency, fx_rate_micro, fx_total
         FROM voucher;
         DROP TABLE voucher;
         ALTER TABLE voucher_v17 RENAME TO voucher;
         CREATE INDEX IF NOT EXISTS idx_voucher_live
             ON voucher (company_id, cancelled_at, date);",
    )?;
    tx.commit()?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    Ok(())
}

/// Does this table exist in the file? Used by [`migrate`] to keep itself honest.
pub(crate) fn table_exists(conn: &Connection, table: &str) -> Result<bool> {
    debug_assert!(table.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// `ALTER TABLE ... ADD COLUMN`, skipped when the column is already there.
///
/// `table`, `column` and `decl` are compile-time literals from [`migrate`]; the
/// debug assertion keeps it that way, since SQLite cannot bind identifiers.
fn add_column_if_missing(conn: &Connection, table: &str, column: &str, decl: &str) -> Result<()> {
    debug_assert!(table.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    debug_assert!(column
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_'));

    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    if !columns.iter().any(|name| name == column) {
        conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"))?;
    }
    Ok(())
}

/// The database the desktop app uses when the user has not chosen one.
pub fn default_path() -> PathBuf {
    appdirs::data_dir().join("books.db")
}

/// Open (or create) the default database.
pub fn init_default() -> Result<Connection> {
    init(&default_path())
}

/// Current UTC timestamp, for `created_at` columns.
pub fn now_iso() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, m, d) = civil(secs as i64);
    let rem = secs % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn civil(seconds: i64) -> (i64, u32, u32) {
    let days = seconds.div_euclid(86_400);
    // Delegate to the date module's algorithm via a round-trip on a known date is
    // overkill; a small inline copy keeps this function dependency-free.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Read a value from `app_meta`.
pub fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    let mut stmt = conn.prepare("SELECT value FROM app_meta WHERE key = ?1")?;
    let mut rows = stmt.query([key])?;
    match rows.next()? {
        Some(row) => Ok(Some(row.get(0)?)),
        None => Ok(None),
    }
}

/// Write a value to `app_meta` (upsert).
pub fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO app_meta (key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        (key, value, now_iso()),
    )?;
    Ok(())
}

/// Record when the books file was last opened — used by the backup prompt.
pub fn touch_last_opened(conn: &Connection) -> Result<()> {
    meta_set(conn, "last_opened_at", &dates::today())
}

/// Count of companies, handy for the first-run check in the desktop app.
pub fn company_count(conn: &Connection) -> Result<i64> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM company", [], |row| row.get(0))?;
    Ok(count)
}

/// Guard used by callers that expect a writable database.
pub fn ensure_writable(conn: &Connection) -> Result<()> {
    conn.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
        .map(|_| ())
        .map_err(BookselfError::Db)
}
