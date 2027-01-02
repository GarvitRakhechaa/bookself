//! Stock — the second book.
//!
//! Selling something moves goods out of the shop. It does **not** post a cost of goods
//! sold journal: the ledger book and the stock book stay apart on purpose (see
//! `docs/inventory-scope.md`). A voucher carries ledger lines that balance, and
//! optionally item lines that add up to its taxable value. This module owns those item
//! lines and the one rule that keeps them honest:
//!
//! > the item lines of a voucher add up to exactly the taxable value it posted.
//!
//! Nothing is cached and nothing is stored twice. What is on the shelf is derived by
//! replaying the item lines in date order, so the stock book can never disagree with the
//! vouchers it came from -- cancel a voucher and the goods go back, un-void it and they
//! leave again.
//!
//! Valuation is a moving weighted average: an inward line brings its own rate in, an
//! outward line leaves at the average of what is on the shelf. A shop is allowed to run
//! short -- a bag of rice is often sold before the bill arrives -- so the quantity may go
//! negative while the value sits at zero, and the next bill that fills the hole sets a
//! fresh rate for whatever is left over.

use crate::error::{BookselfError, Result};
use crate::items;
use crate::models::{Company, Item, VoucherType};
use rusqlite::Connection;

/// Which voucher lines the stock book replays.
///
/// Not every line is a move: an **order** asks for goods and moves none, and a **challan** that
/// a bill has billed has handed its movement over to that bill, so the goods are not taken off
/// the shelf twice (`docs/order-scope.md`, decisions 2 and 4). A cancelled voucher moves
/// nothing, as it always did. A **stock journal** moves goods like a bill does and posts no
/// money at all, so it is replayed here with everything else (m113).
pub(crate) const STOCK_MOVES: &str = "v.cancelled_at IS NULL \
     AND v.voucher_type IN ('sale','purchase','credit_note','debit_note','delivery_challan', \
                            'stock_journal') \
     AND (v.voucher_type <> 'delivery_challan' OR v.billed_as IS NULL)";

/// Which way the goods move on one voucher. The voucher type decides it, never the line:
/// a sale always takes goods out, a purchase always brings them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    In,
    Out,
}

/// One item line as the caller writes it: a **positive** quantity and a rate.
///
/// The direction comes from the voucher, so the same line reads "2.5 kg" on a sale and
/// on a purchase; only the sign stored in `voucher_line` differs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLine<'a> {
    /// The item's name, matched however it is capitalised.
    pub item: &'a str,
    /// Milli-units, always positive. `2_500` is 2.5 of whatever the unit says.
    pub quantity: i64,
    /// Paise per whole unit.
    pub rate: i64,
}

impl<'a> NewLine<'a> {
    /// A line of `quantity` milli-units at `rate` paise a unit.
    pub fn new(item: &'a str, quantity: i64, rate: i64) -> Self {
        Self {
            item,
            quantity,
            rate,
        }
    }
}

/// A line that has been checked, resolved to an item id and signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedLine {
    pub item_id: i64,
    /// Signed milli-units: positive is inward, negative is outward.
    pub quantity: i64,
    /// Paise per whole unit, in the money the bill is written in.
    pub rate: i64,
    /// Paise, always positive, rounded half-up, in the money the bill is written in.
    pub amount: i64,
    /// The same two figures in rupees. Zero on a bill written in rupees, where the two pairs
    /// are the same numbers and carrying both would be a way to disagree with itself
    /// (docs/forex-scope.md, F2).
    pub base_rate: i64,
    pub base_amount: i64,
}

/// The item lines of one voucher, ready to be written.
#[derive(Debug, Clone, Default)]
pub struct ItemLines {
    /// What the lines add up to, in paise.
    pub total: i64,
    pub rows: Vec<PreparedLine>,
}

impl ItemLines {
    /// True when this voucher carries no invoice detail.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The taxable value this voucher should post.
    ///
    /// With no item lines the caller's figure stands on its own -- a bill can be a lump
    /// sum, and every voucher posted before items existed still posts. With item lines
    /// the two figures have to agree: the invoice detail and the ledger must say the same
    /// number, or one of them is a typo and the stock book would drift by that much.
    pub fn taxable(&self, stated: i64) -> Result<i64> {
        if self.rows.is_empty() {
            return Ok(stated);
        }
        if stated != self.total {
            return Err(BookselfError::validation(format!(
                "the item lines add up to {} but the voucher says {}. Make them agree before \
                 posting: the invoice detail and the ledger are the same bill.",
                crate::money::format_amount(self.total),
                crate::money::format_amount(stated)
            )));
        }
        Ok(self.total)
    }
}

/// Check and sign the lines of one voucher, summing what they are worth.
///
/// Every line is refused unless the item exists, is still active, has not already
/// appeared on this voucher, and carries a positive quantity at a non-negative rate.
pub fn prepare(
    conn: &Connection,
    company: &Company,
    lines: &[NewLine<'_>],
    flow: Flow,
) -> Result<ItemLines> {
    let mut out = ItemLines::default();
    let mut seen: Vec<i64> = Vec::with_capacity(lines.len());

    for line in lines {
        if line.quantity <= 0 {
            return Err(BookselfError::validation(
                "every item line needs a quantity greater than zero; the voucher type decides \
                 which way the goods go",
            ));
        }
        if line.rate < 0 {
            return Err(BookselfError::validation("an item rate cannot be negative"));
        }

        let item = items::get(conn, company.id, line.item)?;
        let name = item.name.as_str();
        if !item.is_active {
            return Err(BookselfError::validation(format!(
                "item {name:?} is retired, so it cannot be billed; un-retire it in the item \
                 master or pick another item"
            )));
        }
        if seen.contains(&item.id) {
            return Err(BookselfError::validation(format!(
                "item {name:?} appears twice on this voucher; add the quantities into one line"
            )));
        }
        seen.push(item.id);

        let amount = items::value_of(line.quantity, line.rate);
        let quantity = match flow {
            Flow::In => line.quantity,
            Flow::Out => -line.quantity,
        };
        out.total += amount;
        out.rows.push(PreparedLine {
            base_rate: 0,
            base_amount: 0,
            item_id: item.id,
            quantity,
            rate: line.rate,
            amount,
        });
    }

    Ok(out)
}

/// One line of a stock journal: a **signed** quantity, and the rate it is valued at.
///
/// A stock journal is the one voucher whose lines carry their own direction -- goods in on one
/// line and goods out on another, in the same voucher -- so the sign is on the line, not on the
/// voucher (m113). The rate is the shelf's own moving average, worked out by the engine at the
/// moment of posting: a shopkeeper writing off a broken bag does not set a price, and a price
/// typed by hand would be a second way of valuing goods the books have already valued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedLine<'a> {
    /// The item's name, matched however it is capitalised.
    pub item: &'a str,
    /// Milli-units: positive brings goods in, negative takes them out. Never zero.
    pub quantity: i64,
    /// Paise per whole unit. `None` is the usual case and means "value it at the shelf's
    /// average"; `Some` is for the vouchers file, which brings back a journal that was valued
    /// once and must not be valued at today's average instead.
    pub rate: Option<i64>,
}

/// Check and sign the lines of a stock journal, summing what they are worth.
///
/// The rules are [`prepare`]'s, read the other way round: the item has to exist, be active and
/// appear once, and the quantity has to be a number -- but each line says its own direction,
/// and no rate is asked for. `total` is what the lines are worth with both directions added
/// up, which is a figure no bill reads: a journal has no single value.
pub fn prepare_signed(
    conn: &Connection,
    company: &Company,
    lines: &[SignedLine<'_>],
) -> Result<ItemLines> {
    let mut out = ItemLines::default();
    let mut seen: Vec<i64> = Vec::with_capacity(lines.len());

    for line in lines {
        if line.quantity == 0 {
            return Err(BookselfError::validation(
                "a stock journal line needs a quantity: positive brings goods in, negative \
                 takes them out",
            ));
        }
        if matches!(line.rate, Some(rate) if rate < 0) {
            return Err(BookselfError::validation("an item rate cannot be negative"));
        }

        let item = items::get(conn, company.id, line.item)?;
        let name = item.name.as_str();
        if !item.is_active {
            return Err(BookselfError::validation(format!(
                "item {name:?} is retired, so it cannot be journaled; un-retire it in the item \
                 master or pick another item"
            )));
        }
        if seen.contains(&item.id) {
            return Err(BookselfError::validation(format!(
                "item {name:?} appears twice on this voucher; add the quantities into one line"
            )));
        }
        seen.push(item.id);

        // What the shelf is worth a unit, read where it stands. A short shelf has nothing to
        // value, and `average_rate` says zero rather than inventing a rate. A rate that came in
        // with the line -- only ever from the vouchers file -- is what the first posting said,
        // and is not looked up again.
        let mut rate = position(conn, item.id)?.average_rate();
        if let Some(given) = line.rate {
            rate = given;
        }
        let amount = items::value_of(line.quantity.abs(), rate);
        out.total += amount;
        out.rows.push(PreparedLine {
            base_rate: 0,
            base_amount: 0,
            item_id: item.id,
            quantity: line.quantity,
            rate,
            amount,
        });
    }

    Ok(out)
}

/// The item lines of one voucher, in the order they were written.
pub fn lines_of(conn: &Connection, voucher_id: i64) -> Result<Vec<ItemLine>> {
    let mut stmt = conn.prepare(
        "SELECT l.item_id, i.name, i.unit, l.quantity, l.rate, l.amount,
                CASE WHEN l.base_rate <> 0 THEN l.base_rate ELSE l.rate END,
                CASE WHEN l.base_amount <> 0 THEN l.base_amount ELSE l.amount END
         FROM voucher_line l JOIN item i ON i.id = l.item_id
         WHERE l.voucher_id = ?1 ORDER BY l.position, l.id",
    )?;
    let rows = stmt.query_map([voucher_id], |row| {
        Ok(ItemLine {
            item_id: row.get(0)?,
            item_name: row.get(1)?,
            unit: row.get(2)?,
            quantity: row.get(3)?,
            rate: row.get(4)?,
            amount: row.get(5)?,
            base_rate: row.get(6)?,
            base_amount: row.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// One stock journal as paper: the voucher's own heading and the goods it moved, signed.
///
/// This is what the journal prints. It carries no party and no tax figure because the
/// journal has neither: a shop handing this sheet to its accountant is showing stock
/// that moved, in and out, at the shelf's own rates.
#[derive(Debug)]
pub struct StockJournalPaper {
    pub shop_name: String,
    pub gstin: Option<String>,
    pub date: String,
    pub number: String,
    pub narration: String,
    pub lines: Vec<ItemLine>,
}

/// Build the paper of one stock journal, by voucher id, for this company.
///
/// A cancelled journal has no paper: cancelling already put the goods back, and a sheet
/// saying they moved would be a second, false count. Anything that is not a stock
/// journal is refused by name, the way a bill refuses a payment voucher.
pub fn journal_paper(
    conn: &Connection,
    company: &Company,
    voucher_id: i64,
) -> Result<StockJournalPaper> {
    let mut stmt = conn.prepare(
        "SELECT date, number, narration, voucher_type, cancelled_at
         FROM voucher WHERE id = ?1 AND company_id = ?2",
    )?;
    let found = stmt.query_row([voucher_id, company.id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, Option<String>>(4)?,
        ))
    });
    let (date, number, narration, voucher_type, cancelled_at) = match found {
        Ok(parts) => parts,
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            return Err(BookselfError::validation(format!(
                "voucher {voucher_id} was not found in these books"
            )));
        }
        Err(error) => return Err(error.into()),
    };
    if voucher_type != VoucherType::StockJournal.as_str() {
        return Err(BookselfError::validation(format!(
            "voucher {number} is not a stock journal, so it has no stock journal paper"
        )));
    }
    if cancelled_at.is_some() {
        return Err(BookselfError::validation(format!(
            "stock journal {number} is cancelled, so it has no paper to print"
        )));
    }
    let lines = lines_of(conn, voucher_id)?;
    if lines.is_empty() {
        return Err(BookselfError::validation(format!(
            "stock journal {number} carries no goods, so there is nothing to print"
        )));
    }
    Ok(StockJournalPaper {
        shop_name: company.name.clone(),
        gstin: company.gstin.clone(),
        date,
        number,
        narration,
        lines,
    })
}

/// One item line read as a movement through the stock book, with the voucher behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Movement {
    pub voucher_id: i64,
    /// ISO date of the voucher.
    pub date: String,
    pub voucher_type: String,
    pub number: String,
    pub narration: String,
    /// Signed milli-units: positive is inward, negative is outward.
    pub quantity: i64,
    /// Paise per whole unit.
    pub rate: i64,
    /// Paise, always positive.
    pub amount: i64,
}

/// Every live move of one item, oldest first.
///
/// This is the item's side of the books: the same walk [`position`] replays, but handed
/// back line by line so a statement can show it.
pub fn movements(conn: &Connection, item_id: i64) -> Result<Vec<Movement>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT v.id, v.date, v.voucher_type, v.number, v.narration, l.quantity,
                    CASE WHEN l.base_rate <> 0 THEN l.base_rate ELSE l.rate END,
                    CASE WHEN l.base_amount <> 0 THEN l.base_amount ELSE l.amount END
             FROM voucher_line l JOIN voucher v ON v.id = l.voucher_id
             WHERE l.item_id = ?1 AND {STOCK_MOVES}
             ORDER BY v.date, v.id, l.position, l.id"
    ))?;
    let rows = stmt.query_map([item_id], |row| {
        Ok(Movement {
            voucher_id: row.get(0)?,
            date: row.get(1)?,
            voucher_type: row.get(2)?,
            number: row.get(3)?,
            narration: row.get(4)?,
            quantity: row.get(5)?,
            rate: row.get(6)?,
            amount: row.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// One item line read back, with the item's name and unit for the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemLine {
    pub item_id: i64,
    pub item_name: String,
    pub unit: String,
    /// Signed milli-units.
    pub quantity: i64,
    /// Paise per whole unit, in the money the bill was written in.
    pub rate: i64,
    /// Paise, in the money the bill was written in.
    pub amount: i64,
    /// The same two figures in rupees -- what the shelf, the item ledger and every report
    /// read. On a bill written in rupees they are the figures above, to the paisa
    /// (docs/forex-scope.md, F2).
    pub base_rate: i64,
    pub base_amount: i64,
}

/// Where one item stands: what came in, what went out, and what that leaves on the shelf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    pub item_id: i64,
    pub item_name: String,
    pub unit: String,
    /// Milli-units the shop started with.
    pub opening_qty: i64,
    /// Milli-units that came in.
    pub in_qty: i64,
    /// Milli-units that went out.
    pub out_qty: i64,
    /// Closing milli-units, signed: negative means the shop is short.
    pub qty: i64,
    /// What the closing quantity is worth, in paise. Never negative.
    pub value: i64,
}

impl Position {
    /// True when more has gone out than came in.
    pub fn is_short(&self) -> bool {
        self.qty < 0
    }

    /// The closing quantity at a rate close enough for a screen, in paise per unit.
    /// Zero while the shelf is short: there is nothing there to value.
    pub fn average_rate(&self) -> i64 {
        if self.qty <= 0 {
            return 0;
        }
        share(self.value, 1_000, self.qty)
    }
}

/// One item's position, replayed from its live voucher lines in date order.
pub fn position(conn: &Connection, item_id: i64) -> Result<Position> {
    let item = items::get_by_id(conn, item_id)?;
    let mut stmt = conn.prepare(&format!(
        "SELECT l.quantity,
                CASE WHEN l.base_amount <> 0 THEN l.base_amount ELSE l.amount END
             FROM voucher_line l JOIN voucher v ON v.id = l.voucher_id
             WHERE l.item_id = ?1 AND {STOCK_MOVES}
             ORDER BY v.date, v.id, l.position, l.id"
    ))?;
    let moves = stmt
        .query_map([item_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(replay(&item, &moves))
}

/// Every item of the company with its position, in name order.
///
/// One pass over the item lines rather than one query per item, because the stock screen
/// asks for this again whenever the books change.
pub fn positions(conn: &Connection, company_id: i64, active_only: bool) -> Result<Vec<Position>> {
    let items_list = items::list(conn, company_id, active_only)?;

    let mut moves: std::collections::HashMap<i64, Vec<(i64, i64)>> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn.prepare(&format!(
            "SELECT l.item_id, l.quantity,
                    CASE WHEN l.base_amount <> 0 THEN l.base_amount ELSE l.amount END
                 FROM voucher_line l
                 JOIN voucher v ON v.id = l.voucher_id
                 JOIN item i ON i.id = l.item_id
                 WHERE i.company_id = ?1 AND {STOCK_MOVES}
                 ORDER BY v.date, v.id, l.position, l.id"
        ))?;
        let rows = stmt.query_map([company_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (item_id, quantity, amount) = row?;
            moves.entry(item_id).or_default().push((quantity, amount));
        }
    }

    let mut out = Vec::with_capacity(items_list.len());
    for item in &items_list {
        let empty: &[(i64, i64)] = &[];
        out.push(replay(
            item,
            moves.get(&item.id).map(Vec::as_slice).unwrap_or(empty),
        ));
    }
    Ok(out)
}

/// Notes the screen should show after a voucher with item lines is posted.
///
/// A shop that has sold more than it had is told, not stopped: the goods may be on the
/// counter on credit from the supplier, and refusing the bill would refuse the sale.
pub fn shortfalls(conn: &Connection, lines: &[PreparedLine]) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    for line in lines.iter().filter(|line| line.quantity < 0) {
        let position = position(conn, line.item_id)?;
        if position.qty < 0 {
            let name = position.item_name.as_str();
            let quantity = items::quantity_text(-position.qty);
            let unit = position.unit.as_str();
            notes.push(format!(
                "{name} is short by {quantity} {unit} — the stock is allowed to go negative and \
                 will be filled by the next purchase"
            ));
        }
    }
    Ok(notes)
}

/// The running state of one item while its moves are replayed.
///
/// This is the valuation rule itself, written once. [`position`] replays with it, and the
/// item ledger report walks with it, so a month's statement and the item's closing figure
/// cannot be computed two different ways.
///
/// The rule is short: an inward line adds its value while the shelf is not short; an
/// outward line takes value out at the average of the shelf; and a line that crosses zero
/// only carries value for the part that stays above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stepper {
    qty: i64,
    value: i64,
}

impl Stepper {
    /// A stepper starting where the item's opening stock starts.
    pub fn for_item(item: &Item) -> Self {
        Self {
            qty: item.opening_qty,
            value: items::value_of(item.opening_qty, item.opening_rate),
        }
    }

    /// Take one move: a signed quantity and the paise its line was worth.
    pub fn step(&mut self, quantity: i64, amount: i64) {
        if quantity > 0 {
            let before = self.qty;
            self.qty += quantity;
            self.value = if self.qty <= 0 {
                // The bill only filled the hole; nothing is on the shelf to value yet.
                0
            } else if before >= 0 {
                self.value + amount
            } else {
                // Part of this bill filled the hole. Only the rest is stock, and it is
                // worth its share of the bill.
                share(amount, self.qty, quantity)
            };
        } else if quantity < 0 {
            let out = -quantity;
            let before = self.qty;
            self.qty -= out;
            self.value = if before <= 0 {
                // There was nothing to take out, so there was nothing to take out of value.
                0
            } else if self.qty >= 0 {
                self.value - share(self.value, out, before)
            } else {
                // Everything on the shelf went out, and then some.
                0
            };
        }
    }

    /// Closing milli-units, signed.
    pub fn qty(&self) -> i64 {
        self.qty
    }

    /// What the closing quantity is worth, in paise. Never negative.
    pub fn value(&self) -> i64 {
        self.value
    }

    /// True when more has gone out than came in.
    pub fn is_short(&self) -> bool {
        self.qty < 0
    }
}

/// Replay one item's moves and say where it ends up.
fn replay(item: &Item, moves: &[(i64, i64)]) -> Position {
    let mut stepper = Stepper::for_item(item);
    let mut in_qty = 0;
    let mut out_qty = 0;

    for &(quantity, amount) in moves {
        stepper.step(quantity, amount);
        if quantity > 0 {
            in_qty += quantity;
        } else {
            out_qty += -quantity;
        }
    }

    Position {
        item_id: item.id,
        item_name: item.name.clone(),
        unit: item.unit.clone(),
        opening_qty: item.opening_qty,
        in_qty,
        out_qty,
        qty: stepper.qty(),
        value: stepper.value(),
    }
}

/// `part` of `whole`, in paise, rounded half-up.
///
/// Used to carry value in and out at the average, and to give a part-filled shortfall
/// only the share of the bill it deserves. Integer maths throughout: no float ever
/// touches a paise.
fn share(value: i64, part: i64, whole: i64) -> i64 {
    if value == 0 || part == 0 || whole <= 0 {
        return 0;
    }
    let numerator = i128::from(value) * i128::from(part);
    let denominator = i128::from(whole);
    ((numerator + denominator / 2) / denominator) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::company;
    use crate::db;
    use crate::items::NewItem;
    use crate::items::{create as create_item, get as get_item, update as update_item, ItemUpdate};
    use crate::voucher::{self, PurchaseInput, SaleInput};
    use crate::CompanyOptions;

    struct Books {
        _dir: tempfile::TempDir,
        conn: Connection,
        company: Company,
    }

    fn books() -> Books {
        let dir = tempfile::tempdir().expect("temp dir");
        let conn = db::init(&dir.path().join("books.db")).expect("books");
        let company = company::create(
            &conn,
            "Test Shop",
            &CompanyOptions {
                fiscal_year_start: Some("2026-04-01".to_string()),
                state_code: Some("08".to_string()),
                ..CompanyOptions::default()
            },
        )
        .expect("company");
        Books {
            _dir: dir,
            conn,
            company,
        }
    }

    /// An item with an opening stock, so the tests can start from a shelf that is not empty.
    fn item(books: &Books, name: &str, opening_qty: i64, opening_rate: i64) -> Item {
        create_item(
            &books.conn,
            books.company.id,
            &NewItem {
                opening_qty,
                opening_rate,
                ..NewItem::new(name)
            },
        )
        .expect("item")
    }

    fn sale(books: &Books, taxable: i64, lines: &[NewLine<'_>]) -> Result<voucher::Posted> {
        voucher::sale_with_items(
            &books.conn,
            &books.company,
            &SaleInput {
                party: "Ram Traders",
                taxable,
                ..SaleInput::default()
            },
            lines,
        )
    }

    fn purchase(books: &Books, taxable: i64, lines: &[NewLine<'_>]) -> Result<voucher::Posted> {
        voucher::purchase_with_items(
            &books.conn,
            &books.company,
            &PurchaseInput {
                supplier: "Sharma Wholesale",
                taxable,
                ..PurchaseInput::default()
            },
            lines,
        )
    }

    #[test]
    fn a_sale_writes_its_item_lines_outwards() {
        let books = books();
        item(&books, "Urad Dal", 0, 0);

        let posted =
            sale(&books, 30_000, &[NewLine::new("Urad Dal", 2_500, 12_000)]).expect("sale");
        let lines = lines_of(&books.conn, posted.voucher.id).expect("lines");

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].item_name, "Urad Dal");
        assert_eq!(lines[0].quantity, -2_500, "a sale takes goods out");
        assert_eq!(lines[0].rate, 12_000);
        assert_eq!(lines[0].amount, 30_000);
    }

    #[test]
    fn a_purchase_brings_the_goods_in() {
        let books = books();
        item(&books, "Urad Dal", 0, 0);

        let posted =
            purchase(&books, 30_000, &[NewLine::new("Urad Dal", 2_500, 12_000)]).expect("purchase");
        let lines = lines_of(&books.conn, posted.voucher.id).expect("lines");

        assert_eq!(lines[0].quantity, 2_500, "a purchase brings goods in");
    }

    #[test]
    fn the_item_lines_have_to_add_up_to_the_taxable() {
        let books = books();
        item(&books, "Urad Dal", 0, 0);

        // 2.5 kg at ₹120 is ₹300, not ₹299.99.
        let error = sale(&books, 29_999, &[NewLine::new("Urad Dal", 2_500, 12_000)])
            .expect_err("the detail and the ledger disagree");
        assert!(error.to_string().contains("add up to"), "{error}");
        assert_eq!(
            voucher::count(&books.conn, books.company.id).expect("count"),
            0
        );
    }

    #[test]
    fn an_unknown_item_is_refused() {
        let books = books();
        let error = sale(&books, 10_000, &[NewLine::new("Ghost", 1_000, 10_000)])
            .expect_err("no such item");
        assert!(error.to_string().contains("not found"), "{error}");
        assert_eq!(
            voucher::count(&books.conn, books.company.id).expect("count"),
            0
        );
    }

    #[test]
    fn a_retired_item_is_refused() {
        let books = books();
        let soap = item(&books, "Soap", 0, 0);
        update_item(
            &books.conn,
            soap.id,
            &ItemUpdate {
                is_active: Some(false),
                ..ItemUpdate::default()
            },
        )
        .expect("retire");

        let error =
            sale(&books, 10_000, &[NewLine::new("Soap", 1_000, 10_000)]).expect_err("retired");
        assert!(error.to_string().contains("retired"), "{error}");
    }

    #[test]
    fn a_line_without_a_quantity_is_refused() {
        let books = books();
        item(&books, "Urad Dal", 0, 0);

        for bad in [0, -2_500] {
            let error = sale(&books, 30_000, &[NewLine::new("Urad Dal", bad, 12_000)])
                .expect_err("quantity");
            assert!(error.to_string().contains("greater than zero"), "{error}");
        }
    }

    #[test]
    fn a_line_rate_cannot_be_negative() {
        let books = books();
        item(&books, "Urad Dal", 0, 0);
        let error = sale(&books, 30_000, &[NewLine::new("Urad Dal", 2_500, -1)]).expect_err("rate");
        assert!(error.to_string().contains("cannot be negative"), "{error}");
    }

    #[test]
    fn the_same_item_twice_on_one_voucher_is_refused() {
        let books = books();
        item(&books, "Urad Dal", 0, 0);
        let error = sale(
            &books,
            30_000,
            &[
                NewLine::new("Urad Dal", 1_000, 12_000),
                NewLine::new("Urad Dal", 1_500, 12_000),
            ],
        )
        .expect_err("twice");
        assert!(error.to_string().contains("twice"), "{error}");
    }

    #[test]
    fn a_bill_nobody_itemised_still_posts() {
        let books = books();
        item(&books, "Urad Dal", 5_000, 10_000);

        let posted = sale(&books, 50_000, &[]).expect("a lump-sum sale still posts");
        assert!(lines_of(&books.conn, posted.voucher.id)
            .expect("lines")
            .is_empty());

        let position = position(
            &books.conn,
            get_item(&books.conn, books.company.id, "Urad Dal")
                .expect("item")
                .id,
        )
        .expect("position");
        assert_eq!(position.qty, 5_000, "no item lines, no movement");
        assert_eq!(position.value, 50_000);
    }

    #[test]
    fn the_value_follows_a_moving_average() {
        let books = books();
        item(&books, "Rice", 0, 0);

        purchase(&books, 100_000, &[NewLine::new("Rice", 10_000, 10_000)]).expect("10 at 100");
        purchase(&books, 200_000, &[NewLine::new("Rice", 10_000, 20_000)]).expect("10 at 200");
        let rice = get_item(&books.conn, books.company.id, "Rice").expect("item");

        let after_buys = position(&books.conn, rice.id).expect("position");
        assert_eq!(after_buys.qty, 20_000);
        assert_eq!(after_buys.value, 300_000, "the two bills together");
        assert_eq!(after_buys.average_rate(), 15_000, "₹150 a unit");

        // Selling at a different price does not move the average: the cost of what left
        // is the average of what was on the shelf.
        sale(&books, 250_000, &[NewLine::new("Rice", 10_000, 25_000)]).expect("sale");

        let after_sale = position(&books.conn, rice.id).expect("position");
        assert_eq!(after_sale.qty, 10_000);
        assert_eq!(after_sale.value, 150_000);
        assert_eq!(after_sale.in_qty, 20_000);
        assert_eq!(after_sale.out_qty, 10_000);
    }

    #[test]
    fn selling_short_is_allowed_and_the_shop_is_told() {
        let books = books();
        item(&books, "Rice", 5_000, 10_000);

        let posted = sale(&books, 96_000, &[NewLine::new("Rice", 8_000, 12_000)])
            .expect("a shop may sell more than it had");
        assert!(
            posted.notes.iter().any(|note| note.contains("short by 3")),
            "{:?}",
            posted.notes
        );

        let rice = get_item(&books.conn, books.company.id, "Rice").expect("item");
        let position = position(&books.conn, rice.id).expect("position");
        assert_eq!(position.qty, -3_000);
        assert!(position.is_short());
        assert_eq!(position.value, 0, "there is nothing there to value");
    }

    #[test]
    fn stock_coming_back_fills_the_hole_before_it_carries_value() {
        let books = books();
        item(&books, "Rice", 5_000, 10_000);
        sale(&books, 96_000, &[NewLine::new("Rice", 8_000, 12_000)]).expect("short sale");

        // Ten units at ₹20: three of them just fill the hole, the other seven are stock
        // and carry seven tenths of the bill.
        purchase(&books, 20_000, &[NewLine::new("Rice", 10_000, 2_000)]).expect("bill arrives");

        let rice = get_item(&books.conn, books.company.id, "Rice").expect("item");
        let position = position(&books.conn, rice.id).expect("position");
        assert_eq!(position.qty, 7_000);
        assert_eq!(position.value, 14_000, "seven tenths of the 200 rupee bill");
    }

    #[test]
    fn a_cancelled_voucher_does_not_move_stock() {
        let books = books();
        item(&books, "Rice", 10_000, 10_000);

        let posted = sale(&books, 40_000, &[NewLine::new("Rice", 4_000, 10_000)]).expect("sale");
        let rice = get_item(&books.conn, books.company.id, "Rice").expect("item");
        assert_eq!(position(&books.conn, rice.id).expect("position").qty, 6_000);

        voucher::cancel(&books.conn, posted.voucher.id, "wrong party").expect("cancel");

        let after = position(&books.conn, rice.id).expect("position");
        assert_eq!(after.qty, 10_000, "the goods never left");
        assert_eq!(after.value, 100_000);
    }

    #[test]
    fn a_credit_note_puts_the_goods_back() {
        let books = books();
        item(&books, "Rice", 10_000, 10_000);

        sale(&books, 48_000, &[NewLine::new("Rice", 4_000, 12_000)]).expect("sale");
        voucher::credit_note(
            &books.conn,
            &books.company,
            &SaleInput {
                party: "Ram Traders",
                taxable: 48_000,
                ..SaleInput::default()
            },
        )
        .expect("note without lines still posts");

        let rice = get_item(&books.conn, books.company.id, "Rice").expect("item");
        let after_sale = position(&books.conn, rice.id).expect("position");
        assert_eq!(after_sale.qty, 6_000);

        voucher::credit_note_with_items(
            &books.conn,
            &books.company,
            &SaleInput {
                party: "Ram Traders",
                taxable: 48_000,
                ..SaleInput::default()
            },
            &[NewLine::new("Rice", 4_000, 12_000)],
        )
        .expect("credit note");

        let back = position(&books.conn, rice.id).expect("position");
        assert_eq!(back.qty, 10_000, "the four units came back");
        assert_eq!(back.value, 108_000, "valued at the rate they returned at");
    }

    #[test]
    fn a_debit_note_takes_the_goods_out() {
        let books = books();
        item(&books, "Rice", 0, 0);
        purchase(&books, 100_000, &[NewLine::new("Rice", 10_000, 10_000)]).expect("purchase");

        voucher::debit_note_with_items(
            &books.conn,
            &books.company,
            &PurchaseInput {
                supplier: "Sharma Wholesale",
                taxable: 30_000,
                ..PurchaseInput::default()
            },
            &[NewLine::new("Rice", 3_000, 10_000)],
        )
        .expect("purchase return");

        let rice = get_item(&books.conn, books.company.id, "Rice").expect("item");
        let position = position(&books.conn, rice.id).expect("position");
        assert_eq!(position.qty, 7_000);
        assert_eq!(position.value, 70_000);
    }

    #[test]
    fn the_amount_on_a_line_rounds_half_up() {
        let books = books();
        item(&books, "Sugar", 0, 0);

        // 1.5 kg at 33 paise a kg is 49.5 paise, which is 50.
        let posted = sale(&books, 50, &[NewLine::new("Sugar", 1_500, 33)]).expect("sale");
        let lines = lines_of(&books.conn, posted.voucher.id).expect("lines");
        assert_eq!(lines[0].amount, 50);
    }

    #[test]
    fn lines_come_back_in_the_order_they_were_written() {
        let books = books();
        item(&books, "Rice", 0, 0);
        item(&books, "Sugar", 0, 0);

        let posted = sale(
            &books,
            40_000,
            &[
                NewLine::new("Sugar", 2_000, 10_000),
                NewLine::new("Rice", 2_000, 10_000),
            ],
        )
        .expect("sale");
        let names: Vec<String> = lines_of(&books.conn, posted.voucher.id)
            .expect("lines")
            .into_iter()
            .map(|line| line.item_name)
            .collect();
        assert_eq!(names, vec!["Sugar", "Rice"]);
    }

    #[test]
    fn positions_list_every_item_in_name_order_with_its_own_figures() {
        let books = books();
        item(&books, "Urad Dal", 2_000, 1_000);
        item(&books, "apple", 0, 0);
        item(&books, "Soap", 5_000, 100);

        let listed = positions(&books.conn, books.company.id, false).expect("positions");
        let names: Vec<&str> = listed
            .iter()
            .map(|position| position.item_name.as_str())
            .collect();
        assert_eq!(names, vec!["apple", "Soap", "Urad Dal"]);

        let soap = &listed[1];
        assert_eq!(soap.qty, 5_000);
        assert_eq!(soap.value, 500, "5 units at a rupee each");
        assert!(!soap.is_short());

        let apple = &listed[0];
        assert_eq!(apple.qty, 0);
        assert_eq!(apple.value, 0);
        assert_eq!(apple.average_rate(), 0);
    }
}
