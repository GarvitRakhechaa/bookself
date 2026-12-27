//! Integrity checks — what `bookself doctor` (and the desktop "Check my books"
//! button) runs. Everything here is read-only.

use crate::error::Result;
use crate::reports;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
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

/// Run every structural check on the database. If `company_id` is given, the books
/// of that company are checked too.
pub fn doctor(conn: &Connection, company_id: Option<i64>) -> Result<DoctorReport> {
    let mut checks = Vec::new();

    // 1. SQLite's own opinion of the file.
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
    let violations = stmt.query_map([], |_| Ok(()))?.count();
    checks.push(Check {
        name: "References".into(),
        ok: violations == 0,
        detail: if violations == 0 {
            "every entry points at an existing voucher and ledger".into()
        } else {
            format!("{violations} broken reference(s)")
        },
    });

    // 3. Orphan entries (belt and braces, in case foreign keys were off at some point).
    let orphan_entries: i64 = conn.query_row(
        "SELECT COUNT(*) FROM voucher_entry e
         WHERE NOT EXISTS (SELECT 1 FROM voucher v WHERE v.id = e.voucher_id)
            OR NOT EXISTS (SELECT 1 FROM ledger l WHERE l.id = e.ledger_id)",
        [],
        |row| row.get(0),
    )?;
    checks.push(Check {
        name: "Orphan entry lines".into(),
        ok: orphan_entries == 0,
        detail: if orphan_entries == 0 {
            "none".into()
        } else {
            format!("{orphan_entries} entry line(s) without a voucher or ledger")
        },
    });

    // 4. Every voucher balances. This is the invariant the whole app rests on.
    let mut stmt = conn.prepare(
        "SELECT v.id, v.number,
                SUM(CASE WHEN e.side = 'debit'  THEN e.amount ELSE 0 END) AS dr,
                SUM(CASE WHEN e.side = 'credit' THEN e.amount ELSE 0 END) AS cr
         FROM voucher v JOIN voucher_entry e ON e.voucher_id = v.id
         GROUP BY v.id HAVING dr != cr",
    )?;
    let unbalanced: Vec<String> = stmt
        .query_map([], |row| {
            let number: String = row.get(1)?;
            Ok(number)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    checks.push(Check {
        name: "Vouchers balance".into(),
        ok: unbalanced.is_empty(),
        detail: if unbalanced.is_empty() {
            "every voucher has equal debits and credits".into()
        } else {
            format!("unbalanced: {}", unbalanced.join(", "))
        },
    });

    // 5. Vouchers with fewer than two lines are meaningless -- except the documents, which
    // have none by design: an order or a challan carries goods and no money
    // (docs/order-scope.md, decision 1).
    let stub_vouchers: i64 = conn.query_row(
        "SELECT COUNT(*) FROM (
            SELECT v.id FROM voucher v LEFT JOIN voucher_entry e ON e.voucher_id = v.id
            WHERE v.voucher_type NOT IN ('purchase_order','sales_order','delivery_challan')
            GROUP BY v.id HAVING COUNT(e.id) < 2)",
        [],
        |row| row.get(0),
    )?;
    checks.push(Check {
        name: "Voucher lines".into(),
        ok: stub_vouchers == 0,
        detail: if stub_vouchers == 0 {
            "every voucher has at least two lines (documents have none by design)".into()
        } else {
            format!("{stub_vouchers} voucher(s) with fewer than two lines")
        },
    });

    // 6. The books of the active company must tally.
    if let Some(company_id) = company_id {
        let tb = reports::trial_balance(conn, company_id, None)?;
        checks.push(Check {
            name: "Trial balance".into(),
            ok: tb.balanced(),
            detail: if tb.balanced() {
                "debits equal credits".into()
            } else {
                format!(
                    "debits {:?} != credits {:?}",
                    crate::money::format_amount(tb.total_debit),
                    crate::money::format_amount(tb.total_credit)
                )
            },
        });

        // Duplicate voucher numbers would make the numbering scheme untrustworthy.
        let duplicates: i64 = conn.query_row(
            "SELECT COUNT(*) FROM (
                SELECT voucher_type, number FROM voucher WHERE company_id = ?1
                GROUP BY voucher_type, number HAVING COUNT(*) > 1)",
            [company_id],
            |row| row.get(0),
        )?;
        checks.push(Check {
            name: "Voucher numbers".into(),
            ok: duplicates == 0,
            detail: if duplicates == 0 {
                "unique per type".into()
            } else {
                format!("{duplicates} duplicate number(s)")
            },
        });
    }

    Ok(DoctorReport { checks })
}
