//! Vouchers — the accounting core.
//!
//! Every voucher is a set of double-entry lines that must balance:
//! `sum(debits) == sum(credits)`. Nothing is written unless that holds, so the
//! books can never reach a state where the trial balance does not tally.
//!
//! Transfer convention: money flows **from** one account **to** another, so the
//! source is credited and the destination is debited.

use crate::chart;
use crate::company::fiscal_year_range;
use crate::dates;
use crate::db;
use crate::editlog;
use crate::error::{BookselfError, Result};
use crate::fx;
use crate::ledger;
use crate::models::{Company, Entry, Side, Voucher, VoucherSummary, VoucherType};
use crate::stock;
use rusqlite::{params, Connection, OptionalExtension};

/// One internal voucher line (ledger already resolved to an id).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub ledger_id: i64,
    pub side: Side,
    /// Paise, always positive.
    pub amount: i64,
}

/// A voucher ready to be validated and written.
#[derive(Debug, Clone)]
pub struct NewVoucher<'a> {
    pub kind: VoucherType,
    pub date: Option<&'a str>,
    pub narration: &'a str,
    pub number: Option<&'a str>,
    pub lines: Vec<Line>,
}

/// How a bill gives its discount.
///
/// The discount is taken off the **top** of the bill, before the tax: ten percent off a
/// 10,000 bill is a 9,000 bill with 9,000 worth of GST on it, which is what a trade discount
/// means and what the return has to say. It is not a ledger leg of its own -- a discount is
/// not money the shop spent, it is money it never asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Discount {
    /// No discount on this bill.
    #[default]
    None,
    /// Basis points of the gross value: `250` is 2.5 percent.
    Percent(i64),
    /// A figure in paise.
    Amount(i64),
}

impl Discount {
    /// What this discount is worth against a gross value, in paise.
    ///
    /// Refuses what cannot be billed, in the shopkeeper's own figures: a discount larger than
    /// the bill, and a discount that is the whole bill.
    pub fn resolve(&self, gross: i64) -> Result<i64> {
        let (amount, what) = match *self {
            Discount::None => return Ok(0),
            Discount::Percent(bp) => {
                if bp < 0 {
                    return Err(BookselfError::validation(
                        "a discount cannot be negative: enter the percentage as a positive \
                         number, or pick \"No discount\"",
                    ));
                }
                // Rounded half up at the paisa, the same way the tax is.
                let numerator = i128::from(gross.max(0)) * i128::from(bp) + 5_000;
                (
                    (numerator / 10_000) as i64,
                    format!("discount of {} percent", crate::money::rate_text(bp)),
                )
            }
            Discount::Amount(paise) => {
                if paise < 0 {
                    return Err(BookselfError::validation(
                        "a discount cannot be negative: enter it as a positive amount, or pick \
                         \"No discount\"",
                    ));
                }
                (
                    paise,
                    format!("discount of {}", crate::money::format_amount(paise)),
                )
            }
        };
        if amount > gross {
            return Err(BookselfError::validation(format!(
                "the {what} is more than the bill of {}. A discount cannot be more than the \
                 bill.",
                crate::money::format_amount(gross)
            )));
        }
        if amount == gross && amount > 0 {
            return Err(BookselfError::validation(format!(
                "the {what} takes the whole bill of {} -- something has to be left to bill \
                 and to tax",
                crate::money::format_amount(gross)
            )));
        }
        Ok(amount)
    }
}

/// Money a bill adds on top of the goods: the freight it charged for, the packing and
/// forwarding the customer asked for, the testing the goods had to pass.
///
/// These are **not** a separate tax and they are not income of their own: they are part of the
/// value of the supply, so they are added to the taxable value **before** the tax. That is what
/// an Indian invoice does and what the sample this was built against shows -- 1,27,145.00 of
/// goods plus 1,271.45 of charges is 1,28,416.45 of taxable value, taxed at 9% + 9%.
///
/// They ride on the trading ledger instead of ledgers of their own, deliberately: every report
/// in this build reads the sales leg as turnover, and a rupee of freight credited elsewhere
/// would have to be added back by hand in the trial balance, the GST summary, the returns, the
/// ratios and the cash flow -- five places to forget it in. One sum posted once is the version
/// that cannot disagree with itself. Giving each its own ledger later is a change in
/// [`Charges`] and in the two `sale` functions, and nothing else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Charges {
    /// Paise of freight the bill charged.
    pub transport: i64,
    /// Paise of packing and forwarding the bill charged.
    pub packing: i64,
    /// Paise for testing the bill charged.
    pub testing: i64,
}

impl Charges {
    /// No charges at all: what nearly every bill carries.
    pub const NONE: Charges = Charges {
        transport: 0,
        packing: 0,
        testing: 0,
    };

    /// Paise; what the three add up to.
    pub fn total(&self) -> i64 {
        self.transport + self.packing + self.testing
    }

    /// True when the bill added nothing on top of the goods.
    pub fn is_none(&self) -> bool {
        *self == Charges::NONE
    }

    /// Refuses a negative charge **by name**, so the shopkeeper is told which box is wrong:
    /// money a bill takes off is a discount, and a discount has its own box.
    pub fn checked(&self) -> Result<Charges> {
        for (box_, amount) in [
            ("transport", self.transport),
            ("packing", self.packing),
            ("testing", self.testing),
        ] {
            if amount < 0 {
                return Err(BookselfError::validation(format!(
                    "{box_} charges cannot be negative ({}): money taken off a bill is a \
                     discount, and a discount has its own box",
                    crate::money::format_amount(amount)
                )));
            }
        }
        Ok(*self)
    }
}

/// What a bill remembers besides its legs: the discount it took, the charges it added, the TCS
/// it collected and the paisa its round-off moved. All zero on every voucher that is not a bill.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Adjust {
    /// Paise taken off the top before the tax. Not a leg: see [`Discount`].
    pub discount: i64,
    /// Paise between the exact total and the rounded one; positive when the total was
    /// rounded up. This one **is** a leg, on the Round Off ledger.
    pub round_off: i64,
    /// Paise added on top of the goods, inside the taxable value: see [`Charges`].
    pub charges: Charges,
    /// The TCS rate the bill collected at, in basis points, as it was typed. Kept so a reprint
    /// says the rate the first print did -- the rate itself is not money and is never converted.
    pub tcs_bp: i64,
    /// Paise of TCS, on the [`chart::LEDGER_TCS_PAYABLE`] ledger. Not income, not GST.
    pub tcs: i64,
}

impl Adjust {
    /// A voucher with no discount and no rounding.
    pub const NONE: Adjust = Adjust {
        discount: 0,
        round_off: 0,
        charges: Charges::NONE,
        tcs_bp: 0,
        tcs: 0,
    };
}

/// A bill's arithmetic, done once, in one place: gross, discount, taxable, tax, round-off,
/// total. Every poster and every quote goes through [`totals_of`], so the receipt, the screen
/// and the printed bill cannot disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Totals {
    /// Paise; what the goods are worth before the discount.
    gross: i64,
    discount: i64,
    /// Paise; what the tax is charged on: gross less the discount, **plus the charges** (m103),
    /// because they are part of the value of the supply.
    taxable: i64,
    /// Paise of charges inside `taxable`. Zero on nearly every bill.
    charges: i64,
    tax: i64,
    /// Paise of TCS, collected after the tax. Zero on nearly every bill.
    tcs: i64,
    round_off: i64,
    /// Paise; taxable + tax + TCS + round-off. What the party owes or is owed.
    total: i64,
}

/// Gross in, the whole bill out. Refuses a bill of nothing and a discount that eats it.
fn totals_of(gross: i64, discount: &Discount, gst_rate_bp: i64, round_off: bool) -> Result<Totals> {
    totals_with(gross, discount, gst_rate_bp, round_off, Charges::NONE, 0)
}

/// The same arithmetic, for a bill that adds charges and collects TCS (m103).
///
/// The order is the whole point, and it is the order an Indian invoice is read in:
///
/// 1. the goods, less the discount -- what the goods alone are worth;
/// 2. **plus the charges** -- because freight and packing are part of the value of the supply;
/// 3. the tax, on that whole figure;
/// 4. **plus TCS**, on what the buyer is billed (value + tax), because TCS is collected on the
///    consideration paid, and it is not GST;
/// 5. the rounding, on the end of it.
///
/// Doing (2) after (3) would leave the charge untaxed, and doing (4) before (3) would tax the
/// TCS. The sample this was built against is the test: 1,27,145.00 + 1,271.45 = 1,28,416.45,
/// 9% + 9% of it is 11,557.48 twice, and 1,51,531.41 rounds to 1,51,531.00.
fn totals_with(
    gross: i64,
    discount: &Discount,
    gst_rate_bp: i64,
    round_off: bool,
    charges: Charges,
    tcs_bp: i64,
) -> Result<Totals> {
    if gross <= 0 {
        return Err(BookselfError::validation(
            "amount must be greater than zero",
        ));
    }
    let charges = charges.checked()?;
    let tcs_bp = checked_tcs_rate(tcs_bp)?;
    let discount = discount.resolve(gross)?;
    let goods = gross - discount;
    if goods <= 0 {
        return Err(BookselfError::validation(format!(
            "the discount leaves nothing to bill on {} -- a bill needs an amount to tax",
            crate::money::format_amount(gross)
        )));
    }
    // The charges are inside the taxable value, so they are taxed with the goods.
    let taxable = goods + charges.total();
    // The door every bill's rate comes through: sale, purchase, both notes and the
    // window's own preview all reach the arithmetic here and nowhere else.
    let gst_rate_bp = checked_gst_rate(gst_rate_bp)?;
    let tax = tax_for(taxable, gst_rate_bp);
    // And TCS after the tax, on the whole consideration the buyer pays.
    let tcs = tcs_for(taxable + tax, tcs_bp);
    let exact = taxable + tax + tcs;
    let total = if round_off {
        crate::money::round_to_rupee(exact)
    } else {
        exact
    };
    Ok(Totals {
        gross,
        discount,
        taxable,
        charges: charges.total(),
        tax,
        tcs,
        round_off: total - exact,
        total,
    })
}

/// The TCS rates this build will post at: none, or up to 5%.
///
/// TCS is 0.1% under s.206C(1H) for most shops; the ceiling here is a guard against a typed
/// decimal point, not a reading of the law. A shop that needs a rate outside it is doing
/// something this build has not been taught, and it is told so rather than given a wrong number.
pub fn checked_tcs_rate(rate_bp: i64) -> Result<i64> {
    if (0..=500).contains(&rate_bp) {
        Ok(rate_bp)
    } else {
        Err(BookselfError::validation(format!(
            "a TCS rate of {}% is not one this app posts at: leave it blank for no TCS, or \
             enter a rate up to 5%",
            crate::money::rate_text(rate_bp)
        )))
    }
}

/// TCS on what the buyer is billed, to the paisa, half up -- the same rounding as the tax.
///
/// Nothing to collect at 0%, which is the default and what nearly every bill carries, so the
/// call costs nothing and leaves no leg behind.
pub fn tcs_for(base: i64, rate_bp: i64) -> i64 {
    if base <= 0 || rate_bp <= 0 {
        return 0;
    }
    let numerator = i128::from(base) * i128::from(rate_bp) + 5_000;
    (numerator / 10_000) as i64
}

/// The round-off leg, on the side that keeps the voucher balanced.
///
/// `party_side` is the side the party's own leg sits on. A total rounded **up** credits the
/// party more than the sale and the tax add up to, so the difference is debited from Round
/// Off; a total rounded down is the mirror. A missing ledger is created, because a books file
/// from before the round-off has no reason to have one.
fn round_off_line(
    conn: &Connection,
    company_id: i64,
    party_side: Side,
    round_off: i64,
    notes: &mut Vec<String>,
) -> Result<Option<Line>> {
    if round_off == 0 {
        return Ok(None);
    }
    let (ledger, created) = ledger::ensure(
        conn,
        company_id,
        chart::LEDGER_ROUND_OFF,
        chart::GROUP_INDIRECT_EXPENSES,
        None,
        None,
    )?;
    if created {
        notes.push(format!(
            "created the ledger {:?} under {} for the round-off",
            chart::LEDGER_ROUND_OFF,
            chart::GROUP_INDIRECT_EXPENSES
        ));
    }
    let side = if round_off > 0 {
        party_side.opposite()
    } else {
        party_side
    };
    Ok(Some(Line {
        ledger_id: ledger.id,
        side,
        amount: round_off.abs(),
    }))
}

// ---------------------------------------------------------------------------
// foreign money
// ---------------------------------------------------------------------------

/// What a voucher carries when the bill was written in another currency.
///
/// The legs of such a voucher are rupees -- the books have one currency -- so this is the
/// bill's own record of itself: which currency, at what rate, and for how much in that
/// currency's hundredths. [`Fx::NONE`] is a rupee voucher, which is nearly every voucher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fx<'a> {
    /// `None` on a rupee voucher.
    pub currency: Option<&'a str>,
    /// Rupees per whole unit, in millionths: 83.25 is `83_250_000`.
    pub rate_micro: i64,
    /// The bill's total in its own currency's hundredths.
    pub total: i64,
}

impl<'a> Fx<'a> {
    /// A bill written in rupees.
    pub const NONE: Fx<'a> = Fx {
        currency: None,
        rate_micro: 0,
        total: 0,
    };

    /// Whether this is a bill in another currency.
    pub fn is_foreign(&self) -> bool {
        self.currency.is_some()
    }
}

/// The currency and the rate a foreign bill is posted at, or why it cannot be posted.
fn fx_plan(conn: &Connection, currency: &str, rate_micro: i64) -> Result<(String, fx::Plan)> {
    let code = fx::code(Some(currency))?.ok_or_else(|| {
        BookselfError::validation("a bill in another currency needs that currency's code, like USD")
    })?;
    let plan = fx::plan(conn, &code, rate_micro)?;
    Ok((code, plan))
}

/// Turn a posted bill's legs into rupees at one rate, and put the paisa the rounding leaves
/// over on the Round Off ledger.
///
/// One rate for the whole bill, every leg rounded half-up, and one Round Off leg -- folded into
/// the bill's own round-off leg when it has one -- to carry what the rounding left over.
/// Nothing else absorbs it: the paisa has to land somewhere the shop can see it, not inside a
/// customer's balance (docs/forex-scope.md, F1).
fn convert_legs(
    conn: &Connection,
    company_id: i64,
    lines: &mut Vec<Line>,
    plan: &fx::Plan,
    notes: &mut Vec<String>,
) -> Result<()> {
    for line in lines.iter_mut() {
        line.amount = plan.convert(line.amount)?;
    }

    let debit: i64 = lines
        .iter()
        .filter(|line| line.side == Side::Debit)
        .map(|line| line.amount)
        .sum();
    let credit: i64 = lines
        .iter()
        .filter(|line| line.side == Side::Credit)
        .map(|line| line.amount)
        .sum();
    let gap = debit - credit;
    if gap == 0 {
        return Ok(());
    }

    let round_off = ledger::get(conn, company_id, chart::LEDGER_ROUND_OFF)?;
    if let Some(existing) = lines.iter_mut().find(|line| line.ledger_id == round_off.id) {
        // The bill already had a round-off leg, so the paisa joins it instead of sitting
        // beside it -- and a leg that crosses zero turns over.
        let amount = if existing.side == Side::Credit {
            existing.amount + gap
        } else {
            existing.amount - gap
        };
        if amount < 0 {
            existing.side = match existing.side {
                Side::Debit => Side::Credit,
                Side::Credit => Side::Debit,
            };
            existing.amount = -amount;
        } else {
            existing.amount = amount;
        }
        lines.retain(|line| line.amount > 0);
    } else {
        lines.push(Line {
            ledger_id: round_off.id,
            side: if gap > 0 { Side::Credit } else { Side::Debit },
            amount: gap.abs(),
        });
    }

    notes.push(format!(
        "the {} bill was converted at {}; the paisa the rounding left over ({}) is on {}",
        plan.currency(),
        fx::rate_text(plan.rate_micro()),
        crate::money::format_paise(gap.abs()),
        chart::LEDGER_ROUND_OFF
    ));
    Ok(())
}

/// Result of posting: the stored voucher plus any notes the UI should show
/// (e.g. "created new ledger", "assumed intra-state supply").
#[derive(Debug, Clone)]
pub struct Posted {
    pub voucher: Voucher,
    pub notes: Vec<String>,
}

// ---------------------------------------------------------------------------
// validation + persistence
// ---------------------------------------------------------------------------

/// Post a voucher. This is the single write path for `voucher_entry` rows.
pub fn post(conn: &Connection, company: &Company, input: &NewVoucher<'_>) -> Result<Voucher> {
    insert(
        conn,
        company,
        input.kind,
        input.date,
        input.narration,
        input.number,
        &input.lines,
        &[],
        Adjust::NONE,
        None,
        Fx::NONE,
    )
}

// The single write path for a voucher: two kinds of line, the header, and the
// transaction that makes them all or nothing. Splitting it into a builder would only
// move the same eight arguments somewhere else.
#[allow(clippy::too_many_arguments)]
fn insert(
    conn: &Connection,
    company: &Company,
    kind: VoucherType,
    date: Option<&str>,
    narration: &str,
    number: Option<&str>,
    lines: &[Line],
    item_lines: &[stock::PreparedLine],
    adjust: Adjust,
    party: Option<&str>,
    fx: Fx<'_>,
) -> Result<Voucher> {
    let tx = conn.unchecked_transaction()?;
    let voucher = insert_rows(
        &tx, company, kind, date, narration, number, lines, item_lines, adjust, party, fx,
    )?;
    tx.commit()?;
    Ok(voucher)
}

/// The bill's own figures in rupees, which is what the voucher stores.
///
/// The shopkeeper types dollars, so the discount and the round-off are worked out in dollars
/// -- and then the voucher keeps rupees, because `discount_paise` is read by the printed bill
/// and by table 12 of the return, and both of those are rupee documents
/// (docs/forex-scope.md, F2).
fn adjust_in_rupees(
    totals: &Totals,
    charges: Charges,
    tcs_bp: i64,
    plan: Option<&fx::Plan>,
) -> Result<Adjust> {
    match plan {
        Some(plan) => Ok(Adjust {
            discount: plan.convert(totals.discount)?,
            round_off: plan.convert(totals.round_off)?,
            charges: Charges {
                transport: plan.convert(charges.transport)?,
                packing: plan.convert(charges.packing)?,
                testing: plan.convert(charges.testing)?,
            },
            tcs_bp,
            tcs: plan.convert(totals.tcs)?,
        }),
        None => Ok(Adjust {
            discount: totals.discount,
            round_off: totals.round_off,
            charges,
            tcs_bp,
            tcs: totals.tcs,
        }),
    }
}

/// Value each item line in rupees, at the bill's one rate.
///
/// The line's own rate and amount stay exactly as the bill states them -- that is the invoice
/// detail, and it is what the vouchers file carries and what the shop reads back -- and the
/// rupees they become are kept beside them, because the shelf, the item ledger and every
/// report are rupees. Converting each line on its own can leave a paisa over, and that paisa
/// goes on the largest line so the lines add up to the rupee value of the goods to the paisa:
/// a stock book that disagrees with the bill by a paisa is a stock book nobody trusts
/// (docs/forex-scope.md, F1).
fn value_lines_in_rupees(rows: &mut [stock::PreparedLine], plan: &fx::Plan) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut converted: i64 = 0;
    let mut stated: i64 = 0;
    for row in rows.iter_mut() {
        row.base_rate = plan.convert(row.rate)?;
        row.base_amount = plan.convert(row.amount)?;
        converted += row.base_amount;
        stated += row.amount;
    }
    let gap = plan.convert(stated)? - converted;
    if gap != 0 {
        // The biggest line carries it: a paisa taken from a small line could empty it.
        if let Some(biggest) = rows.iter_mut().max_by_key(|row| row.base_amount) {
            biggest.base_amount += gap;
        }
    }
    Ok(())
}

/// The rows of one voucher, written on whatever connection is handed in.
///
/// Split out of [`insert`] so a caller that already holds a transaction -- the vouchers
/// file, which brings a whole shop back in one go -- can write *inside* it instead of
/// opening a second one. SQLite has no nested transactions, and that is the only reason
/// this function exists.
#[allow(clippy::too_many_arguments)]
fn insert_rows(
    conn: &Connection,
    company: &Company,
    kind: VoucherType,
    date: Option<&str>,
    narration: &str,
    number: Option<&str>,
    lines: &[Line],
    item_lines: &[stock::PreparedLine],
    adjust: Adjust,
    party: Option<&str>,
    fx: Fx<'_>,
) -> Result<Voucher> {
    let date = match date {
        Some(value) if !value.trim().is_empty() => dates::validate(value)?,
        _ => dates::today(),
    };

    let (fy_start, fy_end) = fiscal_year_range(company)?;
    if !dates::within(&date, &fy_start, &fy_end) {
        return Err(BookselfError::validation(format!(
            "voucher date {date} is outside the financial year {fy_start}..{fy_end} of {:?}. \
             Create a company for that year, or post a date inside the current financial year.",
            company.name
        )));
    }

    // A document carries goods and no money, so the double-entry rules do not apply to it and
    // the rest of them do not either: no legs, no discount, no round-off, and never no goods.
    // The stock journal is the same shape for the same reason -- goods move and no rupee does
    // -- so it takes the same door (m113).
    if !kind.posts_ledger() {
        if !lines.is_empty() {
            return Err(BookselfError::validation(format!(
                "a {} carries goods, not ledger lines; it posts no money",
                kind.as_str().replace('_', " ")
            )));
        }
        if adjust != Adjust::NONE {
            return Err(BookselfError::validation(format!(
                "a {} takes no discount, no charges and no round-off: nothing has been sold yet",
                kind.as_str().replace('_', " ")
            )));
        }
        if item_lines.is_empty() {
            return Err(BookselfError::validation(format!(
                "a {} needs at least one item line; a voucher with no goods on it moves nothing",
                kind.as_str().replace('_', " ")
            )));
        }
    } else if lines.len() < 2 {
        return Err(BookselfError::validation(
            "a voucher needs at least two lines (one debit, one credit)",
        ));
    }

    // A foreign bill is a bill with three columns filled in, or a rupee bill with none. A code
    // with no rate is a bill whose rupee value nobody knows; a rate with no code is a rate for
    // nothing. Neither is a state this app will store (docs/forex-scope.md, D3).
    match fx.currency {
        Some(code) => {
            if code.trim().is_empty() || fx.rate_micro <= 0 || fx.total <= 0 {
                return Err(BookselfError::validation(
                    "a bill in another currency needs its code, its rate and its own total: all \
                     three, or none of them",
                ));
            }
            // The item lines are allowed, and valued below: a bill written in dollars can
            // carry its invoice detail, and the shelf still moves in rupees
            // (docs/forex-scope.md, m63b).
        }
        None => {
            if fx.rate_micro != 0 || fx.total != 0 {
                return Err(BookselfError::validation(
                    "a rate without a currency is not a rate: say which currency the bill is in",
                ));
            }
        }
    }

    let mut seen: Vec<(i64, Side)> = Vec::with_capacity(lines.len());
    let mut total_debit: i128 = 0;
    let mut total_credit: i128 = 0;
    for line in lines {
        if line.amount <= 0 {
            return Err(BookselfError::validation(
                "every line amount must be greater than zero (use the opposite side, not a negative amount)",
            ));
        }
        if seen.contains(&(line.ledger_id, line.side)) {
            return Err(BookselfError::validation(
                "the same ledger appears twice on one side; net those lines into one",
            ));
        }
        seen.push((line.ledger_id, line.side));
        match line.side {
            Side::Debit => total_debit += i128::from(line.amount),
            Side::Credit => total_credit += i128::from(line.amount),
        }
    }

    if total_debit != total_credit {
        return Err(BookselfError::validation(format!(
            "voucher does not balance: debits {} != credits {} (difference {}). \
             Every voucher must balance.",
            crate::money::format_amount(total_debit as i64),
            crate::money::format_amount(total_credit as i64),
            crate::money::format_amount((total_debit - total_credit).unsigned_abs() as i64)
        )));
    }

    let number = match number.map(str::trim).filter(|s| !s.is_empty()) {
        Some(explicit) => explicit.to_string(),
        None => next_number(conn, company.id, kind, &fy_start, &fy_end)?,
    };

    conn.execute(
        "INSERT INTO voucher
             (company_id, voucher_type, number, date, narration, created_at,
              discount_paise, round_off_paise, transport_paise, pf_paise, testing_paise,
              tcs_bp, tcs_paise, party, currency, fx_rate_micro, fx_total)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        params![
            company.id,
            kind.as_str(),
            number,
            date,
            narration,
            db::now_iso(),
            adjust.discount,
            adjust.round_off,
            // The charges and the TCS are columns, not legs (m103): the legs already carry the
            // money inside the sales and the TCS Payable line, and these five are what the paper
            // reads back so a reprint says what the first print said.
            adjust.charges.transport,
            adjust.charges.packing,
            adjust.charges.testing,
            adjust.tcs_bp,
            adjust.tcs,
            party,
            fx.currency,
            fx.rate_micro,
            fx.total
        ],
    )
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(err, _)
            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            BookselfError::Duplicate(format!(
                "voucher number {number:?} already exists for {}",
                kind.as_str()
            ))
        }
        other => BookselfError::Db(other),
    })?;
    let voucher_id = conn.last_insert_rowid();

    {
        let mut stmt = conn.prepare(
            "INSERT INTO voucher_entry (voucher_id, ledger_id, side, amount, position)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (position, line) in lines.iter().enumerate() {
            stmt.execute(params![
                voucher_id,
                line.ledger_id,
                line.side.as_str(),
                line.amount,
                position as i64
            ])?;
        }
    }

    // The voucher's own jod and how many legs it has, written once here so a report that counts
    // vouchers never joins the legs to find either (schema v18).
    conn.execute(
        "UPDATE voucher SET total_paise = ?1, entry_count = ?2 WHERE id = ?3",
        params![total_debit as i64, lines.len() as i64, voucher_id],
    )?;
    // The same money, kept per ledger and per day: the running balances every report reads
    // (schema v18). This is the one place a voucher enters them.
    crate::balances::apply(conn, voucher_id, 1)?;

    if !item_lines.is_empty() {
        // One rate for the whole bill, applied line by line, and the paisa it leaves over
        // folded into the biggest line (docs/forex-scope.md, F1).
        let mut item_lines = item_lines.to_vec();
        if let Some(code) = fx.currency {
            let (_, plan) = fx_plan(conn, code, fx.rate_micro)?;
            value_lines_in_rupees(&mut item_lines, &plan)?;
        }
        let mut stmt = conn.prepare(
            "INSERT INTO voucher_line
                (voucher_id, item_id, quantity, rate, amount, base_rate, base_amount, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for (position, line) in item_lines.iter().enumerate() {
            stmt.execute(params![
                voucher_id,
                line.item_id,
                line.quantity,
                line.rate,
                line.amount,
                line.base_rate,
                line.base_amount,
                position as i64
            ])?;
        }
    }

    let voucher = fetch(conn, voucher_id)?;
    // The books changed, so the log says what was put in them: the number a person knows it
    // by, its day, and the figure it moved.
    editlog::record(
        conn,
        company.id,
        editlog::Kind::Voucher,
        editlog::Action::Created,
        &voucher.number,
        &format!(
            "{} · {} · {}",
            voucher.voucher_type.as_str(),
            voucher.date,
            crate::money::format_amount(voucher.total())
        ),
    )?;
    Ok(voucher)
}

/// Next number for a voucher type inside the financial year, e.g. `SAL-0007`.
fn next_number(
    conn: &Connection,
    company_id: i64,
    kind: VoucherType,
    start: &str,
    end: &str,
) -> Result<String> {
    let mut stmt = conn.prepare(
        "SELECT number FROM voucher
         WHERE company_id = ?1 AND voucher_type = ?2 AND date BETWEEN ?3 AND ?4",
    )?;
    let rows = stmt.query_map(params![company_id, kind.as_str(), start, end], |row| {
        row.get::<_, String>(0)
    })?;

    let mut highest = 0_i64;
    for number in rows {
        let number = number?;
        if let Some((_, suffix)) = number.rsplit_once('-') {
            if let Ok(value) = suffix.parse::<i64>() {
                highest = highest.max(value);
            }
        }
    }
    Ok(format!("{}-{:04}", kind.prefix(), highest + 1))
}

fn map_entry_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    let side: String = row.get("side")?;
    Ok(Entry {
        ledger_id: row.get("ledger_id")?,
        ledger_name: row.get("ledger_name")?,
        side: Side::parse(&side).unwrap_or(Side::Debit),
        amount: row.get("amount")?,
    })
}

fn fetch(conn: &Connection, voucher_id: i64) -> Result<Voucher> {
    let mut voucher = conn.query_row(
        "SELECT id, voucher_type, number, date, narration, cancelled_at, cancel_reason,
                party, billed_as, reversal_of, currency, fx_rate_micro, fx_total
         FROM voucher WHERE id = ?1",
        [voucher_id],
        |row| {
            let kind: String = row.get("voucher_type")?;
            Ok(Voucher {
                id: row.get("id")?,
                voucher_type: VoucherType::parse(&kind).unwrap_or(VoucherType::Journal),
                number: row.get("number")?,
                date: row.get("date")?,
                narration: row.get("narration")?,
                cancelled_at: row.get("cancelled_at")?,
                cancel_reason: row.get("cancel_reason")?,
                party: row.get("party")?,
                billed_as: row.get("billed_as")?,
                reversal_of: row.get("reversal_of")?,
                currency: row.get("currency")?,
                fx_rate_micro: row.get("fx_rate_micro")?,
                fx_total: row.get("fx_total")?,
                entries: Vec::new(),
            })
        },
    )?;

    let mut stmt = conn.prepare(
        "SELECT e.ledger_id, l.name AS ledger_name, e.side, e.amount
         FROM voucher_entry e JOIN ledger l ON l.id = e.ledger_id
         WHERE e.voucher_id = ?1 ORDER BY e.position, e.id",
    )?;
    let entries = stmt.query_map([voucher_id], map_entry_row)?;
    voucher.entries = entries.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(voucher)
}

// ---------------------------------------------------------------------------
// GST helpers
// ---------------------------------------------------------------------------

/// GST amount in paise for a taxable value, rounded half-up.
/// `rate_bp` is basis points: 1800 = 18%, 1250 = 12.5%.
/// The GST slabs this app posts at, in basis points.
///
/// One list, three users: [`tax_for`] rounds with it, the item master refuses a rate that
/// is not on it, and `gstr1::rate_for` recovers the rate that was charged by trying them.
pub const GST_RATES_BP: [i64; 7] = [0, 25, 300, 500, 1200, 1800, 2800];

/// The slabs above as a shop reads them: `0%, 0.25%, 3%, 5%, 12%, 18%, 28%`.
fn slab_list() -> String {
    GST_RATES_BP
        .iter()
        .map(|bp| format!("{}%", crate::money::rate_text(*bp)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The rate a bill may be posted at, or a refusal that names the slabs.
///
/// The list above now has four readers: [`tax_for`] rounds with it, the item master
/// refuses against it, `gstr1::rate_for` recovers the charge from it, and this is the
/// door a voucher's own rate goes through. Without it a bill could be posted at a rate
/// the app does not offer at all, and two silences followed: `1700` posted a 17% bill
/// whose return the portal will not take, and a negative rate -- a typo, `-1800` --
/// posted a bill with **no tax lines at all**, because [`tax_for`] reads a rate at or
/// below zero as "no tax". A refusal is the only honest answer to both: a rate the app
/// cannot file is not a rounding argument, and a tax-free bill nobody asked for is the
/// kind of figure an accountant finds a year later.
pub fn checked_gst_rate(rate_bp: i64) -> Result<i64> {
    if GST_RATES_BP.contains(&rate_bp) {
        return Ok(rate_bp);
    }
    Err(BookselfError::validation(format!(
        "{} is not a GST rate this app posts at. Use one of: {}",
        crate::money::rate_text(rate_bp),
        slab_list()
    )))
}

pub fn tax_for(taxable: i64, rate_bp: i64) -> i64 {
    if taxable <= 0 || rate_bp <= 0 {
        return 0;
    }
    let numerator = i128::from(taxable) * i128::from(rate_bp) + 5_000;
    (numerator / 10_000) as i64
}

/// Split total tax into `(cgst, sgst)`; an odd paisa goes to SGST, never lost.
pub fn split_cgst_sgst(total_tax: i64) -> (i64, i64) {
    let cgst = total_tax / 2;
    (cgst, total_tax - cgst)
}

/// Decide whether a supply is intra-state (CGST + SGST) or inter-state (IGST).
fn is_intra_state(
    company: &Company,
    party_state: Option<&str>,
    place_of_supply: Option<&str>,
) -> (bool, Option<String>) {
    let buyer = place_of_supply
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(party_state);
    match (company.state_code.as_deref(), buyer) {
        (Some(seller), Some(buyer)) => (seller == buyer, None),
        _ => (
            true,
            Some(
                "company or party GST state code is missing — assuming an intra-state supply \
                 (CGST + SGST). Set state codes in the company and ledger screens."
                    .to_string(),
            ),
        ),
    }
}

// ---------------------------------------------------------------------------
// business-level builders
// ---------------------------------------------------------------------------

/// Input for [`sale`].
#[derive(Debug, Clone)]
pub struct SaleInput<'a> {
    pub party: &'a str,
    /// What the goods are worth **before** the bill's discount, in paise. The taxable value
    /// is this less [`SaleInput::discount`].
    pub taxable: i64,
    /// GST rate in basis points (1800 = 18%). Zero means no tax lines.
    pub gst_rate_bp: i64,
    /// Taken off the top before the tax; see [`Discount`].
    pub discount: Discount,
    /// Round the total to the nearest rupee, the paisa going to the Round Off ledger. The
    /// window leaves this on: a shop bill ends in whole rupees.
    pub round_off: bool,
    pub place_of_supply: Option<&'a str>,
    pub sales_ledger: Option<&'a str>,
    pub party_gstin: Option<&'a str>,
    pub date: Option<&'a str>,
    pub narration: &'a str,
    pub number: Option<&'a str>,
}

impl Default for SaleInput<'_> {
    fn default() -> Self {
        Self {
            party: "",
            taxable: 0,
            gst_rate_bp: 1800,
            discount: Discount::None,
            round_off: false,
            place_of_supply: None,
            sales_ledger: None,
            party_gstin: None,
            date: None,
            narration: "",
            number: None,
        }
    }
}

/// Input for [`purchase`].
#[derive(Debug, Clone)]
pub struct PurchaseInput<'a> {
    pub supplier: &'a str,
    /// What the goods are worth before the supplier's discount, in paise.
    pub taxable: i64,
    pub gst_rate_bp: i64,
    /// Taken off the top before the tax; see [`Discount`].
    pub discount: Discount,
    /// Round the total to the nearest rupee; see [`SaleInput::round_off`].
    pub round_off: bool,
    pub place_of_supply: Option<&'a str>,
    pub purchase_ledger: Option<&'a str>,
    pub supplier_gstin: Option<&'a str>,
    pub date: Option<&'a str>,
    pub narration: &'a str,
    pub number: Option<&'a str>,
}

impl Default for PurchaseInput<'_> {
    fn default() -> Self {
        Self {
            supplier: "",
            taxable: 0,
            gst_rate_bp: 1800,
            discount: Discount::None,
            round_off: false,
            place_of_supply: None,
            purchase_ledger: None,
            supplier_gstin: None,
            date: None,
            narration: "",
            number: None,
        }
    }
}

/// Input for [`payment`], [`receipt`] and [`contra`].
#[derive(Debug, Clone, Default)]
pub struct TransferInput<'a> {
    /// Money leaves this account (it is credited).
    pub from: &'a str,
    /// Money reaches this account (it is debited).
    pub to: &'a str,
    pub amount: i64,
    pub date: Option<&'a str>,
    pub narration: &'a str,
    pub number: Option<&'a str>,
}

/// Input for [`journal`].
#[derive(Debug, Clone, Default)]
pub struct JournalInput<'a> {
    pub debit: &'a str,
    pub credit: &'a str,
    pub amount: i64,
    pub date: Option<&'a str>,
    pub narration: &'a str,
    pub number: Option<&'a str>,
}

/// A ledger line supplied by name (used by the generic multi-line poster).
#[derive(Debug, Clone)]
pub struct LineInput<'a> {
    pub ledger: &'a str,
    pub side: Side,
    pub amount: i64,
}

/// Sales invoice: party **Dr** (total), Sales **Cr** (taxable), GST output **Cr**.
pub fn sale(conn: &Connection, company: &Company, input: &SaleInput<'_>) -> Result<Posted> {
    sale_with_items(conn, company, input, &[])
}

/// The same sale with the item lines that make up its value.
///
/// Each line takes goods out of the shelf and the lines have to add up to
/// [`SaleInput::taxable`] -- the gross value, before any discount -- to the paisa; nothing is
/// posted unless both hold. Read
/// [`crate::stock`] for what happens to a shop that sells more than it had.
pub fn sale_with_items(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
    item_lines: &[stock::NewLine<'_>],
) -> Result<Posted> {
    sale_with_items_charged(conn, company, input, item_lines, Charges::NONE, 0)
}

/// The same sale, with the charges and the TCS the bill carries (m103).
///
/// `charges` are added inside the taxable value and taxed with the goods; `tcs_bp` is collected
/// after the tax, on the party's whole bill, and posted to [`chart::LEDGER_TCS_PAYABLE`] under
/// Duties & Taxes. At `Charges::NONE` and `0` this is exactly [`sale_with_items`], which is what
/// makes the plain screen and the charged one one arithmetic.
pub fn sale_with_items_charged(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
    item_lines: &[stock::NewLine<'_>],
    charges: Charges,
    tcs_bp: i64,
) -> Result<Posted> {
    sale_shared(
        conn, company, input, item_lines, None, None, charges, tcs_bp,
    )
}

/// A sale written in another currency, posted in rupees.
///
/// `currency` is what the customer is billed in (`USD`) and `rate_micro` what one unit was
/// worth in rupees, in millionths -- [`fx::parse_rate`] reads what the shop types. Every leg is
/// converted at that one rate, and the paisa the rounding leaves over goes to Round Off
/// ([`convert_legs`]). The bill's own figures are kept beside the legs on the voucher
/// (`currency`, `fx_rate_micro`, `fx_total`), so a reprint still says what it said.
///
/// A bill in another currency carries **no item lines** in this patch: the shelf is valued in
/// rupees (`docs/inventory-scope.md`) and one line cannot be in two currencies at once. It is
/// refused, with that sentence, rather than posted half in each.
pub fn sale_in_currency(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
    currency: &str,
    rate_micro: i64,
) -> Result<Posted> {
    let (code, plan) = fx_plan(conn, currency, rate_micro)?;
    sale_shared(
        conn,
        company,
        input,
        &[],
        Some(code.as_str()),
        Some(&plan),
        Charges::NONE,
        0,
    )
}

// Eight arguments, and every one of them is a different question about the same bill: who is
// posting, for whom, at what rate, in which currency, with which charges. Bundling them would
// only move the list into a struct on the line above. `insert_rows` carries the same allowance for
// the same reason.
#[allow(clippy::too_many_arguments)]
fn sale_shared(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
    item_lines: &[stock::NewLine<'_>],
    currency: Option<&str>,
    plan: Option<&fx::Plan>,
    charges: Charges,
    tcs_bp: i64,
) -> Result<Posted> {
    // A bill in another currency carries the charges in *its* money and the paper prints them
    // there, while the legs under it are rupees: that needs the charge figures converted one at
    // a time and the paisa they leave over put somewhere honest. Until it is done properly the
    // shop is told, rather than given a bill whose charges do not add up (m103 scope).
    if plan.is_some() && !charges.is_none() {
        return Err(BookselfError::validation(
            "charges are carried on a rupee bill only for now: enter the bill in rupees, or \
             add the freight to the item rate",
        ));
    }
    let party = input.party.trim();
    if party.is_empty() {
        return Err(BookselfError::validation(
            "party (customer) name is required",
        ));
    }
    let items = stock::prepare(conn, company, item_lines, stock::Flow::Out)?;
    // The lines add up to what the goods are worth before the bill's discount; the discount
    // comes off the top, the charges go on top of that, and the tax is charged on the whole.
    let totals = totals_with(
        items.taxable(input.taxable)?,
        &input.discount,
        input.gst_rate_bp,
        input.round_off,
        charges,
        tcs_bp,
    )?;

    let mut notes = Vec::new();
    let (party_ledger, created) = ledger::ensure(
        conn,
        company.id,
        party,
        chart::GROUP_DEBTORS,
        input.place_of_supply,
        input.party_gstin,
    )?;
    if created {
        notes.push(format!("created new ledger {party:?} under Sundry Debtors"));
    }

    let sales = ledger::get(
        conn,
        company.id,
        input.sales_ledger.unwrap_or(chart::LEDGER_SALES),
    )?;

    let mut lines = vec![
        Line {
            ledger_id: party_ledger.id,
            side: Side::Debit,
            amount: totals.total,
        },
        Line {
            ledger_id: sales.id,
            side: Side::Credit,
            amount: totals.taxable,
        },
    ];

    if totals.tax > 0 {
        let (intra, note) = is_intra_state(
            company,
            party_ledger.state_code.as_deref(),
            input.place_of_supply,
        );
        if let Some(note) = note {
            notes.push(note);
        }
        if intra {
            let (cgst, sgst) = split_cgst_sgst(totals.tax);
            for (name, amount) in [
                (chart::LEDGER_CGST_OUTPUT, cgst),
                (chart::LEDGER_SGST_OUTPUT, sgst),
            ] {
                if amount > 0 {
                    lines.push(Line {
                        ledger_id: ledger::get(conn, company.id, name)?.id,
                        side: Side::Credit,
                        amount,
                    });
                }
            }
        } else {
            lines.push(Line {
                ledger_id: ledger::get(conn, company.id, chart::LEDGER_IGST_OUTPUT)?.id,
                side: Side::Credit,
                amount: totals.tax,
            });
        }
    }

    if let Some(line) = round_off_line(conn, company.id, Side::Debit, totals.round_off, &mut notes)?
    {
        lines.push(line);
    }

    // TCS: money the shop collects for the government, so a credit to a liability ledger of its
    // own and nothing to do with the GST legs above. It sits **after** them on the paper and
    // after them here, and no report in this build reads it as turnover or as tax (m103).
    if totals.tcs > 0 {
        let (tcs_ledger, created) = ledger::ensure(
            conn,
            company.id,
            chart::LEDGER_TCS_PAYABLE,
            chart::GROUP_DUTIES,
            None,
            None,
        )?;
        if created {
            notes.push(format!(
                "created new ledger {:?} under {}",
                chart::LEDGER_TCS_PAYABLE,
                chart::GROUP_DUTIES
            ));
        }
        lines.push(Line {
            ledger_id: tcs_ledger.id,
            side: Side::Credit,
            amount: totals.tcs,
        });
    }

    // The bill's own figures become rupees here, and nowhere else: one rate for the whole
    // voucher, the paisa the rounding leaves over to Round Off.
    let mut fx: Fx<'_> = Fx::NONE;
    if let Some(plan) = plan {
        convert_legs(conn, company.id, &mut lines, plan, &mut notes)?;
        fx = Fx {
            currency,
            rate_micro: plan.rate_micro(),
            total: totals.total,
        };
    }

    // The limit the shop set on this customer is read off the customer's own leg, after any
    // conversion to rupees -- a limit is a rupee limit. The bill posts either way: this is a note
    // for the person who typed it, not a refusal from the engine (m113 wrote the column, and
    // nothing had ever read it).
    let customer_leg: i64 = lines
        .iter()
        .filter(|line| line.ledger_id == party_ledger.id)
        .map(|line| line.amount)
        .sum();
    if let Some(over) = ledger::credit_check(conn, company.id, party, customer_leg, Side::Debit)? {
        notes.push(over.note());
    }

    let voucher = insert(
        conn,
        company,
        VoucherType::Sale,
        input.date,
        input.narration,
        input.number,
        &lines,
        &items.rows,
        adjust_in_rupees(&totals, charges, tcs_bp, plan)?,
        None,
        fx,
    )?;
    notes.extend(stock::shortfalls(conn, &items.rows)?);
    Ok(Posted { voucher, notes })
}

/// Purchase bill: Purchase **Dr** (taxable), GST input **Dr**, supplier **Cr** (total).
pub fn purchase(conn: &Connection, company: &Company, input: &PurchaseInput<'_>) -> Result<Posted> {
    purchase_with_items(conn, company, input, &[])
}

/// The same purchase with the item lines that make up its value.
///
/// Each line brings goods in at its own rate and the lines have to add up to
/// [`PurchaseInput::taxable`] -- the gross value, before any discount -- to the paisa.
pub fn purchase_with_items(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
    item_lines: &[stock::NewLine<'_>],
) -> Result<Posted> {
    purchase_shared(conn, company, input, item_lines, None, None)
}

/// A sale in another currency with the item lines that make up its value.
///
/// The lines are typed in the bill's own money -- what the invoice says -- and the rupees they
/// are worth are written beside them, so the shelf moves in rupees while the bill keeps its
/// own figures. The lines still have to add up to [`SaleInput::taxable`], in that money, to
/// the paisa: the invoice detail and the ledger are the same bill, whichever money it is in.
pub fn sale_with_items_in_currency(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
    item_lines: &[stock::NewLine<'_>],
    currency: &str,
    rate_micro: i64,
) -> Result<Posted> {
    let (code, plan) = fx_plan(conn, currency, rate_micro)?;
    sale_shared(
        conn,
        company,
        input,
        item_lines,
        Some(code.as_str()),
        Some(&plan),
        Charges::NONE,
        0,
    )
}

/// The purchase that mirrors it, with the same rules.
pub fn purchase_with_items_in_currency(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
    item_lines: &[stock::NewLine<'_>],
    currency: &str,
    rate_micro: i64,
) -> Result<Posted> {
    let (code, plan) = fx_plan(conn, currency, rate_micro)?;
    purchase_shared(
        conn,
        company,
        input,
        item_lines,
        Some(code.as_str()),
        Some(&plan),
    )
}

/// A credit note in another currency, with the goods going back on the shelf.
pub fn credit_note_with_items_in_currency(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
    item_lines: &[stock::NewLine<'_>],
    currency: &str,
    rate_micro: i64,
) -> Result<Posted> {
    let (code, plan) = fx_plan(conn, currency, rate_micro)?;
    credit_note_shared(
        conn,
        company,
        input,
        item_lines,
        Some(code.as_str()),
        Some(&plan),
    )
}

/// A debit note in another currency, with the goods coming off it.
pub fn debit_note_with_items_in_currency(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
    item_lines: &[stock::NewLine<'_>],
    currency: &str,
    rate_micro: i64,
) -> Result<Posted> {
    let (code, plan) = fx_plan(conn, currency, rate_micro)?;
    debit_note_shared(
        conn,
        company,
        input,
        item_lines,
        Some(code.as_str()),
        Some(&plan),
    )
}

/// A purchase written in another currency, posted in rupees; the mirror of
/// [`sale_in_currency`].
pub fn purchase_in_currency(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
    currency: &str,
    rate_micro: i64,
) -> Result<Posted> {
    let (code, plan) = fx_plan(conn, currency, rate_micro)?;
    purchase_shared(conn, company, input, &[], Some(code.as_str()), Some(&plan))
}

fn purchase_shared(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
    item_lines: &[stock::NewLine<'_>],
    currency: Option<&str>,
    plan: Option<&fx::Plan>,
) -> Result<Posted> {
    let supplier = input.supplier.trim();
    if supplier.is_empty() {
        return Err(BookselfError::validation("supplier name is required"));
    }
    let items = stock::prepare(conn, company, item_lines, stock::Flow::In)?;
    // The lines add up to what the goods are worth before the bill's discount; the discount
    // comes off the top and the tax is charged on what is left.
    let totals = totals_of(
        items.taxable(input.taxable)?,
        &input.discount,
        input.gst_rate_bp,
        input.round_off,
    )?;

    let mut notes = Vec::new();
    let (supplier_ledger, created) = ledger::ensure(
        conn,
        company.id,
        supplier,
        chart::GROUP_CREDITORS,
        input.place_of_supply,
        input.supplier_gstin,
    )?;
    if created {
        notes.push(format!(
            "created new ledger {supplier:?} under Sundry Creditors"
        ));
    }

    let purchases = ledger::get(
        conn,
        company.id,
        input.purchase_ledger.unwrap_or(chart::LEDGER_PURCHASE),
    )?;

    let mut lines = vec![
        Line {
            ledger_id: purchases.id,
            side: Side::Debit,
            amount: totals.taxable,
        },
        Line {
            ledger_id: supplier_ledger.id,
            side: Side::Credit,
            amount: totals.total,
        },
    ];

    if totals.tax > 0 {
        let (intra, note) = is_intra_state(
            company,
            supplier_ledger.state_code.as_deref(),
            input.place_of_supply,
        );
        if let Some(note) = note {
            notes.push(note);
        }
        if intra {
            let (cgst, sgst) = split_cgst_sgst(totals.tax);
            for (name, amount) in [
                (chart::LEDGER_CGST_INPUT, cgst),
                (chart::LEDGER_SGST_INPUT, sgst),
            ] {
                if amount > 0 {
                    lines.push(Line {
                        ledger_id: ledger::get(conn, company.id, name)?.id,
                        side: Side::Debit,
                        amount,
                    });
                }
            }
        } else {
            lines.push(Line {
                ledger_id: ledger::get(conn, company.id, chart::LEDGER_IGST_INPUT)?.id,
                side: Side::Debit,
                amount: totals.tax,
            });
        }
    }

    if let Some(line) =
        round_off_line(conn, company.id, Side::Credit, totals.round_off, &mut notes)?
    {
        lines.push(line);
    }

    // The bill's own figures become rupees here, and nowhere else: one rate for the whole
    // voucher, the paisa the rounding leaves over to Round Off.
    let mut fx: Fx<'_> = Fx::NONE;
    if let Some(plan) = plan {
        convert_legs(conn, company.id, &mut lines, plan, &mut notes)?;
        fx = Fx {
            currency,
            rate_micro: plan.rate_micro(),
            total: totals.total,
        };
    }

    // The same limit, read the other way up: what the shop owes this supplier. A bill that takes
    // the account past the limit posts, and says so.
    let supplier_leg: i64 = lines
        .iter()
        .filter(|line| line.ledger_id == supplier_ledger.id)
        .map(|line| line.amount)
        .sum();
    if let Some(over) =
        ledger::credit_check(conn, company.id, supplier, supplier_leg, Side::Credit)?
    {
        notes.push(over.note());
    }

    let voucher = insert(
        conn,
        company,
        VoucherType::Purchase,
        input.date,
        input.narration,
        input.number,
        &lines,
        &items.rows,
        adjust_in_rupees(&totals, Charges::NONE, 0, plan)?,
        None,
        fx,
    )?;
    notes.extend(stock::shortfalls(conn, &items.rows)?);
    Ok(Posted { voucher, notes })
}

/// Credit note (a sales return): the sale, reversed. Sales **Dr** the taxable value,
/// GST output **Dr**, party **Cr** the total.
///
/// Nothing here is a second set of rules: the same debtor group, the same tax ledgers and
/// the same intra/inter-state decision as [`sale`], only the sides are swapped. That is
/// why the GST summary and the profit fall by a note without either of them knowing notes
/// exist -- they read these ledgers.
pub fn credit_note(conn: &Connection, company: &Company, input: &SaleInput<'_>) -> Result<Posted> {
    credit_note_with_items(conn, company, input, &[])
}

/// The same credit note with the item lines behind it.
///
/// A credit note is a sales return, so its lines bring the goods **back**.
pub fn credit_note_with_items(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
    item_lines: &[stock::NewLine<'_>],
) -> Result<Posted> {
    credit_note_shared(conn, company, input, item_lines, None, None)
}

/// A credit note written in the currency the sale was written in; see [`sale_in_currency`].
pub fn credit_note_in_currency(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
    currency: &str,
    rate_micro: i64,
) -> Result<Posted> {
    let (code, plan) = fx_plan(conn, currency, rate_micro)?;
    credit_note_shared(conn, company, input, &[], Some(code.as_str()), Some(&plan))
}

fn credit_note_shared(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
    item_lines: &[stock::NewLine<'_>],
    currency: Option<&str>,
    plan: Option<&fx::Plan>,
) -> Result<Posted> {
    let party = input.party.trim();
    if party.is_empty() {
        return Err(BookselfError::validation(
            "party (customer) name is required",
        ));
    }
    let items = stock::prepare(conn, company, item_lines, stock::Flow::In)?;
    // The lines add up to what the goods are worth before the bill's discount; the discount
    // comes off the top and the tax is charged on what is left.
    let totals = totals_of(
        items.taxable(input.taxable)?,
        &input.discount,
        input.gst_rate_bp,
        input.round_off,
    )?;

    let mut notes = Vec::new();
    let (party_ledger, created) = ledger::ensure(
        conn,
        company.id,
        party,
        chart::GROUP_DEBTORS,
        input.place_of_supply,
        input.party_gstin,
    )?;
    if created {
        notes.push(format!("created new ledger {party:?} under Sundry Debtors"));
    }

    let sales = ledger::get(
        conn,
        company.id,
        input.sales_ledger.unwrap_or(chart::LEDGER_SALES),
    )?;

    let mut lines = vec![
        Line {
            ledger_id: sales.id,
            side: Side::Debit,
            amount: totals.taxable,
        },
        Line {
            ledger_id: party_ledger.id,
            side: Side::Credit,
            amount: totals.total,
        },
    ];

    if totals.tax > 0 {
        let (intra, note) = is_intra_state(
            company,
            party_ledger.state_code.as_deref(),
            input.place_of_supply,
        );
        if let Some(note) = note {
            notes.push(note);
        }
        if intra {
            let (cgst, sgst) = split_cgst_sgst(totals.tax);
            for (name, amount) in [
                (chart::LEDGER_CGST_OUTPUT, cgst),
                (chart::LEDGER_SGST_OUTPUT, sgst),
            ] {
                if amount > 0 {
                    lines.push(Line {
                        ledger_id: ledger::get(conn, company.id, name)?.id,
                        side: Side::Debit,
                        amount,
                    });
                }
            }
        } else {
            lines.push(Line {
                ledger_id: ledger::get(conn, company.id, chart::LEDGER_IGST_OUTPUT)?.id,
                side: Side::Debit,
                amount: totals.tax,
            });
        }
    }

    if let Some(line) =
        round_off_line(conn, company.id, Side::Credit, totals.round_off, &mut notes)?
    {
        lines.push(line);
    }

    // The bill's own figures become rupees here, and nowhere else: one rate for the whole
    // voucher, the paisa the rounding leaves over to Round Off.
    let mut fx: Fx<'_> = Fx::NONE;
    if let Some(plan) = plan {
        convert_legs(conn, company.id, &mut lines, plan, &mut notes)?;
        fx = Fx {
            currency,
            rate_micro: plan.rate_micro(),
            total: totals.total,
        };
    }

    let voucher = insert(
        conn,
        company,
        VoucherType::CreditNote,
        input.date,
        input.narration,
        input.number,
        &lines,
        &items.rows,
        adjust_in_rupees(&totals, Charges::NONE, 0, plan)?,
        None,
        fx,
    )?;
    notes.extend(stock::shortfalls(conn, &items.rows)?);
    Ok(Posted { voucher, notes })
}

/// Debit note (a purchase return): the purchase, reversed. Supplier **Dr** the total,
/// Purchase **Dr**... no: Purchase **Cr** the taxable value, GST input **Cr**, supplier
/// **Dr** the total. The mirror of [`credit_note`], on the purchase side.
pub fn debit_note(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
) -> Result<Posted> {
    debit_note_with_items(conn, company, input, &[])
}

/// The same debit note with the item lines behind it.
///
/// A debit note is a purchase return, so its lines take the goods **out**.
pub fn debit_note_with_items(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
    item_lines: &[stock::NewLine<'_>],
) -> Result<Posted> {
    debit_note_shared(conn, company, input, item_lines, None, None)
}

/// A debit note written in the currency the purchase was written in; see [`sale_in_currency`].
pub fn debit_note_in_currency(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
    currency: &str,
    rate_micro: i64,
) -> Result<Posted> {
    let (code, plan) = fx_plan(conn, currency, rate_micro)?;
    debit_note_shared(conn, company, input, &[], Some(code.as_str()), Some(&plan))
}

fn debit_note_shared(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
    item_lines: &[stock::NewLine<'_>],
    currency: Option<&str>,
    plan: Option<&fx::Plan>,
) -> Result<Posted> {
    let supplier = input.supplier.trim();
    if supplier.is_empty() {
        return Err(BookselfError::validation("supplier name is required"));
    }
    let items = stock::prepare(conn, company, item_lines, stock::Flow::Out)?;
    // The lines add up to what the goods are worth before the bill's discount; the discount
    // comes off the top and the tax is charged on what is left.
    let totals = totals_of(
        items.taxable(input.taxable)?,
        &input.discount,
        input.gst_rate_bp,
        input.round_off,
    )?;

    let mut notes = Vec::new();
    let (supplier_ledger, created) = ledger::ensure(
        conn,
        company.id,
        supplier,
        chart::GROUP_CREDITORS,
        input.place_of_supply,
        input.supplier_gstin,
    )?;
    if created {
        notes.push(format!(
            "created new ledger {supplier:?} under Sundry Creditors"
        ));
    }

    let purchases = ledger::get(
        conn,
        company.id,
        input.purchase_ledger.unwrap_or(chart::LEDGER_PURCHASE),
    )?;

    let mut lines = vec![
        Line {
            ledger_id: purchases.id,
            side: Side::Credit,
            amount: totals.taxable,
        },
        Line {
            ledger_id: supplier_ledger.id,
            side: Side::Debit,
            amount: totals.total,
        },
    ];

    if totals.tax > 0 {
        let (intra, note) = is_intra_state(
            company,
            supplier_ledger.state_code.as_deref(),
            input.place_of_supply,
        );
        if let Some(note) = note {
            notes.push(note);
        }
        if intra {
            let (cgst, sgst) = split_cgst_sgst(totals.tax);
            for (name, amount) in [
                (chart::LEDGER_CGST_INPUT, cgst),
                (chart::LEDGER_SGST_INPUT, sgst),
            ] {
                if amount > 0 {
                    lines.push(Line {
                        ledger_id: ledger::get(conn, company.id, name)?.id,
                        side: Side::Credit,
                        amount,
                    });
                }
            }
        } else {
            lines.push(Line {
                ledger_id: ledger::get(conn, company.id, chart::LEDGER_IGST_INPUT)?.id,
                side: Side::Credit,
                amount: totals.tax,
            });
        }
    }

    if let Some(line) = round_off_line(conn, company.id, Side::Debit, totals.round_off, &mut notes)?
    {
        lines.push(line);
    }

    // The bill's own figures become rupees here, and nowhere else: one rate for the whole
    // voucher, the paisa the rounding leaves over to Round Off.
    let mut fx: Fx<'_> = Fx::NONE;
    if let Some(plan) = plan {
        convert_legs(conn, company.id, &mut lines, plan, &mut notes)?;
        fx = Fx {
            currency,
            rate_micro: plan.rate_micro(),
            total: totals.total,
        };
    }

    let voucher = insert(
        conn,
        company,
        VoucherType::DebitNote,
        input.date,
        input.narration,
        input.number,
        &lines,
        &items.rows,
        adjust_in_rupees(&totals, Charges::NONE, 0, plan)?,
        None,
        fx,
    )?;
    notes.extend(stock::shortfalls(conn, &items.rows)?);
    Ok(Posted { voucher, notes })
}

// ---------------------------------------------------------------------------
// documents: an order each way, and the challan that sends the goods out
// ---------------------------------------------------------------------------

/// An order or a delivery challan, ready to be written.
///
/// A document names goods and a party and posts nothing: no ledger leg, no tax, no total in
/// money. Which way the goods face is the document's own business -- a challan takes them out
/// of the shop, an order only asks for them (`docs/order-scope.md`, decisions 1 and 2).
#[derive(Debug, Clone)]
pub struct DocumentInput<'a> {
    pub kind: VoucherType,
    /// The customer (a sales order or a challan) or the supplier (a purchase order).
    pub party: &'a str,
    pub date: Option<&'a str>,
    pub narration: &'a str,
    pub number: Option<&'a str>,
}

impl Default for DocumentInput<'_> {
    fn default() -> Self {
        Self {
            kind: VoucherType::SalesOrder,
            party: "",
            date: None,
            narration: "",
            number: None,
        }
    }
}

/// Post an order or a delivery challan.
///
/// The goods are item lines and nothing else: a document is the list of what is being asked
/// for or sent, so one with no lines is refused. A challan takes the goods out of the shelf --
/// that is the whole point of a challan -- and a short shelf warns rather than stops, the same
/// way a sale does. An order moves nothing at all.
pub fn document(
    conn: &Connection,
    company: &Company,
    input: &DocumentInput<'_>,
    item_lines: &[stock::NewLine<'_>],
) -> Result<Posted> {
    let kind = input.kind;
    if !kind.is_document() {
        return Err(BookselfError::validation(format!(
            "{} is a money voucher; post it with voucher::sale, voucher::purchase or \
             voucher::post so that its ledger legs are written",
            kind.as_str().replace('_', " ")
        )));
    }
    let party = input.party.trim();
    if party.is_empty() {
        return Err(BookselfError::validation(
            "a document is addressed to somebody: the party name is required",
        ));
    }

    // The sign only says which way the goods face: an order stores them inward and is never
    // replayed by the stock book; a challan stores them outward and is.
    let flow = if kind.is_challan() {
        stock::Flow::Out
    } else {
        stock::Flow::In
    };
    let items = stock::prepare(conn, company, item_lines, flow)?;
    let mut notes = Vec::new();
    if kind.is_challan() {
        notes.extend(stock::shortfalls(conn, &items.rows)?);
    }

    let voucher = insert(
        conn,
        company,
        kind,
        input.date,
        input.narration,
        input.number,
        &[],
        &items.rows,
        Adjust::NONE,
        Some(party),
        Fx::NONE,
    )?;
    Ok(Posted { voucher, notes })
}

/// Fields for a stock journal: a date, what it was for, and a number if the shop is bringing
/// one back from a file.
#[derive(Debug, Clone)]
pub struct StockJournalInput<'a> {
    pub date: Option<&'a str>,
    pub narration: &'a str,
    pub number: Option<&'a str>,
}

/// Post a stock journal: goods move and no money does.
///
/// The lines are **signed** -- positive brings goods in, negative takes them out -- and each one
/// is valued at the shelf's own moving average rather than at a rate typed on the form: a bag
/// that broke was worth what the books already said it was worth (m113).
///
/// It posts **no ledger leg at all**, which is the whole point: the trial balance, the profit &
/// loss, the GST returns and the ledgers never see it, because there is nothing to post. The
/// stock book and the item ledger do see it, and cancelling it puts the goods back exactly as
/// cancelling a sale does. A short shelf warns and the journal still posts: writing off the last
/// bag is precisely the moment the books should say the shelf was short.
pub fn stock_journal(
    conn: &Connection,
    company: &Company,
    input: &StockJournalInput<'_>,
    lines: &[stock::SignedLine<'_>],
) -> Result<Posted> {
    if lines.is_empty() {
        return Err(BookselfError::validation(
            "a stock journal needs at least one line: goods that did not move are not a journal",
        ));
    }
    let items = stock::prepare_signed(conn, company, lines)?;
    let voucher = insert(
        conn,
        company,
        VoucherType::StockJournal,
        input.date,
        input.narration,
        input.number,
        &[],
        &items.rows,
        Adjust::NONE,
        None,
        Fx::NONE,
    )?;
    // Read after the rows are in, so the note is about the shelf the journal leaves behind --
    // including the journal's own line, which is the one that can make it short. A sale warns
    // before it posts because its goods are leaving anyway; a write-off is the movement itself.
    let notes = stock::shortfalls(conn, &items.rows)?;
    Ok(Posted { voucher, notes })
}

/// Bill a delivery challan: the bill that billed it is named on the challan.
///
/// From that moment the **bill** is the document that moves the goods and the challan is a
/// paper trail (`docs/order-scope.md`, decision 4), so the goods are never taken off the shelf
/// twice. Refuses a voucher that is not a challan, a cancelled challan, a challan that is
/// already billed, and a number this shop does not have.
pub fn mark_billed(
    conn: &Connection,
    company_id: i64,
    challan_id: i64,
    invoice_number: &str,
) -> Result<Voucher> {
    let challan = fetch(conn, challan_id)?;
    if !challan.voucher_type.is_challan() {
        return Err(BookselfError::validation(format!(
            "{} {} is not a delivery challan, so it has no goods movement to hand over",
            challan.voucher_type.prefix(),
            challan.number
        )));
    }
    if challan.cancelled_at.is_some() {
        return Err(BookselfError::validation(format!(
            "delivery challan {} is cancelled; there is nothing left to bill",
            challan.number
        )));
    }
    if let Some(billed) = &challan.billed_as {
        return Err(BookselfError::validation(format!(
            "delivery challan {} is already billed as {billed}",
            challan.number
        )));
    }

    let number = invoice_number.trim();
    if number.is_empty() {
        return Err(BookselfError::validation(
            "name the bill that billed this challan",
        ));
    }
    let bill = get_by_number(conn, company_id, number)?;
    if bill.voucher_type.is_document() {
        return Err(BookselfError::validation(format!(
            "{number} is a {}, not a bill: a challan is billed by a sale or a credit note",
            bill.voucher_type.as_str().replace('_', " ")
        )));
    }

    conn.execute(
        "UPDATE voucher SET billed_as = ?1 WHERE id = ?2",
        params![number, challan_id],
    )?;
    fetch(conn, challan_id)
}

/// The challans nobody has billed yet, oldest first: the list a shop chases.
pub fn unbilled_challans(conn: &Connection, company_id: i64) -> Result<Vec<Voucher>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM voucher
         WHERE company_id = ?1 AND voucher_type = 'delivery_challan'
           AND cancelled_at IS NULL AND billed_as IS NULL
         ORDER BY date, id",
    )?;
    let ids = stmt.query_map([company_id], |row| row.get::<_, i64>(0))?;
    let mut out = Vec::new();
    for id in ids {
        out.push(fetch(conn, id?)?);
    }
    Ok(out)
}

fn transfer_with_kind(
    conn: &Connection,
    company: &Company,
    kind: VoucherType,
    input: &TransferInput<'_>,
) -> Result<Posted> {
    if input.amount <= 0 {
        return Err(BookselfError::validation(
            "amount must be greater than zero",
        ));
    }
    let source = ledger::get(conn, company.id, input.from)?;
    let destination = ledger::get(conn, company.id, input.to)?;
    if source.id == destination.id {
        return Err(BookselfError::validation(
            "from and to accounts must be different",
        ));
    }

    let lines = vec![
        Line {
            ledger_id: source.id,
            side: Side::Credit,
            amount: input.amount,
        },
        Line {
            ledger_id: destination.id,
            side: Side::Debit,
            amount: input.amount,
        },
    ];
    let voucher = insert(
        conn,
        company,
        kind,
        input.date,
        input.narration,
        input.number,
        &lines,
        &[],
        Adjust::NONE,
        None,
        Fx::NONE,
    )?;
    Ok(Posted {
        voucher,
        notes: Vec::new(),
    })
}

/// Pay money out: `from` is credited (e.g. Bank), `to` is debited (e.g. a creditor).
pub fn payment(conn: &Connection, company: &Company, input: &TransferInput<'_>) -> Result<Posted> {
    transfer_with_kind(conn, company, VoucherType::Payment, input)
}

/// Receive money: `from` is credited (a debtor), `to` is debited (Cash/Bank).
pub fn receipt(conn: &Connection, company: &Company, input: &TransferInput<'_>) -> Result<Posted> {
    transfer_with_kind(conn, company, VoucherType::Receipt, input)
}

/// Cash ↔ bank movement.
pub fn contra(conn: &Connection, company: &Company, input: &TransferInput<'_>) -> Result<Posted> {
    transfer_with_kind(conn, company, VoucherType::Contra, input)
}

// ---------------------------------------------------------------------------
// the reversing journal (m81)
// ---------------------------------------------------------------------------

/// The series a reversal's number is drawn from: `RJ-0001`.
///
/// Its own, so a reversal never takes a journal's number and a journal never takes a reversal's
/// -- the two are counted in the same table, and one series eating the other's numbers is the
/// kind of thing a shopkeeper notices a year later, on a printout.
pub const REVERSAL_PREFIX: &str = "RJ";

/// Input for [`reversing_journal`].
///
/// The two legs are the entry's, exactly as [`JournalInput`] takes them; what it adds is the day
/// the entry is to be taken back on, and why.
#[derive(Debug, Clone, Default)]
pub struct ReversingInput<'a> {
    pub debit: &'a str,
    pub credit: &'a str,
    pub amount: i64,
    pub date: Option<&'a str>,
    pub narration: &'a str,
    /// The day the entry is taken back on: the day it was written, or a later one. It is a
    /// voucher date like any other, so it has to sit inside the financial year.
    pub reversal_date: &'a str,
    /// Why it is being taken back. Kept in the reversal's own narration, where every other
    /// voucher keeps its words: a cancel reason has a column of its own because cancelling
    /// empties the voucher, while a reversal is a voucher and speaks for itself.
    pub reason: &'a str,
    pub number: Option<&'a str>,
}

/// What [`reversing_journal`] wrote: the entry, and the entry that takes it back.
///
/// Two vouchers, not one with a flag, because that is what the books are: a wrong entry is a
/// voucher somebody can read, and so is the correction. Nothing is deleted and nothing is edited
/// -- an accountant's habit, and the reason a cancellation keeps its row too.
#[derive(Debug, Clone)]
pub struct Reversed {
    pub original: Voucher,
    pub reversal: Voucher,
    pub notes: Vec<String>,
}

/// Post an entry and its own opposite, dated the day it is to be taken back.
///
/// The pair is written in **one transaction**: a half-written reversal would be worse than a
/// refused one, because the books would then hold a debit with nothing on the other side of the
/// story. Both vouchers are live the moment the call returns, which is the decision behind this
/// report -- nothing posts itself later, behind the shopkeeper's back, when the app happens to be
/// open on that date.
///
/// The two-legs rule is not touched: the debit and the credit are two different ledgers, the
/// amount is greater than zero, and the legs balance -- the journal's rules, asked once of the
/// entry and once of its reversal.
pub fn reversing_journal(
    conn: &Connection,
    company: &Company,
    input: &ReversingInput<'_>,
) -> Result<Reversed> {
    if input.amount <= 0 {
        return Err(BookselfError::validation(
            "amount must be greater than zero",
        ));
    }
    let debit = ledger::get(conn, company.id, input.debit)?;
    let credit = ledger::get(conn, company.id, input.credit)?;
    if debit.id == credit.id {
        return Err(BookselfError::validation(
            "debit and credit ledgers must be different",
        ));
    }
    let reason = input.reason.trim();
    if reason.is_empty() {
        return Err(BookselfError::validation(
            "a reversal needs a reason — it is what the entry that takes the first one back \
             keeps, and what a reader a year later asks for",
        ));
    }

    let day = match input.date {
        Some(value) if !value.trim().is_empty() => dates::validate(value)?,
        _ => dates::today(),
    };
    if input.reversal_date.trim().is_empty() {
        return Err(BookselfError::validation(
            "pick the day the entry is to be taken back on",
        ));
    }
    let on = dates::validate(input.reversal_date)?;
    if on < day {
        return Err(BookselfError::validation(format!(
            "the reversal date {on} is before the entry it reverses ({day}); an entry can be \
             taken back on the day it was written or later, never earlier"
        )));
    }
    let (fy_start, fy_end) = fiscal_year_range(company)?;
    if !dates::within(&on, &fy_start, &fy_end) {
        return Err(BookselfError::validation(format!(
            "reversal date {on} is outside the financial year {fy_start}..{fy_end} of {:?}. \
             The reversal is a voucher of this year, not of the next one.",
            company.name
        )));
    }
    let number = next_reversal_number(conn, company.id, &fy_start, &fy_end)?;

    let tx = conn.unchecked_transaction()?;
    let lines = vec![
        Line {
            ledger_id: debit.id,
            side: Side::Debit,
            amount: input.amount,
        },
        Line {
            ledger_id: credit.id,
            side: Side::Credit,
            amount: input.amount,
        },
    ];
    let original = insert_rows(
        &tx,
        company,
        VoucherType::Journal,
        input.date,
        input.narration,
        input.number,
        &lines,
        &[],
        Adjust::NONE,
        None,
        Fx::NONE,
    )?;

    // The same two ledgers, the other way round, on the day it is to be taken back.
    let back = vec![
        Line {
            ledger_id: credit.id,
            side: Side::Debit,
            amount: input.amount,
        },
        Line {
            ledger_id: debit.id,
            side: Side::Credit,
            amount: input.amount,
        },
    ];
    let narration = format!("Reversal of {}: {reason}", original.number);
    let reversal = insert_rows(
        &tx,
        company,
        VoucherType::Journal,
        Some(&on),
        &narration,
        Some(number.as_str()),
        &back,
        &[],
        Adjust::NONE,
        None,
        Fx::NONE,
    )?;
    tx.execute(
        "UPDATE voucher SET reversal_of = ?1 WHERE id = ?2",
        params![original.id, reversal.id],
    )?;
    tx.commit()?;

    let reversal = fetch(conn, reversal.id)?;
    let notes = vec![
        format!("{} posted for {}", original.number, original.date),
        format!(
            "{} takes it back on {}: {reason}",
            reversal.number, reversal.date
        ),
    ];
    Ok(Reversed {
        original,
        reversal,
        notes,
    })
}

/// The entry that takes this one back, if there is one: cancelled or not.
///
/// It is the pair read from the other end -- the reversal holds the link -- so a caller asks the
/// books rather than remembering what it posted.
pub fn reversed_by(conn: &Connection, voucher_id: i64) -> Result<Option<Voucher>> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM voucher WHERE reversal_of = ?1 ORDER BY id LIMIT 1",
            [voucher_id],
            |row| row.get(0),
        )
        .optional()?;
    match found {
        Some(id) => Ok(Some(fetch(conn, id)?)),
        None => Ok(None),
    }
}

/// The next number in the reversal's own series, inside the financial year: `RJ-0003`.
///
/// Only numbers that carry the prefix are counted, which is the whole point of the series: the
/// journals beside them are numbered `JRN-`, and the two runs climb independently.
fn next_reversal_number(
    conn: &Connection,
    company_id: i64,
    start: &str,
    end: &str,
) -> Result<String> {
    let mut stmt = conn.prepare(
        "SELECT number FROM voucher
         WHERE company_id = ?1 AND voucher_type = ?2 AND date BETWEEN ?3 AND ?4",
    )?;
    let rows = stmt.query_map(
        params![company_id, VoucherType::Journal.as_str(), start, end],
        |row| row.get::<_, String>(0),
    )?;

    let series = format!("{REVERSAL_PREFIX}-");
    let mut highest = 0_i64;
    for number in rows {
        let number = number?;
        let Some(suffix) = number.strip_prefix(series.as_str()) else {
            continue;
        };
        if let Ok(value) = suffix.parse::<i64>() {
            highest = highest.max(value);
        }
    }
    Ok(format!("{REVERSAL_PREFIX}-{:04}", highest + 1))
}

/// Two-line adjustment entry.
pub fn journal(conn: &Connection, company: &Company, input: &JournalInput<'_>) -> Result<Posted> {
    if input.amount <= 0 {
        return Err(BookselfError::validation(
            "amount must be greater than zero",
        ));
    }
    let debit = ledger::get(conn, company.id, input.debit)?;
    let credit = ledger::get(conn, company.id, input.credit)?;
    if debit.id == credit.id {
        return Err(BookselfError::validation(
            "debit and credit ledgers must be different",
        ));
    }

    let lines = vec![
        Line {
            ledger_id: debit.id,
            side: Side::Debit,
            amount: input.amount,
        },
        Line {
            ledger_id: credit.id,
            side: Side::Credit,
            amount: input.amount,
        },
    ];
    let voucher = insert(
        conn,
        company,
        VoucherType::Journal,
        input.date,
        input.narration,
        input.number,
        &lines,
        &[],
        Adjust::NONE,
        None,
        Fx::NONE,
    )?;
    Ok(Posted {
        voucher,
        notes: Vec::new(),
    })
}

/// Post an arbitrary multi-line voucher by ledger name. Unknown ledgers are an
/// error here — the desktop "advanced" screen should not silently invent accounts.
pub fn post_lines(
    conn: &Connection,
    company: &Company,
    kind: VoucherType,
    date: Option<&str>,
    narration: &str,
    number: Option<&str>,
    lines: &[LineInput<'_>],
) -> Result<Voucher> {
    let mut resolved = Vec::with_capacity(lines.len());
    for line in lines {
        let ledger = ledger::get(conn, company.id, line.ledger)?;
        resolved.push(Line {
            ledger_id: ledger.id,
            side: line.side,
            amount: line.amount,
        });
    }
    insert(
        conn,
        company,
        kind,
        date,
        narration,
        number,
        &resolved,
        &[],
        Adjust::NONE,
        None,
        Fx::NONE,
    )
}

/// What a bill remembers besides its legs, read back from the row.
///
/// The discount and the round-off are **columns** as well as legs ([`Adjust::round_off`] is
/// both), which is why [`replay`] has to read them: a replayed bill should print the same
/// discount line as the bill it came from.
pub fn adjust_of(conn: &Connection, voucher_id: i64) -> Result<Adjust> {
    conn.query_row(
        "SELECT discount_paise, round_off_paise, transport_paise, pf_paise, testing_paise,
                tcs_bp, tcs_paise
         FROM voucher WHERE id = ?1",
        params![voucher_id],
        |row| {
            Ok(Adjust {
                discount: row.get(0)?,
                round_off: row.get(1)?,
                charges: Charges {
                    transport: row.get(2)?,
                    packing: row.get(3)?,
                    testing: row.get(4)?,
                },
                tcs_bp: row.get(5)?,
                tcs: row.get(6)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| BookselfError::not_found(format!("voucher {voucher_id} not found")))
}

/// Which way the goods face for a voucher type.
///
/// The engine's own directions, read off the typed posters: a sale and a debit note take goods
/// out, a purchase and a credit note bring them back, and a challan goes out while an order is
/// only ever inward (and is never replayed by the stock book).
fn flow_for(kind: VoucherType) -> stock::Flow {
    match kind {
        VoucherType::Sale | VoucherType::DebitNote | VoucherType::DeliveryChallan => {
            stock::Flow::Out
        }
        _ => stock::Flow::In,
    }
}

/// Post a voucher **exactly as it is written**: its ledger legs by name, its goods by name.
///
/// This is the replay door, and it has one caller: the vouchers file ([`crate::vouchers`]). It
/// re-derives nothing -- the legs are the legs -- so the voucher that comes out of it is the
/// voucher that went in, paisa for paisa. It does **not** bypass the engine: the writing still
/// goes through [`insert`], so the two-legs rule, the balance, the financial year, the number
/// and the stock movement are checked exactly as they are when a shopkeeper presses a button.
///
/// `adjust` is carried as **columns only** -- [`insert`] is handed [`Adjust::NONE`] -- because
/// the round-off leg is already in `lines`, and adding it again would double it. The discount,
/// the charges and the TCS rate are not legs at all: they are figures the paper reads back, and
/// they are written straight to their columns.
#[allow(clippy::too_many_arguments)]
pub fn replay(
    conn: &Connection,
    company: &Company,
    kind: VoucherType,
    date: Option<&str>,
    narration: &str,
    number: Option<&str>,
    lines: &[LineInput<'_>],
    item_lines: &[stock::NewLine<'_>],
    party: Option<&str>,
    adjust: Adjust,
    fx: Fx<'_>,
) -> Result<Voucher> {
    let mut resolved = Vec::with_capacity(lines.len());
    for line in lines {
        let ledger = ledger::get(conn, company.id, line.ledger)?;
        resolved.push(Line {
            ledger_id: ledger.id,
            side: line.side,
            amount: line.amount,
        });
    }
    // A stock journal's lines each carry their own sign, and the file keeps it: what stood on
    // the shelf is what stands there again, so the file's rate is the line's rate and nothing is
    // re-valued at today's average on the way back in (m113).
    let items = if kind.moves_stock_only() {
        let signed: Vec<stock::SignedLine<'_>> = item_lines
            .iter()
            .map(|line| stock::SignedLine {
                item: line.item,
                quantity: line.quantity,
                rate: Some(line.rate),
            })
            .collect();
        stock::prepare_signed(conn, company, &signed)?
    } else {
        stock::prepare(conn, company, item_lines, flow_for(kind))?
    };

    // Only a document is addressed to somebody; on a money voucher the party is one of its
    // legs, and the column stays empty.
    let party = party.map(str::trim).filter(|name| !name.is_empty());
    let party = if kind.is_document() { party } else { None };

    // A caller that already holds a transaction (the vouchers file brings a whole shop back
    // in one) writes inside it, so the import stays all or nothing. On its own, this opens
    // its own -- SQLite has no nested transactions, so the choice has to be made here.
    let own = conn.is_autocommit();
    let tx = if own {
        Some(conn.unchecked_transaction()?)
    } else {
        None
    };
    let target: &Connection = match &tx {
        Some(open) => open,
        None => conn,
    };

    let voucher = insert_rows(
        target,
        company,
        kind,
        date,
        narration,
        number,
        &resolved,
        &items.rows,
        Adjust::NONE,
        party,
        fx,
    )?;

    // What the bill remembers besides its legs. It is written after the rows for the reason the
    // doc above gives: the lines were posted with `Adjust::NONE`, and only the columns carry the
    // discount, the charges, the TCS rate and the paisa the rounding moved.
    if adjust != Adjust::NONE {
        target.execute(
            "UPDATE voucher SET discount_paise = ?1, round_off_paise = ?2, transport_paise = ?3,
                    pf_paise = ?4, testing_paise = ?5, tcs_bp = ?6, tcs_paise = ?7
             WHERE id = ?8",
            params![
                adjust.discount,
                adjust.round_off,
                adjust.charges.transport,
                adjust.charges.packing,
                adjust.charges.testing,
                adjust.tcs_bp,
                adjust.tcs,
                voucher.id
            ],
        )?;
    }
    if let Some(open) = tx {
        open.commit()?;
    }
    Ok(voucher)
}

// ---------------------------------------------------------------------------
// querying
// ---------------------------------------------------------------------------

/// Filter for [`list`]. All fields optional.
#[derive(Debug, Clone, Default)]
pub struct VoucherFilter<'a> {
    pub kind: Option<VoucherType>,
    pub date_from: Option<&'a str>,
    pub date_to: Option<&'a str>,
    pub limit: Option<i64>,
    /// Show cancelled (voided) vouchers too. `false` by default: the day book and the
    /// voucher pickers show live vouchers only. The audit screen opts in.
    pub include_cancelled: bool,
}

pub fn list(
    conn: &Connection,
    company_id: i64,
    filter: &VoucherFilter<'_>,
) -> Result<Vec<Voucher>> {
    let (clauses, mut args) = filter_clauses(filter)?;
    let mut sql =
        format!("SELECT id FROM voucher WHERE company_id = ?1{clauses} ORDER BY date, id");
    if let Some(limit) = filter.limit {
        sql.push_str(&format!(" LIMIT ?{}", args.len() + 2));
        args.push(Box::new(limit));
    }

    let mut stmt = conn.prepare(&sql)?;
    let args = bound(company_id, args);
    let params: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
    let ids = stmt.query_map(params.as_slice(), |row| row.get::<_, i64>(0))?;
    let mut vouchers = Vec::new();
    for id in ids {
        vouchers.push(fetch(conn, id?)?);
    }
    Ok(vouchers)
}

/// One row per voucher: what the day book and the cancel screen list.
///
/// Same filters and same order as [`list`] -- `summaries_agree_with_the_full_list` in
/// `tests/summaries.rs` holds the two together -- but the total is read off the voucher row,
/// where `post` wrote it, instead of added up from the legs.
///
/// That one change is what makes a count across a lakh vouchers a scan of a lakh rows rather
/// than a join against thirty-six lakh legs (schema v18): the figure was already known when the
/// voucher went in, and nothing about the book has ever changed it since.
pub fn summaries(
    conn: &Connection,
    company_id: i64,
    filter: &VoucherFilter<'_>,
) -> Result<Vec<VoucherSummary>> {
    let (clauses, mut args) = filter_clauses(filter)?;
    let mut sql = format!(
        "SELECT v.id, v.voucher_type, v.number, v.date, v.narration,
                v.cancelled_at, v.cancel_reason,
                v.total_paise AS total
         FROM voucher v
         WHERE v.company_id = ?1{clauses}
         ORDER BY v.date, v.id"
    );
    if let Some(limit) = filter.limit {
        sql.push_str(&format!(" LIMIT ?{}", args.len() + 2));
        args.push(Box::new(limit));
    }

    let mut stmt = conn.prepare(&sql)?;
    let args = bound(company_id, args);
    let params: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
    let rows = stmt.query_map(params.as_slice(), |row| {
        let kind: String = row.get("voucher_type")?;
        Ok(VoucherSummary {
            id: row.get("id")?,
            voucher_type: VoucherType::parse(&kind).unwrap_or(VoucherType::Journal),
            number: row.get("number")?,
            date: row.get("date")?,
            narration: row.get("narration")?,
            total: row.get("total")?,
            cancelled_at: row.get("cancelled_at")?,
            cancel_reason: row.get("cancel_reason")?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// The `AND ...` clauses a [`VoucherFilter`] contributes, plus the values they bind.
///
/// Placeholders start at `?2`, because `?1` is always the company id. [`list`] and
/// [`summaries`] both build their query from this, so a filter cannot mean one thing to
/// the day book and another to the cancel screen.
fn filter_clauses(filter: &VoucherFilter<'_>) -> Result<(String, Vec<Box<dyn rusqlite::ToSql>>)> {
    let mut clauses = String::new();
    let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

    if !filter.include_cancelled {
        clauses.push_str(" AND cancelled_at IS NULL");
    }
    if let Some(kind) = filter.kind {
        clauses.push_str(&format!(" AND voucher_type = ?{}", args.len() + 2));
        args.push(Box::new(kind.as_str().to_string()));
    }
    if let Some(from) = filter.date_from.filter(|s| !s.trim().is_empty()) {
        clauses.push_str(&format!(" AND date >= ?{}", args.len() + 2));
        args.push(Box::new(dates::validate(from)?));
    }
    if let Some(to) = filter.date_to.filter(|s| !s.trim().is_empty()) {
        clauses.push_str(&format!(" AND date <= ?{}", args.len() + 2));
        args.push(Box::new(dates::validate(to)?));
    }
    Ok((clauses, args))
}

/// Bind the company id in slot `?1`, then whatever the filter contributed.
fn bound(company_id: i64, args: Vec<Box<dyn rusqlite::ToSql>>) -> Vec<Box<dyn rusqlite::ToSql>> {
    let mut all: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(company_id)];
    all.extend(args);
    all
}

/// One voucher by id, cancelled or not.
///
/// The bill screen prints a voucher the shopkeeper picked from the list, so it needs the
/// voucher the row stood for, exactly as posted.
pub fn get(conn: &Connection, voucher_id: i64) -> Result<Voucher> {
    fetch(conn, voucher_id)
}

/// One voucher by its number (`SAL-0001`), matched however it is capitalised.
pub fn get_by_number(conn: &Connection, company_id: i64, number: &str) -> Result<Voucher> {
    let id = conn
        .query_row(
            "SELECT id FROM voucher WHERE company_id = ?1 AND number = ?2 COLLATE NOCASE",
            params![company_id, number.trim()],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
        .ok_or_else(|| BookselfError::not_found(format!("voucher {number:?} not found")))?;
    fetch(conn, id)
}

// ---------------------------------------------------------------------------
// cancellation
// ---------------------------------------------------------------------------

/// Cancel a voucher, recording why. It stays in the database — an audit trail must
/// keep wrong entries — but every report ignores it and [`list`] hides it unless
/// [`VoucherFilter::include_cancelled`] is set.
///
/// A voucher can be cancelled once. Cancelling an already cancelled voucher is an
/// error rather than a silent no-op, so the UI can say so plainly.
pub fn cancel(conn: &Connection, voucher_id: i64, reason: &str) -> Result<()> {
    cancel_at(conn, voucher_id, reason, &db::now_iso())
}

/// [`cancel`] with an explicit timestamp: for backdated cancellations entered from a
/// paper trail, and for tests that need a fixed clock.
pub fn cancel_at(conn: &Connection, voucher_id: i64, reason: &str, at: &str) -> Result<()> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(BookselfError::validation(
            "a cancellation reason is required — it is what the audit trail keeps",
        ));
    }
    if at.trim().is_empty() {
        return Err(BookselfError::validation("cancellation timestamp is empty"));
    }

    let current: Option<Option<String>> = conn
        .query_row(
            "SELECT cancelled_at FROM voucher WHERE id = ?1",
            [voucher_id],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()?;
    match current {
        None => {
            return Err(BookselfError::not_found(format!(
                "voucher {voucher_id} not found"
            )))
        }
        Some(Some(_)) => return Err(already_cancelled(voucher_id)),
        Some(None) => {}
    }

    // The WHERE clause makes the write itself the guard, so two windows cancelling
    // the same voucher at once cannot both "succeed".
    // Who and what, before the row is voided: the log says the number, not the id.
    let (company_id, number, date): (i64, String, String) = conn.query_row(
        "SELECT company_id, number, date FROM voucher WHERE id = ?1",
        [voucher_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;

    // A reversed entry cannot be voided on its own (m81): the pair is the record, and voiding
    // half of it leaves the books saying something neither the shop nor its accountant can read.
    // The way back is the reversal itself -- cancel that, and the entry stands again.
    if let Some(reversal) = reversed_by(conn, voucher_id)?.filter(|row| !row.is_cancelled()) {
        return Err(BookselfError::validation(format!(
            "voucher {number} is reversed by {}; cancel that reversal first and the entry \
             stands again",
            reversal.number
        )));
    }

    let changed = conn.execute(
        "UPDATE voucher SET cancelled_at = ?1, cancel_reason = ?2
         WHERE id = ?3 AND cancelled_at IS NULL",
        params![at.trim(), reason, voucher_id],
    )?;
    if changed == 0 {
        return Err(already_cancelled(voucher_id));
    }
    // Out of the books, still in the file: the voucher's jod comes out of the running balances
    // (schema v18). Its `total_paise` and `entry_count` stay as they are, because the counts are
    // of what the shop wrote -- a cancelled voucher is still a voucher it wrote.
    crate::balances::apply(conn, voucher_id, -1)?;
    editlog::record(
        conn,
        company_id,
        editlog::Kind::Voucher,
        editlog::Action::Cancelled,
        &number,
        &format!("{date} · {reason}"),
    )?;
    Ok(())
}

fn already_cancelled(voucher_id: i64) -> BookselfError {
    BookselfError::validation(format!("voucher {voucher_id} is already cancelled"))
}

/// Cancelled vouchers of a company, most recently cancelled first — the audit list
/// behind "show me what I voided this month".
pub fn cancelled(conn: &Connection, company_id: i64) -> Result<Vec<Voucher>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM voucher
         WHERE company_id = ?1 AND cancelled_at IS NOT NULL
         ORDER BY cancelled_at DESC, id DESC",
    )?;
    let ids = stmt.query_map([company_id], |row| row.get::<_, i64>(0))?;
    let mut out = Vec::new();
    for id in ids {
        out.push(fetch(conn, id?)?);
    }
    Ok(out)
}

/// Count of live (not cancelled) vouchers in a company — a dashboard figure, so a
/// cancelled voucher must not inflate it.
pub fn count(conn: &Connection, company_id: i64) -> Result<i64> {
    let count = conn.query_row(
        "SELECT COUNT(*) FROM voucher WHERE company_id = ?1 AND cancelled_at IS NULL",
        [company_id],
        |row| row.get(0),
    )?;
    Ok(count)
}

/// Count of cancelled vouchers, so the UI can badge the audit screen.
pub fn count_cancelled(conn: &Connection, company_id: i64) -> Result<i64> {
    let count = conn.query_row(
        "SELECT COUNT(*) FROM voucher WHERE company_id = ?1 AND cancelled_at IS NOT NULL",
        [company_id],
        |row| row.get(0),
    )?;
    Ok(count)
}

// ---------------------------------------------------------------------------
// entry screen helpers: quote before posting, and the next number
// ---------------------------------------------------------------------------

/// What a sale or purchase will do, worked out **without writing anything**.
///
/// The voucher screens need the tax split and the grand total while the user is still
/// typing, and they must be the same numbers the post will produce. Both go through
/// [`tax_for`], [`split_cgst_sgst`] and [`is_intra_state`], so there is one arithmetic
/// and `quote_matches_the_posted_voucher` in `tests/entry.rs` holds it to that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GstQuote {
    /// What the goods were worth before the discount, in paise.
    pub gross: i64,
    /// Paise taken off the top before the tax. Zero when the bill gave none.
    pub discount: i64,
    /// What the goods were worth after the discount: what the tax is charged on.
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
    /// Paise the rounded total moved; positive when it was rounded up.
    pub round_off: i64,
    /// Taxable + all tax + round-off: what the party owes or is owed.
    pub total: i64,
    /// Notes the UI should show next to the form (e.g. "assumed intra-state supply").
    pub notes: Vec<String>,
}

impl GstQuote {
    /// CGST + SGST + IGST.
    pub fn tax(&self) -> i64 {
        self.cgst + self.sgst + self.igst
    }

    /// True when the quote carries no IGST, i.e. the supply is inside one state.
    pub fn is_intra_state(&self) -> bool {
        self.igst == 0
    }
}

/// Quote a sale: party **Dr** the total, sales **Cr** taxable, GST output **Cr**.
///
/// Reads only. A party that does not exist yet is quoted as the post would treat it —
/// using [`SaleInput::place_of_supply`] as the state — and the ledger is created by
/// [`sale`], not here.
pub fn quote_sale(conn: &Connection, company: &Company, input: &SaleInput<'_>) -> Result<GstQuote> {
    quote_sale_charged(conn, company, input, Charges::NONE, 0)
}

/// The same preview, for a bill that adds charges and collects TCS (m103).
///
/// The screen must promise exactly what the post will write, so both go through
/// [`totals_with`]: the charges show up inside the taxable value and the TCS after the tax.
pub fn quote_sale_charged(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
    charges: Charges,
    tcs_bp: i64,
) -> Result<GstQuote> {
    let party = input.party.trim();
    if party.is_empty() {
        return Err(BookselfError::validation(
            "party (customer) name is required",
        ));
    }
    if input.taxable <= 0 {
        return Err(BookselfError::validation(
            "amount must be greater than zero",
        ));
    }
    let party_state = match ledger::find(conn, company.id, party)? {
        Some(existing) => existing.state_code,
        None => clean_state(input.place_of_supply),
    };
    quote(
        company,
        input.taxable,
        &input.discount,
        input.gst_rate_bp,
        input.round_off,
        party_state.as_deref(),
        input.place_of_supply,
        charges,
        tcs_bp,
    )
}

/// Quote a purchase: purchase **Dr** taxable, GST input **Dr**, supplier **Cr** total.
///
/// Reads only, exactly like [`quote_sale`].
pub fn quote_purchase(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
) -> Result<GstQuote> {
    let supplier = input.supplier.trim();
    if supplier.is_empty() {
        return Err(BookselfError::validation("supplier name is required"));
    }
    if input.taxable <= 0 {
        return Err(BookselfError::validation(
            "amount must be greater than zero",
        ));
    }
    let supplier_state = match ledger::find(conn, company.id, supplier)? {
        Some(existing) => existing.state_code,
        None => clean_state(input.place_of_supply),
    };
    quote(
        company,
        input.taxable,
        &input.discount,
        input.gst_rate_bp,
        input.round_off,
        supplier_state.as_deref(),
        input.place_of_supply,
        Charges::NONE,
        0,
    )
}

/// The arithmetic behind both quotes.
/// The preview of a bill written in another currency: the figures the post will actually write.
///
/// A quote is worked out in the bill's own money, because that is what the shopkeeper typed.
/// This converts it the way [`convert_legs`] converts a bill's legs -- every figure at the one
/// rate, half-up, and the paisa the rounding leaves over folded into the round-off figure --
/// so the window cannot promise a figure the books will not take. It is the same arithmetic in
/// two shapes, which is why `tests/forex.rs` holds the two against each other.
pub fn quote_at_rate(
    conn: &Connection,
    quote: GstQuote,
    currency: &str,
    rate_micro: i64,
) -> Result<GstQuote> {
    let (code, plan) = fx_plan(conn, currency, rate_micro)?;
    // What the bill says about itself, read before the conversion overwrites the figures.
    let foreign = fx::foreign(conn, Some(&code), plan.rate_micro(), quote.total);
    let mut notes = quote.notes;

    let mut converted = GstQuote {
        gross: plan.convert(quote.gross)?,
        discount: plan.convert(quote.discount)?,
        taxable: plan.convert(quote.taxable)?,
        cgst: plan.convert(quote.cgst)?,
        sgst: plan.convert(quote.sgst)?,
        igst: plan.convert(quote.igst)?,
        round_off: plan.convert(quote.round_off)?,
        total: plan.convert(quote.total)?,
        notes: Vec::new(),
    };

    // The paisa the rounding leaves over, added to the round-off figure exactly as the post
    // adds it to the round-off leg: the response of a bill that does not add up is Round Off,
    // never a customer's balance (docs/forex-scope.md, F1).
    let sum =
        converted.taxable + converted.cgst + converted.sgst + converted.igst + converted.round_off;
    let gap = converted.total - sum;
    converted.round_off += gap;

    if let Some(foreign) = foreign {
        notes.push(format!(
            "billed in {} at {}: the figures below are rupees{}",
            foreign.label(),
            foreign.rate_text(),
            if gap == 0 {
                String::new()
            } else {
                format!(
                    ", with {} the rounding left over on {}",
                    crate::money::format_paise(gap.abs()),
                    chart::LEDGER_ROUND_OFF
                )
            }
        ));
    }
    converted.notes = notes;
    Ok(converted)
}

// Nine, for the same reason: the goods, the discount, the rate, the rounding, the two states that
// decide CGST against IGST, the charges and the TCS. Every one is a figure the caller has just
// worked out, and there is no struct they belong to yet.
#[allow(clippy::too_many_arguments)]
fn quote(
    company: &Company,
    gross: i64,
    discount: &Discount,
    gst_rate_bp: i64,
    round_off: bool,
    party_state: Option<&str>,
    place_of_supply: Option<&str>,
    charges: Charges,
    tcs_bp: i64,
) -> Result<GstQuote> {
    // The same arithmetic the post does, so the screen cannot promise a figure the books
    // will not take -- charges and TCS included (m103).
    let totals = totals_with(gross, discount, gst_rate_bp, round_off, charges, tcs_bp)?;
    let mut notes = Vec::new();
    let (cgst, sgst, igst) = if totals.tax == 0 {
        (0, 0, 0)
    } else {
        let (intra, note) = is_intra_state(company, party_state, place_of_supply);
        if let Some(note) = note {
            notes.push(note);
        }
        if intra {
            let (cgst, sgst) = split_cgst_sgst(totals.tax);
            (cgst, sgst, 0)
        } else {
            (0, 0, totals.tax)
        }
    };
    Ok(GstQuote {
        gross: totals.gross,
        discount: totals.discount,
        taxable: totals.taxable,
        cgst,
        sgst,
        igst,
        round_off: totals.round_off,
        total: totals.total,
        notes,
    })
}

fn clean_state(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|state| !state.is_empty())
        .map(str::to_string)
}

/// The number the next voucher of this kind will get, e.g. `SAL-0007`.
///
/// Nothing is reserved: the screens show it, and the post computes it again, so a
/// number can never be skipped just because a form was opened and closed.
pub fn next_number_preview(
    conn: &Connection,
    company: &Company,
    kind: VoucherType,
) -> Result<String> {
    let (start, end) = fiscal_year_range(company)?;
    next_number(conn, company.id, kind, &start, &end)
}

// ---------------------------------------------------------------------------
// entry screen helpers: the two-leg vouchers, quoted before posting
// ---------------------------------------------------------------------------

/// One leg of a voucher, as the entry screen should show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerLeg {
    /// The ledger name, exactly as the chart of accounts stores it.
    pub ledger: String,
    pub side: Side,
    pub amount: i64,
}

/// What a receipt, payment, contra or journal will do, worked out **without writing**.
///
/// `legs` comes back in the order the engine stores the lines, so a screen can show
/// the quote and the audit trail side by side without re-sorting anything.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegQuote {
    pub legs: Vec<LedgerLeg>,
    pub notes: Vec<String>,
}

impl LegQuote {
    pub fn debit_total(&self) -> i64 {
        self.legs
            .iter()
            .filter(|leg| leg.side == Side::Debit)
            .map(|leg| leg.amount)
            .sum()
    }

    pub fn credit_total(&self) -> i64 {
        self.legs
            .iter()
            .filter(|leg| leg.side == Side::Credit)
            .map(|leg| leg.amount)
            .sum()
    }

    /// True when both sides add up: the engine refuses anything else, so this is the
    /// screen's proof that the post will be accepted.
    pub fn balanced(&self) -> bool {
        self.debit_total() == self.credit_total()
    }
}

/// Quote a credit note: the sale's own arithmetic, because a note reverses a sale and must
/// carry the same tax split. Reads only, exactly like [`quote_sale`].
pub fn quote_credit_note(
    conn: &Connection,
    company: &Company,
    input: &SaleInput<'_>,
) -> Result<GstQuote> {
    quote_sale(conn, company, input)
}

/// Quote a debit note: the purchase's arithmetic. Reads only.
pub fn quote_debit_note(
    conn: &Connection,
    company: &Company,
    input: &PurchaseInput<'_>,
) -> Result<GstQuote> {
    quote_purchase(conn, company, input)
}

/// Quote a receipt, payment or contra: `from` is **Cr**, `to` is **Dr**.
///
/// Reads only, and refuses the same input [`receipt`], [`payment`] and [`contra`] would
/// refuse, so the form cannot show a total for a voucher that will not post.
pub fn quote_transfer(
    conn: &Connection,
    company: &Company,
    input: &TransferInput<'_>,
) -> Result<LegQuote> {
    if input.amount <= 0 {
        return Err(BookselfError::validation(
            "amount must be greater than zero",
        ));
    }
    let source = ledger::get(conn, company.id, input.from)?;
    let destination = ledger::get(conn, company.id, input.to)?;
    if source.id == destination.id {
        return Err(BookselfError::validation(
            "from and to accounts must be different",
        ));
    }
    Ok(LegQuote {
        legs: vec![
            LedgerLeg {
                ledger: source.name,
                side: Side::Credit,
                amount: input.amount,
            },
            LedgerLeg {
                ledger: destination.name,
                side: Side::Debit,
                amount: input.amount,
            },
        ],
        notes: Vec::new(),
    })
}

/// Quote a two-line journal: `debit` is **Dr**, `credit` is **Cr**.
///
/// Reads only. Both ledgers must already exist, because [`journal`] will not invent
/// an account for a hand-written adjustment.
pub fn quote_journal(
    conn: &Connection,
    company: &Company,
    input: &JournalInput<'_>,
) -> Result<LegQuote> {
    if input.amount <= 0 {
        return Err(BookselfError::validation(
            "amount must be greater than zero",
        ));
    }
    let debit = ledger::get(conn, company.id, input.debit)?;
    let credit = ledger::get(conn, company.id, input.credit)?;
    if debit.id == credit.id {
        return Err(BookselfError::validation(
            "debit and credit ledgers must be different",
        ));
    }
    Ok(LegQuote {
        legs: vec![
            LedgerLeg {
                ledger: debit.name,
                side: Side::Debit,
                amount: input.amount,
            },
            LedgerLeg {
                ledger: credit.name,
                side: Side::Credit,
                amount: input.amount,
            },
        ],
        notes: Vec::new(),
    })
}
