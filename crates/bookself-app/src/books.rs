//! What the trial balance adds up to, group by group.
//!
//! Tally calls this "Group Summary": a shopkeeper reads it to see that Cash-in-Hand is
//! 40,000 Dr and Sundry Debtors 1,20,000 Dr without reading a hundred ledger rows. It is
//! a view over the trial balance, not a second query: every figure here comes from the
//! same [`LedgerBalance`] rows the trial balance draws, so the two cannot disagree.

use bookself_core::models::{LedgerBalance, VoucherSummary};

/// One account group's totals, as the screen shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupTotal {
    /// The group's name, e.g. "Cash-in-Hand".
    pub group: String,
    /// The group's nature, e.g. "Assets". Every ledger in a group shares it.
    pub nature: String,
    /// How many ledgers with a balance the group holds.
    pub ledgers: usize,
    /// Total debit balance, in paise.
    pub debit: i64,
    /// Total credit balance, in paise.
    pub credit: i64,
}

/// Roll `rows` up to their groups, sorted by group name.
///
/// A group is only here if it has a ledger with a balance, which is the same rule the
/// trial balance uses. The sum of `debit` over every group equals the trial balance's
/// `total_debit`; the same holds for `credit`. That equality is the point of this
/// function, and the test at the bottom holds it.
pub fn group_totals(rows: &[LedgerBalance]) -> Vec<GroupTotal> {
    use std::collections::BTreeMap;

    // A BTreeMap, so the order on screen is the group name's order and not the order the
    // rows happened to arrive in.
    let mut totals: BTreeMap<String, GroupTotal> = BTreeMap::new();
    for row in rows {
        let entry = totals
            .entry(row.group_name.clone())
            .or_insert_with(|| GroupTotal {
                group: row.group_name.clone(),
                nature: row.nature.clone(),
                ledgers: 0,
                debit: 0,
                credit: 0,
            });
        entry.ledgers += 1;
        entry.debit += row.debit_balance();
        entry.credit += row.credit_balance();
    }
    totals.into_values().collect()
}

/// What a page of vouchers is worth: every live voucher's total, cancelled ones skipped.
///
/// This is the rule the voucher list already prints and the dashboard now reads, so a
/// cancelled sale leaves both figures at once.
pub fn live_total(rows: &[VoucherSummary]) -> i64 {
    rows.iter()
        .filter(|row| !row.is_cancelled())
        .map(|row| row.total)
        .sum()
}

/// The names a cash or bank book can be opened on, in the ledger list's own order.
///
/// "Cash-in-Hand" is the group Tally users know; `is_bank` is the flag the engine sets
/// when a ledger sits in "Bank Accounts". A ledger qualifies if it is either.
pub fn is_cash_or_bank(ledger: &bookself_core::models::Ledger) -> bool {
    ledger.is_bank || ledger.group_name.eq_ignore_ascii_case("Cash-in-Hand")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        id: i64,
        name: &str,
        group: &str,
        nature: &str,
        opening: i64,
        debits: i64,
        credits: i64,
    ) -> LedgerBalance {
        LedgerBalance {
            ledger_id: id,
            name: name.to_string(),
            group_name: group.to_string(),
            nature: nature.to_string(),
            opening,
            debits,
            credits,
        }
    }

    #[test]
    fn groups_add_up_to_the_trial_balance() {
        // A small but balanced trial balance: every ledger closes Dr or Cr, one group
        // holds three ledgers and both sides, and Dr equals Cr at the bottom.
        let rows = vec![
            row(1, "Cash", "Cash-in-Hand", "Assets", 10_000, 5_000, 2_000),
            row(2, "HDFC Bank", "Bank Accounts", "Assets", 50_000, 0, 20_000),
            row(
                3,
                "Ramesh Traders",
                "Sundry Debtors",
                "Assets",
                0,
                90_000,
                30_000,
            ),
            row(4, "Ram Kumar", "Sundry Debtors", "Assets", 0, 10_000, 0),
            row(
                5,
                "Suresh (advance)",
                "Sundry Debtors",
                "Assets",
                0,
                0,
                5_000,
            ),
            row(6, "Sales", "Sales Accounts", "Income", 0, 0, 100_000),
            row(7, "Capital", "Capital Account", "Liabilities", 0, 0, 8_000),
        ];

        let totals = group_totals(&rows);

        // Sorted by name, so the screen reads the same way twice.
        let names: Vec<&str> = totals.iter().map(|t| t.group.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Bank Accounts",
                "Capital Account",
                "Cash-in-Hand",
                "Sales Accounts",
                "Sundry Debtors"
            ]
        );

        // A group with three ledgers counts all three and has a balance on both sides:
        // Ramesh 60,000 Dr + Ram 10,000 Dr, Suresh 5,000 Cr.
        let debtors = totals.iter().find(|t| t.group == "Sundry Debtors").unwrap();
        assert_eq!(debtors.ledgers, 3);
        assert_eq!(debtors.debit, 70_000);
        assert_eq!(debtors.credit, 5_000);
        assert_eq!(debtors.nature, "Assets");

        // Housekeeping: the group totals are the trial balance's totals, not a new sum.
        let group_debit: i64 = totals.iter().map(|t| t.debit).sum();
        let group_credit: i64 = totals.iter().map(|t| t.credit).sum();
        let row_debit: i64 = rows.iter().map(|r| r.debit_balance()).sum();
        let row_credit: i64 = rows.iter().map(|r| r.credit_balance()).sum();
        assert_eq!(group_debit, row_debit);
        assert_eq!(group_credit, row_credit);
        assert_eq!(group_debit, 113_000);
        assert_eq!(group_debit, group_credit);
    }

    #[test]
    fn only_cash_and_bank_ledgers_qualify() {
        let cash = row(1, "Cash", "Cash-in-Hand", "Assets", 0, 0, 0);
        let bank = row(2, "HDFC Bank", "Bank Accounts", "Assets", 0, 0, 0);
        let debtors = row(3, "Ramesh Traders", "Sundry Debtors", "Assets", 0, 0, 0);
        let to_ledger = |b: LedgerBalance, is_bank: bool| bookself_core::models::Ledger {
            id: b.ledger_id,
            company_id: 1,
            name: b.name,
            group_id: 1,
            group_name: b.group_name,
            nature: b.nature,
            opening_balance: 0,
            gstin: None,
            state_code: None,
            is_bank,
            address: None,
            ship_to: None,
            pan: None,
            credit_limit: 0,
            interest_rate: 0,
            phone: None,
            email: None,
            bank_name: None,
            bank_account: None,
            bank_ifsc: None,
        };

        assert!(is_cash_or_bank(&to_ledger(cash, false)));
        assert!(is_cash_or_bank(&to_ledger(bank, true)));
        assert!(!is_cash_or_bank(&to_ledger(debtors, false)));
    }

    #[test]
    fn an_empty_trial_balance_has_no_groups() {
        assert!(group_totals(&[]).is_empty());
    }

    fn summary(total: i64, cancelled: bool) -> VoucherSummary {
        VoucherSummary {
            id: 1,
            voucher_type: bookself_core::models::VoucherType::Sale,
            number: "SAL-1".to_string(),
            date: "2026-12-26".to_string(),
            narration: String::new(),
            total,
            cancelled_at: if cancelled {
                Some("2026-12-26T10:00:00".to_string())
            } else {
                None
            },
            cancel_reason: if cancelled {
                Some("wrong party".to_string())
            } else {
                None
            },
        }
    }

    #[test]
    fn a_cancelled_voucher_is_not_in_the_total() {
        let rows = vec![
            summary(50_000, false),
            summary(25_000, false),
            summary(99_999, true),
        ];
        assert_eq!(live_total(&rows), 75_000);
        assert_eq!(live_total(&[]), 0);
    }
}
