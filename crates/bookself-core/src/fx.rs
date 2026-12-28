//! Foreign money: a bill written in dollars, and the rupees it is worth.
//!
//! A shop that exports -- or buys abroad -- writes the bill in the customer's currency and
//! keeps its books in rupees. This module is that whole idea: the currency list, one rate per
//! voucher, the conversion, and the ledger that takes the difference when the bank pays a
//! different number of rupees than the bill says.
//!
//! The rules, in one place (`docs/forex-scope.md`):
//!
//! 1. **One rate per voucher.** The shop types it; nothing is fetched. Every leg is converted
//!    at that rate and rounded half-up to the paisa, and whatever the rounding leaves over
//!    goes to the Round Off ledger -- the same ledger an odd paisa goes to on a rupee bill.
//! 2. **The books are always rupees.** [`Voucher`] stores base paise and nothing else, so
//!    every report, every GST return and every total in the app is unchanged. The bill's own
//!    figures ride along beside them, in `currency`, `fx_rate_micro` and `fx_total`.
//! 3. **The difference at settlement is not a discount.** When the money arrives, the gap
//!    between what the bill was worth and what the bank paid goes to [`EXCHANGE_DIFFERENCE`],
//!    a ledger of its own, so a shop can see what the currency cost it.
//!
//! A currency with no rate is refused, not guessed ([`plan`]); so is a code this shop does not
//! bill in ([`get`]). [`SEED`] is the list it does.

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{BookselfError, Result};
use crate::models::{Company, Voucher, VoucherType};
use crate::{bill, chart, ledger, money, voucher};

/// The currency the books are kept in.
///
/// Every company is in rupees in this release: `company.base_currency` exists from the first
/// schema and this is what it holds. A shop that wants its books in another currency is a
/// different change (a migration of every figure), not a setting.
pub const BASE: &str = "INR";

/// The ledger a settlement difference goes to.
///
/// Under Indirect Expenses: a difference *against* the shop is an expense and a difference
/// *for* it is the same ledger, credited, which is how a negative expense reads in a trial
/// balance. One ledger, both directions -- the shop can see the total the currency cost it.
pub const EXCHANGE_DIFFERENCE: &str = "Exchange Difference";

/// The currencies a shop can bill in: `(code, decimals, symbol, is_base)`.
///
/// `decimals` is how many hundredths a unit of the currency has -- 2 for dollars (cents), 0
/// for yen. It is not a display detail: it is what turns a bill's amount into "paise of that
/// currency", and a bill in yen has no cents to round.
pub const SEED: [(&str, u32, &str, bool); 9] = [
    ("INR", 2, "Rs", true),
    ("USD", 2, "$", false),
    ("EUR", 2, "EUR", false),
    ("GBP", 2, "GBP", false),
    ("AED", 2, "AED", false),
    ("SGD", 2, "SGD", false),
    ("AUD", 2, "AUD", false),
    ("CAD", 2, "CAD", false),
    ("JPY", 0, "JPY", false),
];

/// How many millionths of a rupee one unit of the currency is worth.
///
/// Millionths, not basis points: a rate is quoted to four decimals a day (83.1234) and the
/// extra room keeps a shop from being unable to type the rate its bank gave it.
pub const RATE_SCALE: i64 = 1_000_000;

/// One row of the `currency` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Currency {
    /// Three letters, as the bill writes them: `USD`.
    pub code: String,
    /// Hundredths per unit: 2 for a dollar, 0 for a yen.
    pub decimals: u32,
    /// What a bill prints in front of the figure. Ascii on purpose (see `docs/bill-scope.md`).
    pub symbol: String,
    /// True for the one currency the books are kept in.
    pub is_base: bool,
}

fn map_currency(row: &rusqlite::Row<'_>) -> rusqlite::Result<Currency> {
    Ok(Currency {
        code: row.get(0)?,
        decimals: row.get::<_, i64>(1)? as u32,
        symbol: row.get(2)?,
        is_base: row.get::<_, i64>(3)? != 0,
    })
}

/// Write the seeded currencies. Idempotent: a code that is already there is left alone, so a
/// row the shop edited keeps its edit.
pub fn seed(conn: &Connection) -> Result<()> {
    let mut statement = conn.prepare(
        "INSERT OR IGNORE INTO currency (code, decimals, symbol, is_base) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (code, decimals, symbol, is_base) in SEED {
        statement.execute(params![code, i64::from(decimals), symbol, is_base])?;
    }
    Ok(())
}

/// Every currency this shop bills in, the books' own first.
pub fn list(conn: &Connection) -> Result<Vec<Currency>> {
    let mut statement = conn.prepare(
        "SELECT code, decimals, symbol, is_base FROM currency ORDER BY is_base DESC, code",
    )?;
    let rows = statement.query_map([], map_currency)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// One currency by its code, case-insensitively. An unknown code is a `NotFound` that names it
/// -- a bill in a currency the books cannot convert is not a bill.
pub fn get(conn: &Connection, code: &str) -> Result<Currency> {
    let code = code.trim();
    let found = conn
        .query_row(
            "SELECT code, decimals, symbol, is_base FROM currency WHERE code = ?1 COLLATE NOCASE",
            [code],
            map_currency,
        )
        .optional()?;
    found.ok_or_else(|| {
        BookselfError::not_found(format!(
            "currency {code:?} is not one this shop bills in (see the currency list)"
        ))
    })
}

/// The code a bill is written in, as the voucher stores it.
///
/// `None` for a rupee bill -- which is every voucher unless the shop said otherwise -- and
/// `Some("USD")` for a foreign one. The books' own currency is **not** a foreign currency:
/// typing `INR` where a foreign code belongs is refused rather than quietly converted at the
/// rate of one, which is how a shop ends up with a rupee bill wearing a rate.
pub fn code(currency: Option<&str>) -> Result<Option<String>> {
    let Some(text) = currency.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    if text.eq_ignore_ascii_case(BASE) {
        return Err(BookselfError::validation(format!(
            "{BASE} is the currency the books are kept in: leave the currency blank on a rupee \
             bill, and it posts as it always has"
        )));
    }
    if text.len() != 3 || !text.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(BookselfError::validation(format!(
            "{text:?} is not a currency code: three letters, like USD"
        )));
    }
    Ok(Some(text.to_ascii_uppercase()))
}

/// A rate as the shop types it: `"83.25"` is eighty-three rupees and twenty-five paise.
///
/// Up to six decimals of a rupee, because that is what [`RATE_SCALE`] holds; anything longer is
/// refused rather than silently cut. Zero is refused: a bill at a rate of nothing is worth
/// nothing.
pub fn parse_rate(text: &str) -> Result<i64> {
    let text = text.trim();
    if text.is_empty() {
        return Err(BookselfError::Amount(
            "a rate is required: how many rupees one unit is worth, like 83.25".to_string(),
        ));
    }
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (text, ""),
    };
    let digits = |part: &str| part.chars().all(|c| c.is_ascii_digit());
    if !digits(whole) || !digits(fraction) || (whole.is_empty() && fraction.is_empty()) {
        return Err(BookselfError::Amount(format!(
            "{text:?} is not a rate: type the rupees one unit is worth, like 83.25"
        )));
    }
    if fraction.len() > 6 {
        return Err(BookselfError::Amount(format!(
            "{text:?} has more than six decimals of a rupee; a rate needs no more"
        )));
    }

    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().map_err(|_| {
            BookselfError::Amount(format!("{text:?} is too large to be a rate of exchange"))
        })?
    };
    let fraction: i64 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().map_err(|_| {
            BookselfError::Amount(format!("{text:?} is not a rate: type it like 83.25"))
        })?
    };
    let scale = 10_i64.pow(6 - fraction_digits(text) as u32);
    let micro = whole
        .checked_mul(RATE_SCALE)
        .and_then(|value| value.checked_add(fraction * scale))
        .ok_or_else(|| {
            BookselfError::Amount(format!("{text:?} is too large to be a rate of exchange"))
        })?;
    if micro <= 0 {
        return Err(BookselfError::Amount(format!(
            "{text:?} is a rate of zero: a bill at nothing is worth nothing"
        )));
    }
    Ok(micro)
}

/// How many decimals were typed, which decides what the digits after the point are worth.
fn fraction_digits(text: &str) -> usize {
    text.split_once('.')
        .map(|(_, fraction)| fraction.len())
        .unwrap_or(0)
}

/// A rate as the shop typed it: `83_250_000` is `"83.25"`, `83_123_400` is `"83.1234"`.
pub fn rate_text(rate_micro: i64) -> String {
    let whole = rate_micro / RATE_SCALE;
    let mut fraction = format!("{:06}", (rate_micro % RATE_SCALE).abs());
    while fraction.len() > 2 && fraction.ends_with('0') {
        fraction.pop();
    }
    format!("{whole}.{fraction}")
}

/// A rate, tied to the currency it is for: the one thing a bill needs to become rupees.
///
/// Made once per voucher by [`plan`], so the currency is looked up once and every leg of the
/// bill converts the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    currency: String,
    rate_micro: i64,
    /// Foreign paise -> base paise, as one division: `10^(4 + decimals)`.
    divisor: i64,
}

impl Plan {
    /// The code this plan converts from.
    pub fn currency(&self) -> &str {
        &self.currency
    }

    /// The rate, in millionths of a rupee per unit.
    pub fn rate_micro(&self) -> i64 {
        self.rate_micro
    }

    /// Base paise for an amount in the bill's currency, rounded half-up.
    ///
    /// `amount` is in the currency's own hundredths -- cents for dollars, whole units for yen --
    /// which is what [`Currency::decimals`] is for. Rounding is half-up and per leg, and the
    /// paisa it leaves over is not lost: whoever posts a bill puts it on Round Off
    /// ([`crate::voucher`]).
    pub fn convert(&self, amount: i64) -> Result<i64> {
        let numerator = i128::from(amount) * i128::from(self.rate_micro);
        let divisor = i128::from(self.divisor);
        let value = if numerator < 0 {
            -((-numerator + divisor / 2) / divisor)
        } else {
            (numerator + divisor / 2) / divisor
        };
        i64::try_from(value).map_err(|_| {
            BookselfError::validation(format!(
                "{} is too large an amount in {} to hold: the rate makes it overflow the books",
                money::format_paise(amount),
                self.currency
            ))
        })
    }
}

/// The plan for a bill in `code` at `rate_micro` rupees a unit -- or why there is none.
///
/// The rate has to be there. A bill in dollars with no rate is a bill whose rupee value nobody
/// knows, and this app does not fetch one: it refuses, and says so. That is decision D3 of
/// `docs/forex-scope.md`, and it is the difference between a wrong bill and no bill.
pub fn plan(conn: &Connection, code: &str, rate_micro: i64) -> Result<Plan> {
    let currency = get(conn, code)?;
    if currency.is_base {
        return Err(BookselfError::validation(format!(
            "{} is the currency the books are kept in: leave the currency blank on a rupee bill",
            currency.code
        )));
    }
    if rate_micro <= 0 {
        return Err(BookselfError::validation(format!(
            "a bill in {} needs a rate: how many rupees one {} is worth, like 83.25",
            currency.code, currency.code
        )));
    }
    if rate_micro > 1_000_000 * 1_000_000 {
        return Err(BookselfError::validation(format!(
            "{} rupees for one {} is not a rate of exchange; check the figure and the decimal \
             point",
            rate_text(rate_micro),
            currency.code
        )));
    }
    if currency.decimals > 4 {
        return Err(BookselfError::validation(format!(
            "{} is stored with {} decimals of a unit, which this app does not convert",
            currency.code, currency.decimals
        )));
    }
    // 10^4 turns the rate's millionths into "per hundredth of a unit"; 10^decimals turns the
    // amount's own hundredths into whole units.
    let divisor = 10_i64.pow(4 + currency.decimals);
    Ok(Plan {
        currency: currency.code,
        rate_micro,
        divisor,
    })
}

/// A bill's own figures, read back from the voucher for a paper or a report.
///
/// The legs of that voucher are rupees; this is what the bill says about itself, and the two
/// are printed side by side rather than one of them being derived again (`docs/forex-scope.md`,
/// F3). Nothing here converts anything: the rupees are already posted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foreign {
    /// Three letters, upper case: `USD`.
    pub code: String,
    /// Hundredths per unit, from the currency table: 2 for dollars, 0 for yen.
    pub decimals: u32,
    /// Rupees per unit on the bill's date, in millionths: `83_250_000`.
    pub rate_micro: i64,
    /// The bill's total in its own hundredths.
    pub total: i64,
}

impl Foreign {
    /// The rate the way it was typed: `83.25`.
    pub fn rate_text(&self) -> String {
        rate_text(self.rate_micro)
    }

    /// The bill's own total in its own units, without a symbol: `118.00` for a hundred and
    /// eighteen dollars, `12000` for twelve thousand yen. The code is printed beside it, which
    /// is why there is no symbol here -- `$.` and `Rs` in one line is how a bill gets misread.
    pub fn amount_text(&self) -> String {
        if self.decimals == 0 {
            return format!("{}", self.total);
        }
        let scale = 10_i64.pow(self.decimals);
        format!(
            "{}.{:0width$}",
            self.total / scale,
            (self.total % scale).abs(),
            width = self.decimals as usize
        )
    }

    /// `USD 118.00`: the code and the amount, as a report writes them in one cell.
    pub fn label(&self) -> String {
        format!("{} {}", self.code, self.amount_text())
    }
}

/// The foreign figures a voucher carries, as a paper reads them back.
///
/// `None` for a rupee voucher, which is every voucher unless the shop said otherwise. A code
/// that is no longer in the currency table prints with two decimals rather than failing the
/// print: a shop that is printing a bill needs the bill more than it needs the lookup to work.
pub fn foreign(
    conn: &Connection,
    currency: Option<&str>,
    rate_micro: i64,
    total: i64,
) -> Option<Foreign> {
    let code = currency?.trim();
    if code.is_empty() || total <= 0 {
        return None;
    }
    let decimals = get(conn, code)
        .map(|currency| currency.decimals)
        .unwrap_or(2);
    Some(Foreign {
        code: code.to_ascii_uppercase(),
        decimals,
        rate_micro,
        total,
    })
}

/// How a report writes a bill's currency in one cell: `USD @ 83.25`. `None` on a rupee voucher.
///
/// The bill's own *amount* is not here, on purpose: a report row is a ledger leg, and the amount
/// beside it is the rupees that leg posted. The paper, which reads the currency table, prints
/// both figures; a day book prints which currency the voucher was written in and at what rate,
/// which is what a shop reads it for.
pub fn stamp(currency: Option<&str>, rate_micro: i64) -> Option<String> {
    let code = currency?.trim();
    if code.is_empty() {
        return None;
    }
    if rate_micro <= 0 {
        return Some(code.to_ascii_uppercase());
    }
    Some(format!(
        "{} @ {}",
        code.to_ascii_uppercase(),
        rate_text(rate_micro)
    ))
}

/// What the shop says the bank paid, against the bill it paid for.
#[derive(Debug, Clone)]
pub struct Settlement<'a> {
    /// The bill being settled, by the number that is written on it.
    pub invoice: &'a str,
    /// What arrived, in rupees paise. Usually the credit in the bank statement, converted.
    pub received: i64,
    /// When the money arrived. `None` is today.
    pub date: Option<&'a str>,
    /// What the journal should say. Empty gets a sentence built out of the figures.
    pub narration: &'a str,
    /// The journal's own number, if the shop numbers its own.
    pub number: Option<&'a str>,
}

/// What [`settle`] did.
#[derive(Debug, Clone)]
pub struct Settled {
    /// The bill's number, as it was given.
    pub invoice: String,
    /// The currency the bill was written in.
    pub currency: String,
    /// What the bill was worth in rupees, as it stands in the books.
    pub expected: i64,
    /// What the bank paid.
    pub received: i64,
    /// `received - expected`: positive is money the shop gained, negative is money it lost.
    pub difference: i64,
    /// The journal that books the difference. `None` when the bank paid exactly.
    pub journal: Option<Voucher>,
}

/// Book the gap between a foreign bill and what the bank paid for it.
///
/// The shop posts the money it received the way it always does -- a receipt for a customer, a
/// payment for a supplier -- and then settles the bill: this writes **one** journal that
/// carries the difference to [`EXCHANGE_DIFFERENCE`], so the party's account lands on zero and
/// the cost of the currency is somewhere a shop can see it, instead of hiding in the bill.
///
/// Nothing is written when the bank paid exactly ([`Settled::journal`] is `None`): a journal
/// for nothing would only be a number to explain later.
pub fn settle(conn: &Connection, company: &Company, input: &Settlement<'_>) -> Result<Settled> {
    let number = input.invoice.trim();
    if number.is_empty() {
        return Err(BookselfError::validation(
            "which bill is being settled? give its number, like SAL-0001",
        ));
    }
    let bill = voucher::get_by_number(conn, company.id, number)?;
    if bill.is_cancelled() {
        return Err(BookselfError::validation(format!(
            "{} {} was cancelled: there is nothing to settle",
            bill.voucher_type.prefix(),
            bill.number
        )));
    }
    if !matches!(
        bill.voucher_type,
        VoucherType::Sale
            | VoucherType::Purchase
            | VoucherType::CreditNote
            | VoucherType::DebitNote
    ) {
        return Err(BookselfError::validation(format!(
            "{} {} is not a bill: only a sale, a purchase, or a note against one is settled at a \
             rate",
            bill.voucher_type.prefix(),
            bill.number
        )));
    }
    let Some(currency) = bill.currency.clone() else {
        return Err(BookselfError::validation(format!(
            "{} {} is a rupee bill: what the bank paid is what it was worth, and there is no \
             difference to book",
            bill.voucher_type.prefix(),
            bill.number
        )));
    };
    if input.received <= 0 {
        return Err(BookselfError::validation(
            "what the bank paid has to be more than zero rupees",
        ));
    }

    let expected = bill.total();
    let difference = input.received - expected;
    if difference == 0 {
        return Ok(Settled {
            invoice: bill.number,
            currency,
            expected,
            received: input.received,
            difference,
            journal: None,
        });
    }

    // The party is the leg the bill already has, found the way the paper finds it: by group.
    let party_group = if matches!(
        bill.voucher_type,
        VoucherType::Sale | VoucherType::CreditNote
    ) {
        chart::GROUP_DEBTORS
    } else {
        chart::GROUP_CREDITORS
    };
    let party = bill::party_of(conn, &bill, party_group)?;
    let (exchange, _created) = ledger::ensure(
        conn,
        company.id,
        EXCHANGE_DIFFERENCE,
        chart::GROUP_INDIRECT_EXPENSES,
        None,
        None,
    )?;

    // Short of the bill is a loss: the expense is debited and the party credited. Over it is a
    // gain: the party is debited and the expense credited, which is a negative expense.
    let (debit, credit) = if difference < 0 {
        (exchange.name.as_str(), party.name.as_str())
    } else {
        (party.name.as_str(), exchange.name.as_str())
    };
    let narration = if input.narration.trim().is_empty() {
        format!(
            "{} bill {} settled: the bank paid {} {} what it was worth",
            currency,
            bill.number,
            money::format_paise(difference.abs()),
            if difference < 0 {
                "less than"
            } else {
                "more than"
            }
        )
    } else {
        input.narration.trim().to_string()
    };

    let posted = voucher::journal(
        conn,
        company,
        &voucher::JournalInput {
            debit,
            credit,
            amount: difference.abs(),
            date: input.date,
            narration: &narration,
            number: input.number,
        },
    )?;

    Ok(Settled {
        invoice: bill.number,
        currency,
        expected,
        received: input.received,
        difference,
        journal: Some(posted.voucher),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_is_read_and_written_the_way_it_was_typed() {
        assert_eq!(parse_rate("83.25").unwrap(), 83_250_000);
        assert_eq!(parse_rate("83").unwrap(), 83_000_000);
        assert_eq!(parse_rate("0.5").unwrap(), 500_000);
        assert_eq!(parse_rate(" 83.1234 ").unwrap(), 83_123_400);
        assert_eq!(parse_rate(".25").unwrap(), 250_000);
        assert_eq!(rate_text(83_250_000), "83.25");
        assert_eq!(rate_text(83_000_000), "83.00");
        assert_eq!(rate_text(83_123_400), "83.1234");
        assert_eq!(rate_text(parse_rate("83.1234").unwrap()), "83.1234");
    }

    #[test]
    fn a_rate_that_is_not_a_rate_is_refused() {
        assert!(parse_rate("").is_err());
        assert!(parse_rate("abc").is_err());
        assert!(parse_rate("83.25.1").is_err());
        assert!(parse_rate("0").is_err());
        assert!(parse_rate("0.0000000").is_err());
        assert!(
            parse_rate("83.1234567").is_err(),
            "seven decimals of a rupee"
        );
        assert!(parse_rate("-83").is_err());
    }

    #[test]
    fn an_amount_is_written_in_the_currencys_own_units() {
        let dollars = Foreign {
            code: "USD".to_string(),
            decimals: 2,
            rate_micro: 83_250_000,
            total: 11_800,
        };
        assert_eq!(dollars.amount_text(), "118.00");
        assert_eq!(dollars.label(), "USD 118.00");
        assert_eq!(dollars.rate_text(), "83.25");

        let yen = Foreign {
            code: "JPY".to_string(),
            decimals: 0,
            rate_micro: 550_000,
            total: 12_000,
        };
        assert_eq!(
            yen.amount_text(),
            "12000",
            "a yen has no hundredths to print"
        );
        assert_eq!(yen.label(), "JPY 12000");
    }

    #[test]
    fn a_report_cell_names_the_currency_and_its_rate() {
        assert_eq!(stamp(None, 0), None);
        assert_eq!(stamp(Some("   "), 83_250_000), None);
        assert_eq!(stamp(Some("usd"), 83_250_000).unwrap(), "USD @ 83.25");
        assert_eq!(stamp(Some("USD"), 0).unwrap(), "USD");
    }

    #[test]
    fn a_code_is_three_letters_and_never_the_books_own() {
        assert_eq!(code(None).unwrap(), None);
        assert_eq!(code(Some("   ")).unwrap(), None);
        assert_eq!(code(Some("usd")).unwrap(), Some("USD".to_string()));
        assert!(code(Some("INR")).is_err(), "the books' own currency");
        assert!(code(Some("US")).is_err());
        assert!(code(Some("US1")).is_err());
    }
}
