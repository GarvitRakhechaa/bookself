//! The item master: what a shop sells, in what unit, at what HSN code and rate.
//!
//! An item is **not** a ledger. Nothing here posts anything: a sale still moves a taxable
//! amount between ledgers, and the quantities beside it are a separate book (see
//! `docs/inventory-scope.md`). That is why this module can be written, tested and trusted
//! before a single stock report exists -- it only ever describes things.
//!
//! Two units, both integers, both exact:
//!
//! * **quantity** in milli-units (`qty × 1000`), so 2.5 kg is `2500` and 12 pieces is
//!   `12000`, with no floating point anywhere;
//! * **rate** in paise per whole unit, like every other amount in the engine.
//!
//! [`value_of`] turns the two into paise with half-up rounding, the same rule
//! [`crate::voucher::tax_for`] uses, so a stock value can never disagree with the money by
//! a paisa per line.

use crate::db;
use crate::editlog;
use crate::error::{BookselfError, Result};
use crate::models::Item;
use rusqlite::{params, Connection, OptionalExtension, Row};

const ITEM_SELECT: &str = "
SELECT id, company_id, name, unit, hsn, gst_rate_bp, opening_qty, opening_rate, reorder_qty,
       is_active
FROM item
";

/// What a new item needs. Everything but the name has a sane default.
#[derive(Debug, Clone)]
pub struct NewItem<'a> {
    pub name: &'a str,
    /// `pcs`, `kg`, `box` -- free text, because every shop names its own units.
    pub unit: &'a str,
    pub hsn: Option<&'a str>,
    /// Basis points: 1800 = 18%. Must be one of [`GST_RATES_BP`].
    pub gst_rate_bp: i64,
    /// Milli-units. Never negative: what a shop starts with it owns.
    pub opening_qty: i64,
    /// Paise per whole unit.
    pub opening_rate: i64,
}

impl<'a> NewItem<'a> {
    /// An item with the name and nothing else: zero stock, no HSN, no GST.
    pub fn new(name: &'a str) -> Self {
        Self {
            name,
            unit: "pcs",
            hsn: None,
            gst_rate_bp: 0,
            opening_qty: 0,
            opening_rate: 0,
        }
    }
}

/// What can be changed about an item. `None` means "leave it alone".
#[derive(Debug, Clone, Default)]
pub struct ItemUpdate<'a> {
    pub name: Option<&'a str>,
    pub unit: Option<&'a str>,
    /// `Some("")` clears the HSN code; `Some("8517")` sets it; `None` leaves it.
    pub hsn: Option<&'a str>,
    pub gst_rate_bp: Option<i64>,
    pub opening_qty: Option<i64>,
    pub opening_rate: Option<i64>,
    /// `Some(0)` clears the level.
    pub reorder_qty: Option<i64>,
    pub is_active: Option<bool>,
}

fn map_item(row: &Row<'_>) -> rusqlite::Result<Item> {
    Ok(Item {
        id: row.get("id")?,
        company_id: row.get("company_id")?,
        name: row.get("name")?,
        unit: row.get("unit")?,
        hsn: row.get("hsn")?,
        gst_rate_bp: row.get("gst_rate_bp")?,
        opening_qty: row.get("opening_qty")?,
        opening_rate: row.get("opening_rate")?,
        reorder_qty: row.get("reorder_qty")?,
        is_active: row.get::<_, i64>("is_active")? != 0,
    })
}

/// Create an item.
pub fn create(conn: &Connection, company_id: i64, input: &NewItem<'_>) -> Result<Item> {
    let name = checked_name(input.name)?;
    if find(conn, company_id, name)?.is_some() {
        return Err(BookselfError::Duplicate(format!(
            "item {name:?} already exists in this company"
        )));
    }
    let unit = checked_unit(input.unit)?;
    let hsn = checked_hsn(input.hsn)?;
    let rate = checked_rate(input.gst_rate_bp)?;
    let opening_qty = checked_quantity(input.opening_qty)?;
    let opening_rate = checked_paise(input.opening_rate, "opening rate")?;

    conn.execute(
        "INSERT INTO item
            (company_id, name, unit, hsn, gst_rate_bp, opening_qty, opening_rate, is_active,
             created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)",
        params![
            company_id,
            name,
            unit,
            hsn,
            rate,
            opening_qty,
            opening_rate,
            db::now_iso()
        ],
    )?;
    let item = get(conn, company_id, name)?;
    // Which unit and which HSN: the two things about an item that a report reads.
    editlog::record(
        conn,
        company_id,
        editlog::Kind::Item,
        editlog::Action::Created,
        &item.name,
        &format!(
            "unit {}{}",
            item.unit,
            item.hsn
                .as_deref()
                .map(|hsn| format!(", HSN {hsn}"))
                .unwrap_or_default()
        ),
    )?;
    Ok(item)
}

/// Set the level a shop wants to be told at, in milli-units; zero clears it.
///
/// The level is not part of [`NewItem`] for the same reason a ledger's credit limit is not part
/// of its opening form: it is a rule the shop sets about an item it already keeps, and an item
/// nobody has thought about yet has none. Zero is not a level of zero, it is "no level".
pub fn set_reorder_level(conn: &Connection, item_id: i64, quantity: i64) -> Result<Item> {
    update(
        conn,
        item_id,
        &ItemUpdate {
            reorder_qty: Some(quantity),
            ..ItemUpdate::default()
        },
    )
}

/// Change an item. A rename keeps everything that points at it, because the stock lines
/// reference the id, not the name.
pub fn update(conn: &Connection, item_id: i64, input: &ItemUpdate<'_>) -> Result<Item> {
    let current = get_by_id(conn, item_id)?;

    let mut name = current.name.clone();
    if let Some(requested) = input.name {
        let requested = checked_name(requested)?;
        if !requested.eq_ignore_ascii_case(&current.name)
            && find(conn, current.company_id, requested)?.is_some()
        {
            return Err(BookselfError::Duplicate(format!(
                "item {requested:?} already exists in this company"
            )));
        }
        name = requested.to_string();
    }
    let unit = match input.unit {
        Some(value) => checked_unit(value)?.to_string(),
        None => current.unit.clone(),
    };
    let hsn = match input.hsn {
        Some(value) => checked_hsn(Some(value))?,
        None => current.hsn.clone(),
    };
    let rate = match input.gst_rate_bp {
        Some(value) => checked_rate(value)?,
        None => current.gst_rate_bp,
    };
    let opening_qty = match input.opening_qty {
        Some(value) => checked_quantity(value)?,
        None => current.opening_qty,
    };
    let opening_rate = match input.opening_rate {
        Some(value) => checked_paise(value, "opening rate")?,
        None => current.opening_rate,
    };
    let reorder_qty = match input.reorder_qty {
        Some(value) => checked_reorder(value)?,
        None => current.reorder_qty,
    };
    let active = input.is_active.unwrap_or(current.is_active);

    conn.execute(
        "UPDATE item
         SET name = ?1, unit = ?2, hsn = ?3, gst_rate_bp = ?4, opening_qty = ?5,
             opening_rate = ?6, reorder_qty = ?7, is_active = ?8
         WHERE id = ?9",
        params![
            name,
            unit,
            hsn,
            rate,
            opening_qty,
            opening_rate,
            reorder_qty,
            if active { 1 } else { 0 },
            item_id
        ],
    )?;
    let updated = get_by_id(conn, item_id)?;
    let mut changes: Vec<String> = Vec::new();
    if updated.name != current.name {
        changes.push(format!("name {:?} -> {:?}", current.name, updated.name));
    }
    if updated.unit != current.unit {
        changes.push(format!("unit {:?} -> {:?}", current.unit, updated.unit));
    }
    if updated.hsn != current.hsn {
        changes.push(format!("HSN {:?} -> {:?}", current.hsn, updated.hsn));
    }
    if updated.gst_rate_bp != current.gst_rate_bp {
        changes.push(format!(
            "rate {}bp -> {}bp",
            current.gst_rate_bp, updated.gst_rate_bp
        ));
    }
    if updated.opening_qty != current.opening_qty {
        changes.push(format!(
            "opening quantity {} -> {}",
            current.opening_qty, updated.opening_qty
        ));
    }
    if updated.opening_rate != current.opening_rate {
        changes.push(format!(
            "opening rate {} -> {}",
            crate::money::format_plain(current.opening_rate),
            crate::money::format_plain(updated.opening_rate)
        ));
    }
    if updated.reorder_qty != current.reorder_qty {
        changes.push(format!(
            "reorder level {} -> {}",
            quantity_text(current.reorder_qty),
            quantity_text(updated.reorder_qty)
        ));
    }
    if updated.is_active != current.is_active {
        changes.push(format!(
            "{} -> {}",
            if current.is_active {
                "active"
            } else {
                "retired"
            },
            if updated.is_active {
                "active"
            } else {
                "retired"
            }
        ));
    }
    if !changes.is_empty() {
        editlog::record(
            conn,
            current.company_id,
            editlog::Kind::Item,
            editlog::Action::Altered,
            &updated.name,
            &changes.join("; "),
        )?;
    }
    Ok(updated)
}

/// Delete an item that no voucher line has ever touched.
///
/// An item that has moved stock cannot be deleted: the movement is part of the record of
/// what the shop did, and the books never lose that. Retire it instead
/// ([`ItemUpdate::is_active`]) -- it stops being offered in the item picker and its history
/// stays readable.
pub fn delete(conn: &Connection, item_id: i64) -> Result<()> {
    let item = get_by_id(conn, item_id)?;
    let lines = line_count(conn, item_id)?;
    if lines > 0 {
        return Err(BookselfError::validation(format!(
            "item {:?} has {lines} voucher line(s): deleting it would lose the stock history. \
             Mark it inactive instead.",
            item.name
        )));
    }
    conn.execute("DELETE FROM item WHERE id = ?1", [item_id])?;
    editlog::record(
        conn,
        item.company_id,
        editlog::Kind::Item,
        editlog::Action::Deleted,
        &item.name,
        &format!("unit {}", item.unit),
    )?;
    Ok(())
}

/// How many voucher lines mention this item.
pub fn line_count(conn: &Connection, item_id: i64) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM voucher_line WHERE item_id = ?1",
        [item_id],
        |row| row.get(0),
    )?)
}

/// Every item of the company, in name order.
///
/// `active_only` is what an item picker wants: the retired ones stay out of the way but
/// their history stays in the reports.
pub fn list(conn: &Connection, company_id: i64, active_only: bool) -> Result<Vec<Item>> {
    let sql = if active_only {
        format!(
            "{ITEM_SELECT} WHERE company_id = ?1 AND is_active = 1 ORDER BY name COLLATE NOCASE"
        )
    } else {
        format!("{ITEM_SELECT} WHERE company_id = ?1 ORDER BY name COLLATE NOCASE")
    };
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([company_id], map_item)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// The item with this name, if there is one.
pub fn find(conn: &Connection, company_id: i64, name: &str) -> Result<Option<Item>> {
    Ok(conn
        .query_row(
            &format!("{ITEM_SELECT} WHERE company_id = ?1 AND name = ?2 COLLATE NOCASE"),
            params![company_id, name.trim()],
            map_item,
        )
        .optional()?)
}

/// The item with this name, or a not-found error that says so.
pub fn get(conn: &Connection, company_id: i64, name: &str) -> Result<Item> {
    find(conn, company_id, name)?
        .ok_or_else(|| BookselfError::not_found(format!("item {:?} not found", name.trim())))
}

/// The item with this id.
pub fn get_by_id(conn: &Connection, item_id: i64) -> Result<Item> {
    conn.query_row(&format!("{ITEM_SELECT} WHERE id = ?1"), [item_id], map_item)
        .optional()?
        .ok_or_else(|| BookselfError::not_found(format!("item {item_id} not found")))
}

// ---------------------------------------------------------------------------
// quantities and values
// ---------------------------------------------------------------------------

/// What a quantity at a rate is worth, in paise, rounded half-up like every other amount.
///
/// `quantity` is milli-units and `rate` is paise per whole unit, so
/// `value_of(2_500, 1_234)` is 2.5 units at ₹12.34 = ₹30.85 = `3085` paise.
pub fn value_of(quantity: i64, rate: i64) -> i64 {
    let raw = quantity.saturating_mul(rate);
    let sign = if raw < 0 { -1 } else { 1 };
    sign * ((raw.abs() + 500) / 1000)
}

/// A quantity as a person types it, in milli-units: `"2.5"` becomes `2_500`.
///
/// At most three decimals, because that is the precision the stock book keeps; a fourth
/// digit is refused rather than quietly rounded away. A whole unit needs no decimal point
/// and `.5` means half of one. A quantity is never negative here -- which way the goods
/// went is the voucher's business, not the line's.
pub fn parse_quantity(text: &str) -> Result<i64> {
    let text = text.trim();
    if text.is_empty() {
        return Err(BookselfError::validation("a quantity is required"));
    }
    if text.starts_with('-') {
        return Err(BookselfError::validation(
            "a quantity cannot be negative: the voucher type decides which way the goods go",
        ));
    }

    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (text, ""),
    };
    if whole.is_empty() && fraction.is_empty() {
        return Err(BookselfError::validation(
            "a quantity is a number like 2.5 or 12",
        ));
    }
    if !whole.chars().all(|ch| ch.is_ascii_digit())
        || !fraction.chars().all(|ch| ch.is_ascii_digit())
    {
        return Err(BookselfError::validation(
            "a quantity is a number like 2.5 or 12",
        ));
    }
    if fraction.len() > 3 {
        return Err(BookselfError::validation(
            "a quantity has at most three decimals: 2.5 or 2.125, not 2.1255",
        ));
    }

    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().map_err(|_| {
            BookselfError::validation("that quantity is too large for the stock book")
        })?
    };
    let mut thousandths: i64 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().map_err(|_| {
            BookselfError::validation("that quantity is too large for the stock book")
        })?
    };
    for _ in fraction.len()..3 {
        thousandths *= 10;
    }

    whole
        .checked_mul(1_000)
        .and_then(|value| value.checked_add(thousandths))
        .ok_or_else(|| BookselfError::validation("that quantity is too large for the stock book"))
}

/// A quantity as a person reads it: `2.5`, `12`, `0.125`. Trailing zeroes are dropped.
pub fn quantity_text(quantity: i64) -> String {
    let sign = if quantity < 0 { "-" } else { "" };
    let magnitude = quantity.abs();
    let whole = magnitude / 1000;
    let fraction = magnitude % 1000;
    if fraction == 0 {
        return format!("{sign}{whole}");
    }
    let mut text = format!("{sign}{whole}.{fraction:03}");
    while text.ends_with('0') {
        text.pop();
    }
    text
}

// ---------------------------------------------------------------------------
// validation
// ---------------------------------------------------------------------------

fn checked_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(BookselfError::validation("item name cannot be empty"));
    }
    Ok(name)
}

fn checked_unit(unit: &str) -> Result<&str> {
    let unit = unit.trim();
    if unit.is_empty() {
        return Err(BookselfError::validation(
            "a unit is required: pcs, kg, box, litre -- whatever the shop counts in",
        ));
    }
    if unit.chars().count() > 12 {
        return Err(BookselfError::validation(
            "a unit is at most 12 characters, e.g. pcs or kg",
        ));
    }
    Ok(unit)
}

/// An HSN code is 4, 6 or 8 digits -- the three lengths the portal accepts. Blank clears it.
fn checked_hsn(hsn: Option<&str>) -> Result<Option<String>> {
    let Some(hsn) = hsn.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let digits = hsn.chars().all(|c| c.is_ascii_digit());
    if !digits || ![4, 6, 8].contains(&hsn.len()) {
        return Err(BookselfError::validation(format!(
            "HSN {hsn:?} is not a code: 4, 6 or 8 digits, e.g. 8517 or 10063000"
        )));
    }
    Ok(Some(hsn.to_string()))
}

fn checked_rate(rate_bp: i64) -> Result<i64> {
    // The same rule and the same sentence as a bill's: it lives with the list it refuses
    // against, so the item master and the voucher cannot drift apart.
    crate::voucher::checked_gst_rate(rate_bp)
}

/// The reorder level: milli-units, and never negative -- because zero already means "no level",
/// and a level of minus five would be a level nobody could ever be below.
fn checked_reorder(quantity: i64) -> Result<i64> {
    if quantity < 0 {
        return Err(BookselfError::validation(
            "a reorder level cannot be negative: zero is \"no level\"",
        ));
    }
    Ok(quantity)
}

fn checked_quantity(quantity: i64) -> Result<i64> {
    if quantity < 0 {
        return Err(BookselfError::validation(
            "opening stock cannot be negative: that would be a shop starting out owing goods",
        ));
    }
    Ok(quantity)
}

fn checked_paise(value: i64, what: &str) -> Result<i64> {
    if value < 0 {
        return Err(BookselfError::validation(format!(
            "{what} cannot be negative"
        )));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::company;
    use crate::CompanyOptions;

    struct Books {
        _dir: tempfile::TempDir,
        conn: Connection,
        company_id: i64,
    }

    fn books() -> Books {
        let dir = tempfile::tempdir().expect("temp dir");
        let conn = db::init(&dir.path().join("books.db")).expect("books");
        let company = company::create(
            &conn,
            "Test Shop",
            &CompanyOptions {
                fiscal_year_start: Some("2026-04-01".to_string()),
                ..CompanyOptions::default()
            },
        )
        .expect("company");
        Books {
            _dir: dir,
            conn,
            company_id: company.id,
        }
    }

    #[test]
    fn an_item_needs_a_name() {
        let books = books();
        let error = create(&books.conn, books.company_id, &NewItem::new("   ")).expect_err("name");
        assert!(error.to_string().contains("name"), "{error}");
    }

    #[test]
    fn a_duplicate_name_is_refused_however_it_is_capitalised() {
        let books = books();
        create(&books.conn, books.company_id, &NewItem::new("Urad Dal")).expect("item");
        let error = create(&books.conn, books.company_id, &NewItem::new("urad dal"))
            .expect_err("duplicate");
        assert!(error.to_string().contains("already exists"), "{error}");
    }

    #[test]
    fn an_item_comes_with_pieces_and_keeps_the_unit_it_is_given() {
        let books = books();
        let plain = create(&books.conn, books.company_id, &NewItem::new("Soap")).expect("item");
        assert_eq!(plain.unit, "pcs");
        assert_eq!(plain.gst_rate_bp, 0);
        assert_eq!(plain.opening_qty, 0);
        assert!(plain.is_active);

        let mut weighed = NewItem::new("Urad Dal");
        weighed.unit = " kg ";
        let weighed = create(&books.conn, books.company_id, &weighed).expect("item");
        assert_eq!(weighed.unit, "kg");

        let mut no_unit = NewItem::new("Loose Oil");
        no_unit.unit = "   ";
        let error = create(&books.conn, books.company_id, &no_unit).expect_err("unit");
        assert!(error.to_string().contains("unit is required"), "{error}");
    }

    #[test]
    fn an_hsn_code_is_four_six_or_eight_digits_and_can_be_cleared() {
        let books = books();
        let mut item = NewItem::new("Mobile Phone");
        item.hsn = Some("8517");
        let created = create(&books.conn, books.company_id, &item).expect("item");
        assert_eq!(created.hsn.as_deref(), Some("8517"));

        for bad in ["851", "85171", "8517AB", "123456789"] {
            let mut input = NewItem::new("Bad HSN");
            input.hsn = Some(bad);
            assert!(
                create(&books.conn, books.company_id, &input).is_err(),
                "{bad} should be refused"
            );
        }

        // A blank code clears it rather than storing an empty string.
        let cleared = update(
            &books.conn,
            created.id,
            &ItemUpdate {
                hsn: Some("  "),
                ..ItemUpdate::default()
            },
        )
        .expect("cleared");
        assert!(cleared.hsn.is_none());
    }

    #[test]
    fn the_gst_rate_must_be_one_of_the_slabs() {
        let books = books();
        for good in crate::voucher::GST_RATES_BP {
            let name = format!("Item {good}");
            let mut input = NewItem::new(&name);
            input.gst_rate_bp = good;
            create(&books.conn, books.company_id, &input).expect("slab");
        }
        let mut bad = NewItem::new("Odd Rate");
        bad.gst_rate_bp = 700;
        let error = create(&books.conn, books.company_id, &bad).expect_err("7% is not a slab");
        assert!(error.to_string().contains("not a GST rate"), "{error}");
    }

    #[test]
    fn the_opening_stock_is_milli_units_and_is_valued_in_paise() {
        let books = books();
        let mut input = NewItem::new("Urad Dal");
        input.unit = "kg";
        input.opening_qty = 2_500; // 2.5 kg
        input.opening_rate = 1_234; // ₹12.34 a kg
        let item = create(&books.conn, books.company_id, &input).expect("item");

        assert_eq!(item.opening_qty, 2_500);
        assert_eq!(quantity_text(item.opening_qty), "2.5");
        // 2.5 x 1234 = 3085 paise exactly.
        assert_eq!(item.opening_value(), 3_085);
    }

    #[test]
    fn a_value_rounds_half_up_and_keeps_the_sign() {
        // One third of a unit at 1.00 is 0.333 -> rounds to 0.
        assert_eq!(value_of(333, 100), 33);
        // Half a paisa rounds up.
        assert_eq!(value_of(500, 1), 1);
        assert_eq!(value_of(499, 1), 0);
        // Outward movements carry their sign through.
        assert_eq!(value_of(-2_500, 1_234), -3_085);
    }

    #[test]
    fn a_quantity_is_read_the_way_a_person_types_it() {
        assert_eq!(parse_quantity("2.5").expect("2.5"), 2_500);
        assert_eq!(parse_quantity(" 12 ").expect("12"), 12_000);
        assert_eq!(parse_quantity("0.125").expect("0.125"), 125);
        assert_eq!(parse_quantity(".5").expect(".5"), 500);
        assert_eq!(parse_quantity("0").expect("0"), 0);
        assert_eq!(parse_quantity("7.").expect("7."), 7_000);
    }

    #[test]
    fn a_quantity_that_is_not_a_number_is_refused() {
        for bad in ["", "  ", "two", "-1", "1.2345", "2..5", "2,5"] {
            assert!(parse_quantity(bad).is_err(), "{bad:?} was accepted");
        }
    }

    #[test]
    fn quantities_read_the_way_a_person_writes_them() {
        assert_eq!(quantity_text(12_000), "12");
        assert_eq!(quantity_text(2_500), "2.5");
        assert_eq!(quantity_text(2_050), "2.05");
        assert_eq!(quantity_text(125), "0.125");
        assert_eq!(quantity_text(0), "0");
        assert_eq!(quantity_text(-2_500), "-2.5");
    }

    #[test]
    fn a_negative_opening_stock_is_refused() {
        let books = books();
        let mut input = NewItem::new("Odd Start");
        input.opening_qty = -1_000;
        let error = create(&books.conn, books.company_id, &input).expect_err("negative");
        assert!(error.to_string().contains("cannot be negative"), "{error}");
    }

    #[test]
    fn an_item_can_be_renamed_rereated_and_retired() {
        let books = books();
        let item = create(&books.conn, books.company_id, &NewItem::new("Soap")).expect("item");

        let renamed = update(
            &books.conn,
            item.id,
            &ItemUpdate {
                name: Some("Bathing Soap"),
                unit: Some("box"),
                gst_rate_bp: Some(1800),
                is_active: Some(false),
                ..ItemUpdate::default()
            },
        )
        .expect("update");
        assert_eq!(renamed.name, "Bathing Soap");
        assert_eq!(renamed.unit, "box");
        assert_eq!(renamed.gst_rate_bp, 1800);
        assert!(!renamed.is_active);

        // A retired item is out of the picker but still on the shelf for the reports.
        let picker = list(&books.conn, books.company_id, true).expect("list");
        assert!(picker.is_empty());
        let all = list(&books.conn, books.company_id, false).expect("list");
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn an_item_nobody_has_used_can_be_deleted() {
        let books = books();
        let item = create(&books.conn, books.company_id, &NewItem::new("Soap")).expect("item");
        assert_eq!(line_count(&books.conn, item.id).expect("count"), 0);
        delete(&books.conn, item.id).expect("delete");
        assert!(get_by_id(&books.conn, item.id).is_err());
        assert!(delete(&books.conn, item.id).is_err());
    }

    #[test]
    fn listing_is_in_name_order_and_belongs_to_one_company() {
        let books = books();
        for name in ["Urad Dal", "apple", "Soap"] {
            create(&books.conn, books.company_id, &NewItem::new(name)).expect("item");
        }
        let names: Vec<String> = list(&books.conn, books.company_id, false)
            .expect("list")
            .into_iter()
            .map(|item| item.name)
            .collect();
        assert_eq!(names, vec!["apple", "Soap", "Urad Dal"]);

        // Another company sees none of them.
        assert!(list(&books.conn, books.company_id + 1, false)
            .expect("list")
            .is_empty());
    }

    #[test]
    fn a_books_file_from_before_the_items_opens_and_gains_the_tables() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("books.db");
        let conn = db::init(&path).expect("books");
        // Wind the file back to look like a 0.6.0 books file: no items, no lines, v3.
        conn.execute_batch("DROP TABLE voucher_line; DROP TABLE item; PRAGMA user_version = 3;")
            .expect("wind back");
        drop(conn);

        let conn = db::init(&path).expect("reopen");
        let version: i32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("version");
        assert_eq!(version, db::SCHEMA_VERSION);
        assert!(crate::db::table_exists(&conn, "item").expect("item"));
        assert!(crate::db::table_exists(&conn, "voucher_line").expect("lines"));
        // And it is usable: an item can be created in the carried-forward file.
        let company =
            company::create(&conn, "Old Shop", &CompanyOptions::default()).expect("company");
        create(&conn, company.id, &NewItem::new("Soap")).expect("item");
    }
}
