//! Reports as plain text: fixed-width columns, one line per row.
//!
//! This is deliberately the same data and the same labels the egui report screen will
//! use, so the numbers can be checked from a terminal today and drawn in a window
//! later without a second implementation of the layout logic.

use crate::i18n::{Key, Lang};
use bookself_core::money;
use bookself_core::reports::{GstSummary, ProfitAndLoss, TrialBalance};

const NAME_WIDTH: usize = 28;
const GROUP_WIDTH: usize = 20;
const NATURE_WIDTH: usize = 10;
const SECTION_WIDTH: usize = 10;
const AMOUNT_WIDTH: usize = 16;

/// A totals line gets the whole label: section + ledger + group, so the text is never
/// cut in half. The narrower columns printed "Total inco" and "Net GST pa".
const TOTAL_LABEL_WIDTH: usize = 60;

/// Title, subtitle and a rule underneath — the top of every report.
pub fn heading(title: &str, subtitle: &str) -> String {
    let width = title.chars().count().max(subtitle.chars().count());
    format!("{title}\n{subtitle}\n{}", "-".repeat(width))
}

/// A ledger-by-ledger balance sheet of every account that is not nil.
pub fn trial_balance(lang: Lang, tb: &TrialBalance) -> String {
    let mut lines = vec![row(&[
        (lang.t(Key::ColumnLedger), NAME_WIDTH, false),
        (lang.t(Key::ColumnGroup), GROUP_WIDTH, false),
        (lang.t(Key::ColumnNature), NATURE_WIDTH, false),
        (lang.t(Key::ColumnDebit), AMOUNT_WIDTH, true),
        (lang.t(Key::ColumnCredit), AMOUNT_WIDTH, true),
    ])];

    for balance in &tb.rows {
        let debit = money::format_amount(balance.debit_balance());
        let credit = money::format_amount(balance.credit_balance());
        lines.push(row(&[
            (balance.name.as_str(), NAME_WIDTH, false),
            (balance.group_name.as_str(), GROUP_WIDTH, false),
            (balance.nature.as_str(), NATURE_WIDTH, false),
            (debit.as_str(), AMOUNT_WIDTH, true),
            (credit.as_str(), AMOUNT_WIDTH, true),
        ]));
    }

    let total_debit = money::format_amount(tb.total_debit);
    let total_credit = money::format_amount(tb.total_credit);
    lines.push(row(&[
        (lang.t(Key::RowTotal), TOTAL_LABEL_WIDTH, false),
        (total_debit.as_str(), AMOUNT_WIDTH, true),
        (total_credit.as_str(), AMOUNT_WIDTH, true),
    ]));
    lines.join("\n")
}

/// Income first, then expenses, then the bottom line.
pub fn profit_and_loss(lang: Lang, pnl: &ProfitAndLoss) -> String {
    let mut lines = vec![row(&[
        (lang.t(Key::ColumnSection), SECTION_WIDTH, false),
        (lang.t(Key::ColumnLedger), NAME_WIDTH, false),
        (lang.t(Key::ColumnGroup), GROUP_WIDTH, false),
        (lang.t(Key::ColumnAmount), AMOUNT_WIDTH, true),
    ])];

    for balance in &pnl.income {
        let amount = money::format_amount(balance.credit_movement());
        lines.push(row(&[
            (lang.t(Key::SectionIncome), SECTION_WIDTH, false),
            (balance.name.as_str(), NAME_WIDTH, false),
            (balance.group_name.as_str(), GROUP_WIDTH, false),
            (amount.as_str(), AMOUNT_WIDTH, true),
        ]));
    }
    let total_income = money::format_amount(pnl.total_income);
    lines.push(total_row(lang.t(Key::RowTotalIncome), &total_income));

    for balance in &pnl.expense {
        let amount = money::format_amount(balance.debit_movement());
        lines.push(row(&[
            (lang.t(Key::SectionExpense), SECTION_WIDTH, false),
            (balance.name.as_str(), NAME_WIDTH, false),
            (balance.group_name.as_str(), GROUP_WIDTH, false),
            (amount.as_str(), AMOUNT_WIDTH, true),
        ]));
    }
    let total_expense = money::format_amount(pnl.total_expense);
    lines.push(total_row(lang.t(Key::RowTotalExpense), &total_expense));

    let label = if pnl.is_profit() {
        lang.t(Key::RowNetProfit)
    } else {
        lang.t(Key::RowNetLoss)
    };
    // The label already says "loss", so the figure is printed without a sign.
    let profit = money::format_amount(pnl.profit().abs());
    lines.push(total_row(label, &profit));
    lines.join("\n")
}

/// Output tax, input tax, and what is actually payable.
pub fn gst_summary(lang: Lang, gst: &GstSummary) -> String {
    let mut lines = vec![row(&[
        (lang.t(Key::ColumnSection), SECTION_WIDTH, false),
        (lang.t(Key::ColumnLedger), NAME_WIDTH, false),
        (lang.t(Key::ColumnGroup), GROUP_WIDTH, false),
        (lang.t(Key::ColumnAmount), AMOUNT_WIDTH, true),
    ])];

    for balance in &gst.output {
        let amount = money::format_amount(-balance.net());
        lines.push(row(&[
            (lang.t(Key::SectionOutput), SECTION_WIDTH, false),
            (balance.name.as_str(), NAME_WIDTH, false),
            (balance.group_name.as_str(), GROUP_WIDTH, false),
            (amount.as_str(), AMOUNT_WIDTH, true),
        ]));
    }
    let total_output = money::format_amount(gst.total_output);
    lines.push(total_row(lang.t(Key::RowTotalOutput), &total_output));

    for balance in &gst.input {
        let amount = money::format_amount(balance.net());
        lines.push(row(&[
            (lang.t(Key::SectionInput), SECTION_WIDTH, false),
            (balance.name.as_str(), NAME_WIDTH, false),
            (balance.group_name.as_str(), GROUP_WIDTH, false),
            (amount.as_str(), AMOUNT_WIDTH, true),
        ]));
    }
    let total_input = money::format_amount(gst.total_input);
    lines.push(total_row(lang.t(Key::RowTotalInput), &total_input));

    let payable = gst.net_payable();
    let label = if payable >= 0 {
        lang.t(Key::RowNetPayable)
    } else {
        lang.t(Key::RowCreditCarriedForward)
    };
    let amount = money::format_amount(payable.abs());
    lines.push(total_row(label, &amount));
    lines.join("\n")
}

/// A totals line: one wide label, then the amount on the right.
fn total_row(label: &str, amount: &str) -> String {
    row(&[
        (label, TOTAL_LABEL_WIDTH, false),
        (amount, AMOUNT_WIDTH, true),
    ])
}

/// One line of columns. `(text, width, right_aligned)`; long text is cut, never
/// allowed to push the columns out of shape.
fn row(cells: &[(&str, usize, bool)]) -> String {
    let mut out = String::new();
    for (index, (text, width, right)) in cells.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let clipped: String = text.chars().take(*width).collect();
        let gap = width.saturating_sub(clipped.chars().count());
        if *right {
            out.push_str(&" ".repeat(gap));
            out.push_str(&clipped);
        } else {
            out.push_str(&clipped);
            out.push_str(&" ".repeat(gap));
        }
    }
    out.trim_end().to_string()
}
