//! The chart of accounts on screen: the tree of groups, the ledgers filed under them, and
//! one figure each.
//!
//! Tally's first screen after the gateway is this tree, and the reason a shopkeeper opens it
//! is not a total but a filing question -- "which head does this ledger sit under?" -- so the
//! screen shows the whole shape of the books, empty groups and empty ledgers included.
//!
//! Every figure comes from [`bookself_core::coa`], which reads the same balances the trial
//! balance draws, so this screen cannot print a total the reports screen disagrees with.
//! A ledger row is a door ([`crate::drill`]): pressing it opens that account's statement on
//! the reports screen, and the way back is that screen's own trail.

use crate::calendar;
use crate::drill::Target;
use crate::i18n::{Key, Lang};
use bookself_core::coa::{self, Chart};
use bookself_core::dates;
use bookself_core::models::Company;
use bookself_core::money;
use eframe::egui;
use rusqlite::Connection;
use std::collections::HashSet;

/// How far one step of the tree is indented, in points. Room for the fold button beside it.
const INDENT: f32 = 20.0;

/// One line the screen draws: a group heading, or one ledger filed under a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// 0 for a group at the top of the tree, one more for each step down.
    pub depth: usize,
    pub name: String,
    /// Whether this line is a group heading or a ledger.
    pub is_group: bool,
    /// Whether the line offers a fold button: only if folding it would hide something.
    pub toggleable: bool,
    /// For a group: whether it is drawn with everything under it. Meaningless for a ledger.
    pub open: bool,
    pub debit: i64,
    pub credit: i64,
    /// How many ledgers the line stands for: a group's whole count, or one.
    pub ledgers: usize,
}

/// The lines the chart draws, in reading order.
///
/// A folded group hides the ledgers filed under it and every group below it -- that is what
/// folding means -- while keeping its own figure, because the figure is the reason to look at
/// a folded group at all.
pub fn rows(chart: &Chart, folded: &HashSet<String>) -> Vec<Row> {
    let mut rows = Vec::with_capacity(chart.nodes.len());
    // The depth of the folded group whose children are being skipped, if any.
    let mut hidden_below: Option<usize> = None;
    for node in &chart.nodes {
        if let Some(depth) = hidden_below {
            if node.depth > depth {
                continue;
            }
            hidden_below = None;
        }
        let open = !folded.contains(&node.group);
        rows.push(Row {
            depth: node.depth,
            name: node.group.clone(),
            is_group: true,
            toggleable: node.can_fold(),
            open,
            debit: node.total_debit,
            credit: node.total_credit,
            ledgers: node.ledger_count,
        });
        if !open {
            if node.has_children {
                hidden_below = Some(node.depth);
            }
            continue;
        }
        for account in &node.ledgers {
            rows.push(Row {
                depth: node.depth + 1,
                name: account.name.clone(),
                is_group: false,
                toggleable: false,
                open: false,
                debit: account.debit_balance(),
                credit: account.credit_balance(),
                ledgers: 1,
            });
        }
    }
    rows
}

/// A figure as the sheet prints it: blank when there is nothing on that side, the way a
/// ledger with no balance leaves its column empty rather than filled with zeros.
fn figure(paise: i64) -> String {
    if paise == 0 {
        String::new()
    } else {
        money::format_amount(paise)
    }
}

pub struct ChartView {
    /// The day the figures are read as on, as typed.
    as_on: String,
    /// The groups the shopkeeper folded shut.
    folded: HashSet<String>,
    chart: Option<Chart>,
    /// The company the tree was read for, so switching books reloads it.
    loaded_for: Option<i64>,
    dirty: bool,
    outcome: Option<String>,
}

impl ChartView {
    pub fn new() -> Self {
        Self {
            as_on: String::new(),
            folded: HashSet::new(),
            chart: None,
            loaded_for: None,
            dirty: true,
            outcome: None,
        }
    }

    /// Read the tree again on the next frame: something was posted, or the books changed.
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    /// Draw the screen. What is returned is the door that was pressed, if one was.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
    ) -> Option<Target> {
        if self.loaded_for != Some(company.id) {
            self.loaded_for = Some(company.id);
            self.as_on = dates::today();
            self.folded.clear();
            self.dirty = true;
        }
        if self.as_on.trim().is_empty() {
            self.as_on = dates::today();
            self.dirty = true;
        }

        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::NavChart));
            ui.separator();
            ui.label(lang.t(Key::FieldChartAsOn));
            if calendar::date_field(
                ui,
                "chart-as-on",
                lang,
                &mut self.as_on,
                "2026-12-31",
                100.0,
            )
            .changed()
            {
                self.dirty = true;
            }
            if ui.button(lang.t(Key::ActionRefresh)).clicked() {
                self.dirty = true;
            }
        });
        ui.weak(lang.t(Key::MsgChartHint));

        if self.dirty {
            self.dirty = false;
            match coa::chart(conn, company.id, Some(self.as_on.trim())) {
                Ok(chart) => {
                    self.chart = Some(chart);
                    self.outcome = None;
                }
                Err(error) => {
                    self.chart = None;
                    self.outcome = Some(error.to_string());
                }
            }
        }
        ui.separator();

        let Some(chart) = self.chart.as_ref() else {
            if let Some(outcome) = self.outcome.as_deref() {
                ui.label(outcome);
            }
            return None;
        };
        if chart.is_empty() {
            ui.label(lang.t(Key::MsgChartEmpty));
            return None;
        }

        // The lines are read out once, so the tree can be folded while they are drawn.
        let lines = rows(chart, &self.folded);
        let (total_debit, total_credit) = (chart.total_debit, chart.total_credit);

        let mut clicked: Option<Target> = None;
        let mut toggle: Option<String> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("chart-of-accounts")
                    .num_columns(3)
                    .striped(true)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.strong(lang.t(Key::ColumnGroup));
                        ui.strong(lang.t(Key::ColumnDebit));
                        ui.strong(lang.t(Key::ColumnCredit));
                        ui.end_row();

                        for row in &lines {
                            ui.horizontal(|ui| {
                                ui.add_space(row.depth as f32 * INDENT);
                                if row.is_group {
                                    if row.toggleable {
                                        let mark = if row.open { "-" } else { "+" };
                                        if ui.small_button(mark).clicked() {
                                            toggle = Some(row.name.clone());
                                        }
                                    } else {
                                        // Keeps the names in one column behind a group that
                                        // has nothing to fold.
                                        ui.add_space(22.0);
                                    }
                                    ui.strong(row.name.as_str());
                                } else if ui.link(row.name.as_str()).clicked() {
                                    clicked = Some(Target::Ledger(row.name.clone()));
                                }
                            });
                            ui.monospace(figure(row.debit));
                            ui.monospace(figure(row.credit));
                            ui.end_row();
                        }

                        ui.strong(lang.t(Key::RowGrandTotal));
                        ui.monospace(money::format_amount(total_debit));
                        ui.monospace(money::format_amount(total_credit));
                        ui.end_row();
                    });
            });

        if let Some(name) = toggle {
            if !self.folded.remove(&name) {
                self.folded.insert(name);
            }
        }

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
        clicked
    }
}

impl Default for ChartView {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bookself_core::coa::{Account, Node};

    fn account(name: &str, net: i64) -> Account {
        Account {
            ledger_id: 1,
            name: name.to_string(),
            net,
        }
    }

    fn node(group: &str, depth: usize, ledgers: Vec<Account>, children: Vec<Node>) -> Node {
        let own_debit: i64 = ledgers.iter().map(|account| account.debit_balance()).sum();
        let own_credit: i64 = ledgers.iter().map(|account| account.credit_balance()).sum();
        let mut node = Node {
            group: group.to_string(),
            nature: "asset".to_string(),
            depth,
            ledger_count: ledgers.len(),
            ledgers,
            own_debit,
            own_credit,
            total_debit: own_debit,
            total_credit: own_credit,
            has_children: !children.is_empty(),
        };
        for child in &children {
            node.total_debit += child.total_debit;
            node.total_credit += child.total_credit;
            node.ledger_count += child.ledger_count;
        }
        node
    }

    /// Current Assets with three children, one of which has a ledger of its own, and one
    /// root group with nothing under it at all.
    fn chart() -> Chart {
        let cash = node("Cash-in-Hand", 1, vec![account("Cash", 40_000)], vec![]);
        let bank = node(
            "Bank Accounts",
            1,
            vec![account("HDFC Bank", 90_000)],
            vec![],
        );
        let debtors = node(
            "Sundry Debtors",
            1,
            vec![
                account("Ramesh Traders", 60_000),
                account("Suresh", -10_000),
            ],
            vec![],
        );
        let current = node(
            "Current Assets",
            0,
            vec![],
            vec![cash.clone(), bank.clone(), debtors.clone()],
        );
        let investments = node("Investments", 0, vec![], vec![]);
        let nodes = vec![current, cash, bank, debtors, investments];
        let total_debit = nodes
            .iter()
            .filter(|node| node.depth == 0)
            .map(|node| node.total_debit)
            .sum();
        let total_credit = nodes
            .iter()
            .filter(|node| node.depth == 0)
            .map(|node| node.total_credit)
            .sum();
        let ledger_count = nodes.iter().map(|node| node.ledgers.len()).sum();
        Chart {
            nodes,
            total_debit,
            total_credit,
            ledger_count,
        }
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.name.as_str()).collect()
    }

    fn folded(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    #[test]
    fn a_fresh_chart_draws_every_group_and_the_ledgers_under_it() {
        let rows = rows(&chart(), &folded(&[]));
        assert_eq!(
            names(&rows),
            vec![
                "Current Assets",
                "Cash-in-Hand",
                "Cash",
                "Bank Accounts",
                "HDFC Bank",
                "Sundry Debtors",
                "Ramesh Traders",
                "Suresh",
                "Investments",
            ]
        );
        // One step in for the child groups, two for the ledgers under them.
        let depth_of = |name: &str| {
            rows.iter()
                .find(|row| row.name == name)
                .map(|row| row.depth)
                .expect("row")
        };
        assert_eq!(depth_of("Current Assets"), 0);
        assert_eq!(depth_of("Cash-in-Hand"), 1);
        assert_eq!(depth_of("Cash"), 2);
    }

    #[test]
    fn folding_a_group_hides_its_ledgers_and_every_group_below_it() {
        let rows = rows(&chart(), &folded(&["Current Assets"]));
        assert_eq!(names(&rows), vec!["Current Assets", "Investments"]);
        let current = &rows[0];
        assert!(current.is_group);
        assert!(current.toggleable);
        assert!(!current.open);
        // Folded, and still carrying what is inside it: that is the point of folding.
        assert_eq!(current.debit, 40_000 + 90_000 + 60_000);
        assert_eq!(current.credit, 10_000);
        assert_eq!(current.ledgers, 4);
    }

    #[test]
    fn folding_one_child_leaves_the_parent_and_its_brothers_alone() {
        let rows = rows(&chart(), &folded(&["Sundry Debtors"]));
        assert_eq!(
            names(&rows),
            vec![
                "Current Assets",
                "Cash-in-Hand",
                "Cash",
                "Bank Accounts",
                "HDFC Bank",
                "Sundry Debtors",
                "Investments",
            ]
        );
        let parent = rows
            .iter()
            .find(|row| row.name == "Current Assets")
            .expect("parent");
        assert!(parent.open);
        assert_eq!(parent.ledgers, 4);
    }

    #[test]
    fn a_group_with_nothing_under_it_offers_no_fold_button() {
        let rows = rows(&chart(), &folded(&[]));
        let investments = rows
            .iter()
            .find(|row| row.name == "Investments")
            .expect("investments");
        assert!(investments.is_group);
        assert!(!investments.toggleable);
        assert_eq!(investments.ledgers, 0);
        assert_eq!(investments.debit, 0);
        assert_eq!(investments.credit, 0);
    }

    #[test]
    fn a_ledger_row_carries_its_own_figure_and_no_fold_button() {
        let rows = rows(&chart(), &folded(&[]));
        let suresh = rows
            .iter()
            .find(|row| row.name == "Suresh")
            .expect("suresh");
        assert!(!suresh.is_group);
        assert!(!suresh.toggleable);
        assert_eq!(suresh.debit, 0);
        assert_eq!(suresh.credit, 10_000);
        assert_eq!(suresh.ledgers, 1);
    }

    #[test]
    fn a_figure_is_blank_when_there_is_nothing_on_that_side() {
        assert_eq!(figure(0), "");
        assert_eq!(figure(40_000), money::format_amount(40_000));
        assert_ne!(figure(40_000), figure(0));
    }
}
