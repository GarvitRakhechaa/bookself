//! Vouchers that come round again: the rent, the milk bill, the accountant's cheque.
//!
//! A shop repeats a handful of vouchers every month and types them by hand every month. This
//! module keeps the template -- the same six money vouchers the entry form has, never a
//! document and never a note -- and the cadence, and it can post what has come due.
//!
//! Three rules decide the shape of it, and they are written down in
//! `docs/recurring-scope.md`:
//!
//! * **Nothing posts itself.** [`post_due`] is called from the window, by a shopkeeper who
//!   pressed a button. A books file that quietly invented vouchers while nobody was looking
//!   would be a books file nobody could trust.
//! * **A missed month posts once, not five times.** When a template is three months late,
//!   posting it once and moving its date past today is what a shop actually does; posting
//!   five catch-up vouchers is what an accountant would have to reverse.
//! * **The voucher is the engine's.** A template supplies the party, the amount, the date and
//!   the narration, and then [`crate::voucher`] posts it through exactly the same door the
//!   entry form uses. No arithmetic lives here -- not one paisa of it.

use crate::dates;
use crate::error::{BookselfError, Result};
use crate::models::{Company, Voucher, VoucherType};
use crate::voucher::{self, Discount, JournalInput, PurchaseInput, SaleInput, TransferInput};
use rusqlite::{params, Connection};

/// The six vouchers a shop repeats: the four goods vouchers and the two-leg money ones.
///
/// A recurring **document** is not here on purpose (an order is not a habit), and neither is
/// a note: a credit note is a correction to one bill, and it is the bill that repeats.
pub const REPEATABLE: [VoucherType; 6] = [
    VoucherType::Sale,
    VoucherType::Purchase,
    VoucherType::Receipt,
    VoucherType::Payment,
    VoucherType::Contra,
    VoucherType::Journal,
];

/// The longest gap a cadence may ask for: a year. A rent that comes every 400 days is a typo.
pub const LONGEST_EVERY_DAYS: i64 = 366;

/// A voucher that comes round again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recurring {
    pub id: i64,
    pub company_id: i64,
    /// What the shop calls it: "Shop rent", "Milk bill". Never shown to a customer.
    pub label: String,
    pub voucher_type: VoucherType,
    /// The party for a goods voucher; the credited account for a transfer; the debit account
    /// for a journal. Ledgers are stored by **name**, like everywhere else in the books, so a
    /// rename is a rename and not a broken template.
    pub first_ledger: String,
    /// The other leg of a transfer or a journal. Empty for a goods voucher, which has a party
    /// and a tax rate instead of a second account.
    pub second_ledger: String,
    /// Where the goods went, for a sale. `None` means "the shop's own state".
    pub state_code: Option<String>,
    /// Basis points: 1800 = 18% GST. Zero for the four that are not goods.
    pub rate_bp: i64,
    /// Paise; what the template posts each time. Never zero, never negative.
    pub amount: i64,
    pub narration: String,
    /// How many days between one posting and the next. A month is 30 days here -- see
    /// `docs/recurring-scope.md` for why that is the honest simplification.
    pub every_days: i64,
    /// ISO date this template is next due.
    pub next_due: String,
    /// ISO date of the last voucher it made, and that voucher's number.
    pub last_posted: Option<String>,
    pub last_voucher: Option<String>,
    pub is_active: bool,
}

/// What a shopkeeper types to start one.
#[derive(Debug, Clone)]
pub struct NewRecurring<'a> {
    pub label: &'a str,
    pub voucher_type: VoucherType,
    pub first_ledger: &'a str,
    pub second_ledger: Option<&'a str>,
    pub state_code: Option<&'a str>,
    pub rate_bp: i64,
    pub amount: i64,
    pub narration: &'a str,
    pub every_days: i64,
    /// The first date it is due; usually today or the first of next month.
    pub next_due: &'a str,
}

/// What one [`post_due`] did: the vouchers it made, and the templates it could not post.
///
/// A failure is not an error for the whole batch: one template with a renamed ledger must not
/// stop the other five, and the shopkeeper has to be told which one it was.
#[derive(Debug, Clone, Default)]
pub struct PostedDue {
    /// Label and the voucher the engine posted.
    pub posted: Vec<(String, Voucher)>,
    /// Label and the engine's own reason.
    pub refused: Vec<(String, String)>,
}

impl PostedDue {
    pub fn is_empty(&self) -> bool {
        self.posted.is_empty() && self.refused.is_empty()
    }
}

/// Start a template. Validates everything a file could get wrong, and nothing else.
pub fn create(conn: &Connection, company: &Company, input: &NewRecurring<'_>) -> Result<Recurring> {
    let label = input.label.trim();
    if label.is_empty() {
        return Err(BookselfError::validation(
            "a recurring voucher needs a name -- the shop has to know which one it is",
        ));
    }
    if !REPEATABLE.contains(&input.voucher_type) {
        return Err(BookselfError::validation(format!(
            "{} is not a voucher that repeats; a recurring voucher is a sale, a purchase, a \
             receipt, a payment, a contra or a journal",
            input.voucher_type.as_str().replace('_', " ")
        )));
    }
    if input.amount <= 0 {
        return Err(BookselfError::validation(format!(
            "a recurring voucher posts a positive amount; {} is not one",
            crate::money::format_paise(input.amount)
        )));
    }
    if !(1..=LONGEST_EVERY_DAYS).contains(&input.every_days) {
        return Err(BookselfError::validation(format!(
            "a cadence is 1 to {LONGEST_EVERY_DAYS} days; {} is not one",
            input.every_days
        )));
    }
    let next_due = dates::validate(input.next_due)?;
    let first_ledger = input.first_ledger.trim();
    if first_ledger.is_empty() {
        return Err(BookselfError::validation(
            "a recurring voucher needs a ledger to post against",
        ));
    }
    let second_ledger = input.second_ledger.unwrap_or("").trim();
    if needs_two_legs(input.voucher_type) && second_ledger.is_empty() {
        return Err(BookselfError::validation(format!(
            "a {} is two legs; both accounts are needed",
            input.voucher_type.as_str().replace('_', " ")
        )));
    }
    if needs_two_legs(input.voucher_type) && second_ledger.eq_ignore_ascii_case(first_ledger) {
        return Err(BookselfError::validation(
            "the same ledger cannot be on both sides of a voucher",
        ));
    }
    // A goods voucher has a rate; a two-leg voucher has none, and a stray rate would quietly
    // turn a receipt into a taxed sale on the paper.
    let rate_bp = if needs_two_legs(input.voucher_type) {
        0
    } else {
        // Refused here rather than at every later post: a template holding a rate the app
        // does not post at would be saved today and refuse itself on the day it falls due,
        // which is the worst moment to hear about it.
        crate::voucher::checked_gst_rate(input.rate_bp)?
    };

    conn.execute(
        "INSERT INTO recurring
             (company_id, label, voucher_type, first_ledger, second_ledger, state_code, rate_bp,
              amount_paise, narration, every_days, next_due, is_active, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, ?12)",
        params![
            company.id,
            label,
            input.voucher_type.as_str(),
            first_ledger,
            second_ledger,
            input.state_code.map(str::trim).filter(|s| !s.is_empty()),
            rate_bp,
            input.amount,
            input.narration.trim(),
            input.every_days,
            next_due,
            crate::db::now_iso(),
        ],
    )?;
    get(conn, company.id, conn.last_insert_rowid())
}

/// One template, by id, inside one company's books.
pub fn get(conn: &Connection, company_id: i64, id: i64) -> Result<Recurring> {
    let found = all(conn, company_id)?
        .into_iter()
        .find(|template| template.id == id);
    found.ok_or_else(|| BookselfError::not_found(format!("recurring voucher {id} not found")))
}

/// Every template, live ones first and each set in the order they come due.
pub fn list(conn: &Connection, company_id: i64) -> Result<Vec<Recurring>> {
    all(conn, company_id)
}

/// The templates whose date has arrived on or before `date`.
pub fn due_on(conn: &Connection, company_id: i64, date: &str) -> Result<Vec<Recurring>> {
    let date = dates::validate(date)?;
    Ok(all(conn, company_id)?
        .into_iter()
        .filter(|template| template.is_active && template.next_due <= date)
        .collect())
}

/// Stop or restart a template. A paused one keeps its date and its history.
pub fn set_active(conn: &Connection, company_id: i64, id: i64, active: bool) -> Result<Recurring> {
    let changed = conn.execute(
        "UPDATE recurring SET is_active = ?1 WHERE id = ?2 AND company_id = ?3",
        params![i64::from(active), id, company_id],
    )?;
    if changed == 0 {
        return Err(BookselfError::not_found(format!(
            "recurring voucher {id} not found"
        )));
    }
    get(conn, company_id, id)
}

/// Delete a template. Its vouchers stay: they are in the books, and the books keep their own.
pub fn delete(conn: &Connection, company_id: i64, id: i64) -> Result<()> {
    let changed = conn.execute(
        "DELETE FROM recurring WHERE id = ?1 AND company_id = ?2",
        params![id, company_id],
    )?;
    if changed == 0 {
        return Err(BookselfError::not_found(format!(
            "recurring voucher {id} not found"
        )));
    }
    Ok(())
}

/// Post every template that has come due on or before `date`.
///
/// Each one goes through the entry form's own door ([`crate::voucher`]), so the number series,
/// the GST split, the discount rules and the audit trail are the ones the rest of the app has.
/// A template that the engine refuses is **left exactly where it was** -- its date does not
/// move, so the shopkeeper can fix it and try again -- and the rest still post.
pub fn post_due(conn: &Connection, company: &Company, date: &str) -> Result<PostedDue> {
    let date = dates::validate(date)?;
    let mut outcome = PostedDue::default();
    for template in due_on(conn, company.id, &date)? {
        match post_one(conn, company, &template, &date) {
            Ok(posted) => {
                advance(conn, &template, &date, &posted.voucher.number)?;
                outcome
                    .posted
                    .push((template.label.clone(), posted.voucher));
            }
            Err(error) => outcome
                .refused
                .push((template.label.clone(), error.to_string())),
        }
    }
    Ok(outcome)
}

/// Post one template, through the engine.
fn post_one(
    conn: &Connection,
    company: &Company,
    template: &Recurring,
    date: &str,
) -> Result<voucher::Posted> {
    let narration = if template.narration.trim().is_empty() {
        template.label.clone()
    } else {
        template.narration.clone()
    };
    match template.voucher_type {
        VoucherType::Sale => voucher::sale(
            conn,
            company,
            &SaleInput {
                party: &template.first_ledger,
                taxable: template.amount,
                gst_rate_bp: template.rate_bp,
                // A repeating sale is a bill, and a bill ends in whole rupees; the paisa it
                // moves is on the Round Off ledger either way.
                discount: Discount::None,
                round_off: true,
                place_of_supply: template.state_code.as_deref(),
                date: Some(date),
                narration: &narration,
                ..SaleInput::default()
            },
        ),
        VoucherType::Purchase => voucher::purchase(
            conn,
            company,
            &PurchaseInput {
                supplier: &template.first_ledger,
                taxable: template.amount,
                gst_rate_bp: template.rate_bp,
                discount: Discount::None,
                round_off: true,
                place_of_supply: template.state_code.as_deref(),
                date: Some(date),
                narration: &narration,
                ..PurchaseInput::default()
            },
        ),
        VoucherType::Receipt => voucher::receipt(
            conn,
            company,
            &TransferInput {
                from: &template.first_ledger,
                to: &template.second_ledger,
                amount: template.amount,
                date: Some(date),
                narration: &narration,
                ..TransferInput::default()
            },
        ),
        VoucherType::Payment => voucher::payment(
            conn,
            company,
            &TransferInput {
                from: &template.first_ledger,
                to: &template.second_ledger,
                amount: template.amount,
                date: Some(date),
                narration: &narration,
                ..TransferInput::default()
            },
        ),
        VoucherType::Contra => voucher::contra(
            conn,
            company,
            &TransferInput {
                from: &template.first_ledger,
                to: &template.second_ledger,
                amount: template.amount,
                date: Some(date),
                narration: &narration,
                ..TransferInput::default()
            },
        ),
        VoucherType::Journal => voucher::journal(
            conn,
            company,
            &JournalInput {
                debit: &template.first_ledger,
                credit: &template.second_ledger,
                amount: template.amount,
                date: Some(date),
                narration: &narration,
                ..JournalInput::default()
            },
        ),
        other => Err(BookselfError::validation(format!(
            "{} is not a voucher that repeats",
            other.as_str().replace('_', " ")
        ))),
    }
}

/// Move the template on: past `date`, by whole cadences, and never backwards.
///
/// A template that is three months late posts **once** and lands on its next future date, so
/// a shop coming back from a holiday does not find three rent vouchers it has to reverse.
fn advance(conn: &Connection, template: &Recurring, posted_on: &str, number: &str) -> Result<()> {
    let mut next = template.next_due.clone();
    // Bounded, so a corrupted date cannot spin: 366 days a step, ten thousand steps is
    // twenty-seven years of catch-up and far past anything a shop will do.
    for _ in 0..10_000 {
        next = dates::add_days(&next, template.every_days)?;
        if next.as_str() > posted_on {
            break;
        }
    }
    conn.execute(
        "UPDATE recurring
            SET next_due = ?1, last_posted = ?2, last_voucher = ?3
          WHERE id = ?4",
        params![next, posted_on, number, template.id],
    )?;
    Ok(())
}

/// A transfer and a journal are two legs; a goods voucher is a party and a rate.
fn needs_two_legs(kind: VoucherType) -> bool {
    matches!(
        kind,
        VoucherType::Receipt | VoucherType::Payment | VoucherType::Contra | VoucherType::Journal
    )
}

/// Read the templates of one company, live ones first, then by the date they come due.
fn all(conn: &Connection, company_id: i64) -> Result<Vec<Recurring>> {
    let mut statement = conn.prepare(
        "SELECT id, company_id, label, voucher_type, first_ledger, second_ledger, state_code,
                rate_bp, amount_paise, narration, every_days, next_due, last_posted,
                last_voucher, is_active
           FROM recurring
          WHERE company_id = ?1
          ORDER BY is_active DESC, next_due ASC, label ASC",
    )?;
    let rows = statement.query_map(params![company_id], |row| {
        let kind: String = row.get(3)?;
        Ok(Recurring {
            id: row.get(0)?,
            company_id: row.get(1)?,
            label: row.get(2)?,
            voucher_type: VoucherType::parse(&kind).unwrap_or(VoucherType::Journal),
            first_ledger: row.get(4)?,
            second_ledger: row.get(5)?,
            state_code: row.get(6)?,
            rate_bp: row.get(7)?,
            amount: row.get(8)?,
            narration: row.get(9)?,
            every_days: row.get(10)?,
            next_due: row.get(11)?,
            last_posted: row.get(12)?,
            last_voucher: row.get(13)?,
            is_active: row.get::<_, i64>(14)? != 0,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::company;
    use crate::db;
    use crate::ledger;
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

    fn rent(books: &Books, every_days: i64, next_due: &str) -> Recurring {
        create(
            &books.conn,
            &books.company,
            &NewRecurring {
                label: "Shop rent",
                voucher_type: VoucherType::Payment,
                first_ledger: "Cash",
                second_ledger: Some("Rent"),
                state_code: None,
                rate_bp: 0,
                amount: 1_200_000,
                narration: "rent",
                every_days,
                next_due,
            },
        )
        .expect("template")
    }

    #[test]
    fn a_template_needs_a_name_a_positive_amount_and_a_cadence() {
        let books = books();
        let mut input = NewRecurring {
            label: "  ",
            voucher_type: VoucherType::Payment,
            first_ledger: "Cash",
            second_ledger: Some("Rent"),
            state_code: None,
            rate_bp: 0,
            amount: 1_000,
            narration: "",
            every_days: 30,
            next_due: "2026-04-05",
        };
        assert!(create(&books.conn, &books.company, &input)
            .unwrap_err()
            .to_string()
            .contains("needs a name"));
        input.label = "Rent";
        input.amount = 0;
        assert!(create(&books.conn, &books.company, &input)
            .unwrap_err()
            .to_string()
            .contains("positive amount"));
        input.amount = 1_000;
        input.every_days = 400;
        assert!(create(&books.conn, &books.company, &input)
            .unwrap_err()
            .to_string()
            .contains("cadence"));
        input.every_days = 30;
        input.next_due = "2026-02-30";
        assert!(
            create(&books.conn, &books.company, &input).is_err(),
            "no 30 February"
        );
    }

    #[test]
    fn a_document_is_not_a_voucher_that_repeats() {
        let books = books();
        let refused = create(
            &books.conn,
            &books.company,
            &NewRecurring {
                label: "A challan habit",
                voucher_type: VoucherType::DeliveryChallan,
                first_ledger: "Cash",
                second_ledger: None,
                state_code: None,
                rate_bp: 0,
                amount: 1_000,
                narration: "",
                every_days: 30,
                next_due: "2026-04-05",
            },
        );
        assert!(refused
            .unwrap_err()
            .to_string()
            .contains("not a voucher that repeats"));
    }

    #[test]
    fn a_monthly_rent_comes_due_on_its_date_and_not_before() {
        let books = books();
        rent(&books, 30, "2026-04-05");
        assert!(due_on(&books.conn, books.company.id, "2026-04-04")
            .expect("due")
            .is_empty());
        let due = due_on(&books.conn, books.company.id, "2026-04-05").expect("due");
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].label, "Shop rent");
    }

    #[test]
    fn posting_it_puts_the_voucher_the_engine_would_have_posted() {
        let books = books();
        // The rent ledger has to exist before the engine will post against it.
        ledger::ensure(
            &books.conn,
            books.company.id,
            "Rent",
            "Indirect Expenses",
            None,
            None,
        )
        .expect("ledger");
        let template = rent(&books, 30, "2026-04-05");
        let outcome = post_due(&books.conn, &books.company, "2026-04-05").expect("post");
        assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
        assert_eq!(outcome.posted.len(), 1);
        let (label, voucher) = &outcome.posted[0];
        assert_eq!(label, "Shop rent");
        assert_eq!(voucher.voucher_type, VoucherType::Payment);
        assert_eq!(voucher.total(), 1_200_000);
        assert_eq!(voucher.date, "2026-04-05");
        // And the template remembers what it made: the shopkeeper can find it again.
        let after = get(&books.conn, books.company.id, template.id).expect("template");
        assert_eq!(after.last_voucher.as_deref(), Some(voucher.number.as_str()));
        assert_eq!(after.last_posted.as_deref(), Some("2026-04-05"));
    }

    #[test]
    fn a_late_month_posts_once_and_lands_in_the_future() {
        let books = books();
        ledger::ensure(
            &books.conn,
            books.company.id,
            "Rent",
            "Indirect Expenses",
            None,
            None,
        )
        .expect("ledger");
        let template = rent(&books, 30, "2026-04-05");
        // Three months later: one voucher, and the date is past today, not three behind.
        let outcome = post_due(&books.conn, &books.company, "2026-07-20").expect("post");
        assert_eq!(outcome.posted.len(), 1, "one catch-up voucher, not three");
        let after = get(&books.conn, books.company.id, template.id).expect("template");
        assert!(
            after.next_due.as_str() > "2026-07-20",
            "the next date is in the future: {}",
            after.next_due
        );
        assert!(due_on(&books.conn, books.company.id, "2026-07-21")
            .expect("due")
            .is_empty());
    }

    #[test]
    fn one_template_that_the_engine_refuses_does_not_stop_the_others() {
        let books = books();
        ledger::ensure(
            &books.conn,
            books.company.id,
            "Rent",
            "Indirect Expenses",
            None,
            None,
        )
        .expect("ledger");
        rent(&books, 30, "2026-04-05");
        // A second template pointing at a ledger nobody has: the books have no such account.
        create(
            &books.conn,
            &books.company,
            &NewRecurring {
                label: "Ghost payment",
                voucher_type: VoucherType::Payment,
                first_ledger: "Cash",
                second_ledger: Some("Nobody"),
                state_code: None,
                rate_bp: 0,
                amount: 5_000,
                narration: "",
                every_days: 30,
                next_due: "2026-04-05",
            },
        )
        .expect("template");
        let outcome = post_due(&books.conn, &books.company, "2026-04-05").expect("post");
        assert_eq!(outcome.posted.len(), 1, "the good one still posted");
        assert_eq!(outcome.refused.len(), 1, "and the bad one is reported");
        assert_eq!(outcome.refused[0].0, "Ghost payment");
    }

    #[test]
    fn a_paused_template_is_not_due_and_a_deleted_one_leaves_its_vouchers() {
        let books = books();
        ledger::ensure(
            &books.conn,
            books.company.id,
            "Rent",
            "Indirect Expenses",
            None,
            None,
        )
        .expect("ledger");
        let template = rent(&books, 30, "2026-04-05");
        set_active(&books.conn, books.company.id, template.id, false).expect("pause");
        assert!(due_on(&books.conn, books.company.id, "2026-04-05")
            .expect("due")
            .is_empty());

        set_active(&books.conn, books.company.id, template.id, true).expect("resume");
        post_due(&books.conn, &books.company, "2026-04-05").expect("post");
        delete(&books.conn, books.company.id, template.id).expect("delete");
        assert!(list(&books.conn, books.company.id)
            .expect("list")
            .is_empty());
        assert_eq!(
            voucher::count(&books.conn, books.company.id).expect("count"),
            1,
            "the voucher it posted is in the books, and stays there"
        );
    }
}
