//! Integrity checks — what `bookself doctor` (and the desktop "Check my books"
//! button) runs. Everything here is read-only.
//!
//! One run, two readings (m75). The doctor has always answered with a line per check: *what was
//! looked at*, `ok` or not, and one sentence saying what it found. That is the right shape for a
//! summary and the wrong shape for a shopkeeper with twelve exceptions on the screen: the
//! sentence says "12 voucher(s) with fewer than two lines" and there is nothing to press.
//!
//! So [`findings`] builds both at once -- the [`Check`] lines, and an [`Exception`] row for every
//! voucher, entry or number that does not add up. A row carries what is wrong, what a person
//! knows it by, the day it was written on (so the window can open that day) and the rupees at
//! stake when there are any. [`doctor`] hands back the lines and [`exceptions`] the rows; there
//! is one implementation underneath, so what the summary says and what the list shows can never
//! disagree.

use crate::error::Result;
use crate::money;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// The doctor's own name for the check that looks for broken references.
const CHECK_REFERENCES: &str = "References";
/// ... and for the check that looks for entry lines with nothing above them.
const CHECK_ORPHANS: &str = "Orphan entry lines";
/// ... and for the check every figure in the app rests on.
const CHECK_BALANCE: &str = "Vouchers balance";
/// ... and for the check that every money voucher has two sides.
const CHECK_LINES: &str = "Voucher lines";
/// ... and for the check on the company's own footing.
const CHECK_TRIAL_BALANCE: &str = "Trial balance";
/// ... and for the check on the numbering.
const CHECK_NUMBERS: &str = "Voucher numbers";
/// ... and for the check that the kept running balances still say what the entries say.
const CHECK_BALANCES: &str = "Running balances";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

/// What kind of thing is wrong. One per check that can name individual rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// A line pointing at a voucher or a ledger that is no longer in the file.
    Reference,
    /// An entry line whose voucher or ledger is gone, found without asking SQLite.
    OrphanEntry,
    /// A voucher whose debits and credits do not agree.
    Unbalanced,
    /// A money voucher with fewer than two lines: it says nothing.
    Stub,
    /// Two or more vouchers of one kind sharing a number.
    Duplicate,
    /// The company's own trial balance does not foot.
    TrialBalance,
}

impl Fault {
    /// Every fault, in the order a shop reads them: the broken things first, the numbers last.
    pub const ALL: [Fault; 6] = [
        Fault::Reference,
        Fault::OrphanEntry,
        Fault::Unbalanced,
        Fault::Stub,
        Fault::Duplicate,
        Fault::TrialBalance,
    ];

    /// Stable identifier, for a filter kept in a file or a test.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::OrphanEntry => "orphan",
            Self::Unbalanced => "unbalanced",
            Self::Stub => "stub",
            Self::Duplicate => "duplicate",
            Self::TrialBalance => "trial",
        }
    }

    /// Read one back. `None` for a fault this build does not know.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "reference" => Some(Self::Reference),
            "orphan" => Some(Self::OrphanEntry),
            "unbalanced" => Some(Self::Unbalanced),
            "stub" => Some(Self::Stub),
            "duplicate" => Some(Self::Duplicate),
            "trial" => Some(Self::TrialBalance),
            _ => None,
        }
    }
}

/// One row the doctor found: what is wrong, what a person knows it by, and where to look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exception {
    /// What kind of thing is wrong.
    pub fault: Fault,
    /// Which of the doctor's checks found it, in the check's own words.
    pub check: &'static str,
    /// What a person knows it by: a voucher's number, a ledger's name, `voucher_entry #7`.
    pub label: String,
    /// One sentence saying what is wrong with it.
    pub detail: String,
    /// The day it was written on, when the row still knows one: what a press opens.
    pub day: Option<String>,
    /// The ledger the fault is about, when it is a ledger's.
    pub ledger: Option<String>,
    /// The rupees at stake, when the fault has a figure.
    pub amount: Option<i64>,
}

impl Exception {
    /// The day, or an empty string -- what a caller shows without matching on `Option`.
    pub fn day_text(&self) -> &str {
        self.day.as_deref().unwrap_or("")
    }

    /// The ledger's name, or an empty string.
    pub fn ledger_text(&self) -> &str {
        self.ledger.as_deref().unwrap_or("")
    }

    /// Is there anywhere to go from this row? A broken reference has nothing to open: the
    /// thing it pointed at is exactly what is missing.
    pub fn opens_something(&self) -> bool {
        !self.day_text().is_empty() || !self.ledger_text().is_empty()
    }
}

/// Everything one run of the doctor produced: the lines and the rows.
#[derive(Debug, Clone, Default)]
pub struct Findings {
    pub checks: Vec<Check>,
    pub exceptions: Vec<Exception>,
}

impl Findings {
    /// Did every check pass?
    pub fn ok(&self) -> bool {
        self.checks.iter().all(|check| check.ok)
    }

    /// How many checks said no.
    pub fn failed(&self) -> usize {
        self.checks.iter().filter(|check| !check.ok).count()
    }

    /// The rows of one kind, for a filter.
    pub fn of_fault(&self, fault: Fault) -> Vec<&Exception> {
        self.exceptions
            .iter()
            .filter(|exception| exception.fault == fault)
            .collect()
    }

    /// Which kinds the run actually found, in [`Fault::ALL`] order -- the filters worth
    /// offering, so the screen does not show six buttons for five kinds of nothing.
    pub fn faults_found(&self) -> Vec<Fault> {
        Fault::ALL
            .into_iter()
            .filter(|fault| {
                self.exceptions
                    .iter()
                    .any(|exception| exception.fault == *fault)
            })
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    pub checks: Vec<Check>,
}

impl DoctorReport {
    pub fn ok(&self) -> bool {
        self.checks.iter().all(|c| c.ok)
    }

    pub fn failures(&self) -> impl Iterator<Item = &Check> {
        self.checks.iter().filter(|c| !c.ok)
    }

    /// One-line summary for the UI.
    pub fn summary(&self) -> String {
        if self.ok() {
            format!("All {} checks passed", self.checks.len())
        } else {
            let failed = self.failures().count();
            format!("{failed} of {} checks failed", self.checks.len())
        }
    }
}

/// Run every check and keep both readings: the lines, and the rows behind them.
///
/// If `company_id` is given, the books of that company are checked too.
pub fn findings(conn: &Connection, company_id: Option<i64>) -> Result<Findings> {
    let mut checks = Vec::new();
    let mut exceptions = Vec::new();

    // 1. SQLite's own opinion of the file. Nothing to list: a corrupt file is one sentence.
    let integrity: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    checks.push(Check {
        name: "Database file".into(),
        ok: integrity.eq_ignore_ascii_case("ok"),
        detail: if integrity.eq_ignore_ascii_case("ok") {
            "no corruption reported by SQLite".into()
        } else {
            integrity
        },
    });

    // 2. Foreign keys: catches entries pointing at deleted ledgers/vouchers.
    let mut stmt = conn.prepare("PRAGMA foreign_key_check")?;
    let broken = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<(String, i64, String)>>>()?;
    checks.push(Check {
        name: CHECK_REFERENCES.into(),
        ok: broken.is_empty(),
        detail: if broken.is_empty() {
            "every entry points at an existing voucher and ledger".into()
        } else {
            format!("{} broken reference(s)", broken.len())
        },
    });
    for (table, rowid, parent) in &broken {
        exceptions.push(Exception {
            fault: Fault::Reference,
            check: CHECK_REFERENCES,
            label: format!("{table} #{rowid}"),
            detail: format!("points at a {parent} that is no longer in the file"),
            // Nothing to open: what it pointed at is exactly what is missing.
            day: None,
            ledger: None,
            amount: None,
        });
    }

    // 3. Orphan entries (belt and braces, in case foreign keys were off at some point).
    //    Read row by row, not counted, so each one can be named.
    let mut stmt = conn.prepare(
        "SELECT e.id, v.date, v.number, l.name, e.amount
         FROM voucher_entry e
         LEFT JOIN voucher v ON v.id = e.voucher_id
         LEFT JOIN ledger l ON l.id = e.ledger_id
         WHERE v.id IS NULL OR l.id IS NULL",
    )?;
    let orphans = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    checks.push(Check {
        name: CHECK_ORPHANS.into(),
        ok: orphans.is_empty(),
        detail: if orphans.is_empty() {
            "none".into()
        } else {
            format!(
                "{} entry line(s) without a voucher or ledger",
                orphans.len()
            )
        },
    });
    for (id, day, number, ledger, amount) in &orphans {
        let mut missing = Vec::new();
        if number.is_none() {
            missing.push("its voucher");
        }
        if ledger.is_none() {
            missing.push("its ledger");
        }
        exceptions.push(Exception {
            fault: Fault::OrphanEntry,
            check: CHECK_ORPHANS,
            label: match (number, ledger) {
                (_, Some(name)) => name.clone(),
                (Some(number), None) => number.clone(),
                (None, None) => format!("voucher_entry #{id}"),
            },
            detail: format!("{} is gone", missing.join(" and ")),
            day: day.clone(),
            ledger: ledger.clone(),
            amount: Some(*amount),
        });
    }

    // 4. Every voucher balances. This is the invariant the whole app rests on.
    let mut stmt = conn.prepare(
        "SELECT v.number, v.date,
                SUM(CASE WHEN e.side = 'debit'  THEN e.amount ELSE 0 END) AS dr,
                SUM(CASE WHEN e.side = 'credit' THEN e.amount ELSE 0 END) AS cr
         FROM voucher v JOIN voucher_entry e ON e.voucher_id = v.id
         GROUP BY v.id HAVING dr != cr",
    )?;
    let unbalanced = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    checks.push(Check {
        name: CHECK_BALANCE.into(),
        ok: unbalanced.is_empty(),
        detail: if unbalanced.is_empty() {
            "every voucher has equal debits and credits".into()
        } else {
            let numbers: Vec<&str> = unbalanced
                .iter()
                .map(|(number, _, _, _)| number.as_str())
                .collect();
            format!("unbalanced: {}", numbers.join(", "))
        },
    });
    for (number, day, debit, credit) in &unbalanced {
        exceptions.push(Exception {
            fault: Fault::Unbalanced,
            check: CHECK_BALANCE,
            label: number.clone(),
            detail: format!(
                "debits {} but credits {}",
                money::format_amount(*debit),
                money::format_amount(*credit)
            ),
            day: Some(day.clone()),
            ledger: None,
            amount: Some(debit - credit),
        });
    }

    // 5. Vouchers with fewer than two lines are meaningless -- except the documents, which
    //    have none by design: an order or a challan carries goods and no money
    //    (docs/order-scope.md, decision 1).
    let mut stmt = conn.prepare(
        "SELECT v.number, v.date, COUNT(e.id) AS lines
         FROM voucher v LEFT JOIN voucher_entry e ON e.voucher_id = v.id
         WHERE v.voucher_type NOT IN ('purchase_order','sales_order','delivery_challan')
         GROUP BY v.id HAVING COUNT(e.id) < 2",
    )?;
    let stubs = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    checks.push(Check {
        name: CHECK_LINES.into(),
        ok: stubs.is_empty(),
        detail: if stubs.is_empty() {
            "every voucher has at least two lines (documents have none by design)".into()
        } else {
            format!("{} voucher(s) with fewer than two lines", stubs.len())
        },
    });
    for (number, day, lines) in &stubs {
        exceptions.push(Exception {
            fault: Fault::Stub,
            check: CHECK_LINES,
            label: number.clone(),
            detail: format!("only {lines} line(s): it says nothing"),
            day: Some(day.clone()),
            ledger: None,
            amount: None,
        });
    }

    // 6. The books of the active company must tally.
    //
    // Read from `voucher_entry`, not from the running balances the screen reads (schema v18).
    // An audit asks the book itself: a file whose kept figures have drifted -- or been tampered
    // with under them -- must still be caught here, and a report that quotes a summary cannot
    // be the thing that audits the summary.
    if let Some(company_id) = company_id {
        let (total_debit, total_credit): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN e.side = 'debit'  THEN e.amount ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN e.side = 'credit' THEN e.amount ELSE 0 END), 0)
               FROM voucher_entry e JOIN voucher v ON v.id = e.voucher_id
              WHERE v.company_id = ?1 AND v.cancelled_at IS NULL",
            [company_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let balanced = total_debit == total_credit;
        checks.push(Check {
            name: CHECK_TRIAL_BALANCE.into(),
            ok: balanced,
            detail: if balanced {
                "debits equal credits".into()
            } else {
                format!(
                    "debits {:?} != credits {:?}",
                    money::format_amount(total_debit),
                    money::format_amount(total_credit)
                )
            },
        });
        if !balanced {
            exceptions.push(Exception {
                fault: Fault::TrialBalance,
                check: CHECK_TRIAL_BALANCE,
                label: CHECK_TRIAL_BALANCE.to_string(),
                detail: format!(
                    "debits {} but credits {}",
                    money::format_amount(total_debit),
                    money::format_amount(total_credit)
                ),
                day: None,
                ledger: None,
                amount: Some(total_debit - total_credit),
            });
        }

        // The running balances the reports read (schema v18) against the entries they were
        // built from. A cache that has drifted is not a wrong book -- `voucher_entry` is still
        // the truth -- but it is a wrong report, so it is said out loud and named by ledger.
        let drift = crate::balances::check(conn, company_id)?;
        checks.push(Check {
            name: CHECK_BALANCES.into(),
            ok: drift.is_empty(),
            detail: if drift.is_empty() {
                "the kept balances agree with the entries".into()
            } else {
                drift.join("; ")
            },
        });

        // Duplicate voucher numbers would make the numbering scheme untrustworthy.
        let mut stmt = conn.prepare(
            "SELECT voucher_type, number, MIN(date), COUNT(*)
             FROM voucher WHERE company_id = ?1
             GROUP BY voucher_type, number HAVING COUNT(*) > 1",
        )?;
        let duplicates = stmt
            .query_map([company_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        checks.push(Check {
            name: CHECK_NUMBERS.into(),
            ok: duplicates.is_empty(),
            detail: if duplicates.is_empty() {
                "unique per type".into()
            } else {
                format!("{} duplicate number(s)", duplicates.len())
            },
        });
        for (kind, number, day, count) in &duplicates {
            exceptions.push(Exception {
                fault: Fault::Duplicate,
                check: CHECK_NUMBERS,
                label: format!("{kind} {number}"),
                detail: format!("{count} vouchers share this number"),
                day: Some(day.clone()),
                ledger: None,
                amount: None,
            });
        }
    }

    // The rows are ordered the way the list reads: worst first, then by the day they were
    // written on, so an older hole is found before a newer one.
    exceptions.sort_by(|a, b| {
        let rank = |fault: Fault| Fault::ALL.iter().position(|f| *f == fault).unwrap_or(0);
        rank(a.fault).cmp(&rank(b.fault)).then_with(|| {
            a.day_text()
                .cmp(b.day_text())
                .then_with(|| a.label.cmp(&b.label))
        })
    });

    Ok(Findings { checks, exceptions })
}

/// Run every structural check on the database. If `company_id` is given, the books
/// of that company are checked too.
pub fn doctor(conn: &Connection, company_id: Option<i64>) -> Result<DoctorReport> {
    Ok(DoctorReport {
        checks: findings(conn, company_id)?.checks,
    })
}

/// The rows behind the doctor's lines: one per voucher, entry or number that does not add up.
pub fn exceptions(conn: &Connection, company_id: Option<i64>) -> Result<Vec<Exception>> {
    Ok(findings(conn, company_id)?.exceptions)
}
