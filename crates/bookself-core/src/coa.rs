//! The chart of accounts: the tree the books are kept in, and what each group stands at.
//!
//! The trial balance is a flat list of ledgers; this is the same books read the other way,
//! the way Tally Prime draws them -- `Current Assets` with `Cash-in-Hand`, `Bank Accounts`
//! and `Sundry Debtors` folded under it, each group carrying the total of everything below
//! it. It is where a shopkeeper goes to ask "which head is this ledger filed under", and it
//! is the only screen that shows a ledger with nothing in it, because a chart of accounts is
//! about the shape of the books and not about the money in them.
//!
//! Two rules make it honest:
//!
//! * The figures are [`reports::ledger_balances`], the same call the trial balance makes, so
//!   the chart's totals and the trial balance's totals cannot disagree. The test at the
//!   bottom of `tests/chart_of_accounts.rs` holds that equality.
//! * The shape is the database's own tree (`account_group.parent_id`), not a hard-coded list,
//!   so a group the shop added sits where the shop put it. [`crate::chart::STANDARD_GROUPS`]
//!   only decided the seed and therefore the order siblings come out in (their `id`, which is
//!   the order Tally lists them in).

use crate::error::Result;
use crate::models::LedgerBalance;
use crate::reports;
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};

/// One ledger filed under a group: the account, and the figure it closes at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub ledger_id: i64,
    pub name: String,
    /// Signed paise: positive is a debit balance, negative a credit one.
    pub net: i64,
}

impl Account {
    /// What the account shows on the debit side: zero when it closes on the credit side.
    pub fn debit_balance(&self) -> i64 {
        self.net.max(0)
    }

    /// What the account shows on the credit side: zero when it closes on the debit side.
    pub fn credit_balance(&self) -> i64 {
        (-self.net).max(0)
    }

    /// "Dr", "Cr" or "" -- the side the figure belongs on, for a screen that prints one
    /// balance per row instead of two columns.
    pub fn side(&self) -> &'static str {
        if self.net > 0 {
            "Dr"
        } else if self.net < 0 {
            "Cr"
        } else {
            ""
        }
    }
}

/// One group of the tree, with the ledgers filed directly under it and the totals of
/// everything below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// The group's name, e.g. `Sundry Debtors`.
    pub group: String,
    /// `asset` | `liability` | `equity` | `income` | `expense`.
    pub nature: String,
    /// 0 for a group at the top of the tree, 1 for its child, and so on. The screen indents
    /// by this, which is why the tree is handed over flat and in reading order.
    pub depth: usize,
    /// The ledgers filed directly under this group, alphabetical. A group with children can
    /// still hold its own ledgers -- Tally allows both.
    pub ledgers: Vec<Account>,
    /// Totals of this group's own ledgers only, in paise, before its children are folded in.
    pub own_debit: i64,
    pub own_credit: i64,
    /// Totals including every ledger of every group below this one.
    pub total_debit: i64,
    pub total_credit: i64,
    /// How many ledgers hang under this group, its children's included.
    pub ledger_count: usize,
    /// Whether any group sits below this one.
    pub has_children: bool,
}

impl Node {
    /// The group's signed balance: positive when the tree below it closes on the debit side.
    pub fn net(&self) -> i64 {
        self.total_debit - self.total_credit
    }

    /// A heading with nothing under it: a real group, but no ledger anywhere below.
    pub fn is_empty(&self) -> bool {
        self.ledger_count == 0
    }

    /// Whether the screen offers to fold this group: only if folding would hide something.
    pub fn can_fold(&self) -> bool {
        self.has_children || !self.ledgers.is_empty()
    }
}

/// The whole chart: every group in reading order, and the totals at the foot of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chart {
    /// Depth-first, parents before their children, siblings in seed order.
    pub nodes: Vec<Node>,
    pub total_debit: i64,
    pub total_credit: i64,
    /// How many ledgers the chart holds, empty ones included.
    pub ledger_count: usize,
}

impl Chart {
    /// Whether the chart stands level: the debit side and the credit side are the same sum.
    pub fn balanced(&self) -> bool {
        self.total_debit == self.total_credit
    }

    /// The group by name, as the screen's own tests find it.
    pub fn group(&self, name: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.group == name)
    }

    /// Whether the chart has no groups at all -- a company that was never seeded.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// One row of `account_group`, as the tree needs it: the parent is an id, not a name,
/// because two groups may not share a name but a name is not what a foreign key holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRow {
    pub id: i64,
    pub name: String,
    pub parent: Option<i64>,
    pub nature: String,
}

/// The chart of accounts for one company, as on one day.
///
/// `as_of` is the last day counted, the same window the trial balance takes; `None` means
/// every voucher in the books. A ledger's opening balance is always counted, exactly as
/// [`reports::ledger_balances`] decides it, so the two never read the same books differently.
pub fn chart(conn: &Connection, company_id: i64, as_of: Option<&str>) -> Result<Chart> {
    let groups = groups(conn, company_id)?;
    let balances = reports::ledger_balances(conn, company_id, None, as_of, true)?;
    Ok(assemble(&groups, &balances))
}

/// Every group of one company, in the order it was seeded (which is Tally's order).
pub fn groups(conn: &Connection, company_id: i64) -> Result<Vec<GroupRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, parent_id, nature
         FROM account_group
         WHERE company_id = ?1
         ORDER BY id",
    )?;
    let rows = stmt.query_map([company_id], |row| {
        Ok(GroupRow {
            id: row.get(0)?,
            name: row.get(1)?,
            parent: row.get(2)?,
            nature: row.get(3)?,
        })
    })?;
    let mut groups = Vec::new();
    for row in rows {
        groups.push(row?);
    }
    Ok(groups)
}

/// Hang the ledgers on the tree and add the branches up.
///
/// Pure: no database, so the shape of the tree can be tested without one. A ledger whose
/// group is missing from `groups` is left out -- it is not on anyone's chart -- and a group
/// whose parent is missing from `groups` is drawn at the top, which is the only place left
/// for it.
pub fn assemble(groups: &[GroupRow], balances: &[LedgerBalance]) -> Chart {
    // Children by parent id, in the order the groups arrived (their id), which is the order
    // Tally lists them in.
    let mut children: HashMap<i64, Vec<usize>> = HashMap::new();
    let known: HashSet<i64> = groups.iter().map(|group| group.id).collect();
    let mut roots: Vec<usize> = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        match group.parent {
            Some(parent) if known.contains(&parent) => {
                children.entry(parent).or_default().push(index);
            }
            _ => roots.push(index),
        }
    }

    // Depth-first, iteratively: a stack of (group index, depth), pushed in reverse so the
    // first sibling is the first one popped. `seen` stops a parent chain that loops from
    // running away -- the window cannot make one, a hand-edited file could.
    let mut order: Vec<(usize, usize)> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    let mut stack: Vec<(usize, usize)> = roots.iter().rev().map(|index| (*index, 0)).collect();
    while let Some((index, depth)) = stack.pop() {
        if !seen.insert(index) {
            continue;
        }
        order.push((index, depth));
        if let Some(kids) = children.get(&groups[index].id) {
            for kid in kids.iter().rev() {
                stack.push((*kid, depth + 1));
            }
        }
    }

    // One node per group, with the ledgers filed directly under it.
    let mut nodes: Vec<Node> = Vec::with_capacity(order.len());
    for (index, depth) in &order {
        let group = &groups[*index];
        let mut ledgers: Vec<Account> = balances
            .iter()
            .filter(|balance| balance.group_name == group.name)
            .map(|balance| Account {
                ledger_id: balance.ledger_id,
                name: balance.name.clone(),
                net: balance.net(),
            })
            .collect();
        ledgers.sort_by(|a, b| a.name.cmp(&b.name));
        let own_debit: i64 = ledgers.iter().map(|account| account.debit_balance()).sum();
        let own_credit: i64 = ledgers.iter().map(|account| account.credit_balance()).sum();
        nodes.push(Node {
            group: group.name.clone(),
            nature: group.nature.clone(),
            depth: *depth,
            ledger_count: ledgers.len(),
            ledgers,
            own_debit,
            own_credit,
            total_debit: own_debit,
            total_credit: own_credit,
            has_children: children
                .get(&group.id)
                .map(|kids| !kids.is_empty())
                .unwrap_or(false),
        });
    }

    // Fold the children upward, deepest first, so a grandchild is already inside its parent
    // by the time the parent is added to the grandparent.
    let mut position: HashMap<i64, usize> = HashMap::new();
    for (place, (index, _)) in order.iter().enumerate() {
        position.insert(groups[*index].id, place);
    }
    for place in (0..nodes.len()).rev() {
        let Some(parent_id) = groups[order[place].0].parent else {
            continue;
        };
        let Some(&up) = position.get(&parent_id) else {
            continue;
        };
        if up == place {
            continue;
        }
        let (debit, credit, count) = (
            nodes[place].total_debit,
            nodes[place].total_credit,
            nodes[place].ledger_count,
        );
        nodes[up].total_debit += debit;
        nodes[up].total_credit += credit;
        nodes[up].ledger_count += count;
    }

    // The foot of the chart counts each ledger once. A node's `total_*` already holds
    // everything below it, so adding those up would count a branch once for every level it
    // hangs under -- twice for a child, three times for a grandchild. The ledgers' own
    // figures are the figures, and there is a test below that holds this on a three-deep
    // branch.
    let total_debit = nodes.iter().map(|node| node.own_debit).sum();
    let total_credit = nodes.iter().map(|node| node.own_credit).sum();
    let ledger_count = nodes.iter().map(|node| node.ledgers.len()).sum();
    Chart {
        nodes,
        total_debit,
        total_credit,
        ledger_count,
    }
}

#[cfg(test)]
// A balance such as -1_80_000 is written in lakhs here, the way the shop says it, so the
// grouping is 2-2-3 and not what clippy's three-at-a-time rule expects.
#[allow(clippy::inconsistent_digit_grouping)]
mod tests {
    use super::*;

    fn group(id: i64, name: &str, parent: Option<i64>, nature: &str) -> GroupRow {
        GroupRow {
            id,
            name: name.to_string(),
            parent,
            nature: nature.to_string(),
        }
    }

    fn balance(id: i64, name: &str, group: &str, opening: i64) -> LedgerBalance {
        LedgerBalance {
            ledger_id: id,
            name: name.to_string(),
            group_name: group.to_string(),
            nature: "asset".to_string(),
            opening,
            debits: 0,
            credits: 0,
        }
    }

    /// Two roots, one of them with two children, and one child with a child of its own.
    fn tree() -> Vec<GroupRow> {
        vec![
            group(1, "Current Assets", None, "asset"),
            group(2, "Cash-in-Hand", Some(1), "asset"),
            group(3, "Bank Accounts", Some(1), "asset"),
            group(4, "Sundry Debtors", Some(1), "asset"),
            group(5, "Investments", None, "asset"),
            group(6, "Sales Accounts", None, "income"),
        ]
    }

    #[test]
    fn the_tree_is_read_parent_first_and_children_indented() {
        let chart = assemble(&tree(), &[]);
        let order: Vec<(&str, usize)> = chart
            .nodes
            .iter()
            .map(|node| (node.group.as_str(), node.depth))
            .collect();
        assert_eq!(
            order,
            vec![
                ("Current Assets", 0),
                ("Cash-in-Hand", 1),
                ("Bank Accounts", 1),
                ("Sundry Debtors", 1),
                ("Investments", 0),
                ("Sales Accounts", 0),
            ]
        );
        let current = chart.group("Current Assets").expect("group");
        assert!(current.has_children);
        assert!(current.can_fold());
        let cash = chart.group("Cash-in-Hand").expect("group");
        assert!(!cash.has_children);
        assert!(!cash.can_fold());
    }

    #[test]
    fn a_group_carries_everything_below_it_and_keeps_its_own_side() {
        let balances = vec![
            balance(1, "Cash", "Cash-in-Hand", 40_000),
            balance(2, "HDFC Bank", "Bank Accounts", 90_000),
            balance(3, "Ramesh Traders", "Sundry Debtors", 60_000),
            balance(4, "Suresh", "Sundry Debtors", -10_000),
            balance(5, "Sales", "Sales Accounts", -1_80_000),
        ];
        let chart = assemble(&tree(), &balances);

        // Cash-in-Hand holds one ledger of its own: 400.00 Dr.
        let cash = chart.group("Cash-in-Hand").expect("group");
        assert_eq!(cash.own_debit, 40_000);
        assert_eq!(cash.total_debit, 40_000);
        assert_eq!(cash.ledger_count, 1);

        // Debtors holds two ledgers and closes at 500.00 Dr with 100.00 Cr on the other side.
        let debtors = chart.group("Sundry Debtors").expect("group");
        assert_eq!(debtors.ledger_count, 2);
        assert_eq!(debtors.total_debit, 60_000);
        assert_eq!(debtors.total_credit, 10_000);
        assert_eq!(debtors.net(), 50_000);

        // The parent is the sum of its three children: 400.00 + 900.00 + 500.00 Dr, and the
        // 100.00 Cr that Suresh brought.
        let current = chart.group("Current Assets").expect("group");
        assert_eq!(current.own_debit, 0);
        assert_eq!(current.own_credit, 0);
        assert_eq!(current.total_debit, 40_000 + 90_000 + 60_000);
        assert_eq!(current.total_credit, 10_000);
        assert_eq!(current.ledger_count, 4);
        assert_eq!(current.nature, "asset");

        // The foot of the chart is the sum of its roots, not of everything twice.
        assert_eq!(chart.total_debit, 40_000 + 90_000 + 60_000);
        assert_eq!(chart.total_credit, 1_80_000 + 10_000);
        assert_eq!(chart.ledger_count, 5);
        assert!(chart.balanced());
    }

    #[test]
    fn the_foot_counts_a_branch_once_however_deep_it_hangs() {
        // Root > Mid > Leaf, one ledger on each, and a fourth ledger on a second root. The
        // foot of the chart is the four ledgers once each -- not the branch once per level,
        // which is what a rolled-up total adds up to if it is added up again.
        let groups = vec![
            group(1, "Root", None, "asset"),
            group(2, "Mid", Some(1), "asset"),
            group(3, "Leaf", Some(2), "asset"),
            group(4, "Other", None, "income"),
        ];
        let balances = vec![
            balance(1, "At root", "Root", 100),
            balance(2, "At mid", "Mid", 200),
            balance(3, "At leaf", "Leaf", 400),
            balance(4, "At other", "Other", -700),
        ];
        let chart = assemble(&groups, &balances);

        assert_eq!(chart.total_debit, 700);
        assert_eq!(chart.total_credit, 700);
        assert!(chart.balanced());
        assert_eq!(chart.ledger_count, 4);
        // And the branch itself still adds up, step by step.
        assert_eq!(chart.group("Leaf").expect("leaf").total_debit, 400);
        assert_eq!(chart.group("Mid").expect("mid").total_debit, 600);
        assert_eq!(chart.group("Root").expect("root").total_debit, 700);
    }

    #[test]
    fn a_group_with_no_ledger_is_still_on_the_chart() {
        let chart = assemble(&tree(), &[]);
        let investments = chart.group("Investments").expect("group");
        assert!(investments.is_empty());
        assert_eq!(investments.ledger_count, 0);
        assert_eq!(investments.total_debit, 0);
        assert!(!investments.can_fold());
        assert_eq!(chart.nodes.len(), 6);
    }

    #[test]
    fn a_ledger_whose_group_is_gone_is_left_out() {
        let balances = vec![balance(1, "Orphan", "A group nobody kept", 5_000)];
        let chart = assemble(&tree(), &balances);
        assert_eq!(chart.ledger_count, 0);
        assert_eq!(chart.total_debit, 0);
    }

    #[test]
    fn a_group_whose_parent_is_gone_is_drawn_at_the_top() {
        let groups = vec![group(9, "Stray", Some(404), "asset")];
        let chart = assemble(&groups, &[]);
        assert_eq!(chart.nodes.len(), 1);
        assert_eq!(chart.nodes[0].depth, 0);
    }

    #[test]
    fn a_side_is_named_only_when_there_is_one() {
        let debit = Account {
            ledger_id: 1,
            name: "Cash".to_string(),
            net: 500,
        };
        let credit = Account {
            ledger_id: 2,
            name: "Sales".to_string(),
            net: -500,
        };
        let flat = Account {
            ledger_id: 3,
            name: "Suspense".to_string(),
            net: 0,
        };
        assert_eq!(debit.side(), "Dr");
        assert_eq!(credit.side(), "Cr");
        assert_eq!(flat.side(), "");
        assert_eq!(credit.debit_balance(), 0);
        assert_eq!(credit.credit_balance(), 500);
    }
}
