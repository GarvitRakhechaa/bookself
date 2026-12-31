//! F12: which columns a table shows, and in what order.
//!
//! Every report has columns a shopkeeper may not want -- the group a ledger sits in, the HSN
//! of an item, the narration of a voucher -- and the one thing he does want is often the one
//! column this build put last. So the window gives him the table he asked for instead of the
//! table somebody else chose: hide a column, bring another forward, and the choice is kept
//! with the books (`app_meta`), so it is still his choice the next time the file opens.
//!
//! The rules are here rather than in the drawing code because they are the part that can be
//! wrong: a stored choice must survive a build that renamed a column, must never leave a table
//! with nothing in it, and must not be able to grow.

use bookself_core::db;
use bookself_core::Result;
use rusqlite::Connection;

/// A table whose columns the shopkeeper can choose.
///
/// Only the tables that carry optional columns are here. A ledger statement, a ratio list or
/// an ageing grid shows what it shows: every column on it is part of the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    TrialBalance,
    DayBook,
    StockSummary,
}

impl Screen {
    /// Every configurable table, so a caller can load them all at once.
    pub const ALL: [Screen; 3] = [Screen::TrialBalance, Screen::DayBook, Screen::StockSummary];

    /// Stable identifier: also the suffix of the key the choice is kept under.
    pub fn key(self) -> &'static str {
        match self {
            Self::TrialBalance => "trial_balance",
            Self::DayBook => "day_book",
            Self::StockSummary => "stock_summary",
        }
    }

    /// Every column the table has, in the order a shop that has never configured it sees.
    pub fn columns(self) -> &'static [&'static str] {
        match self {
            Self::TrialBalance => &["ledger", "group", "nature", "debit", "credit"],
            Self::DayBook => &["date", "voucher", "type", "narration", "amount", "currency"],
            Self::StockSummary => &["item", "unit", "hsn", "closing", "reorder", "rate", "value"],
        }
    }

    /// The `app_meta` key the choice is kept under. One row per table, so configuring the
    /// day book cannot move a column on the trial balance.
    pub fn meta_key(self) -> String {
        format!("columns.{}", self.key())
    }
}

/// The columns one table shows, in the order it shows them. Anything not in `order` is hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnSet {
    screen: Screen,
    order: Vec<String>,
}

impl ColumnSet {
    /// The table as a shop that has never configured it sees it: every column, in order.
    pub fn new(screen: Screen) -> Self {
        Self {
            screen,
            order: screen.columns().iter().map(|key| key.to_string()).collect(),
        }
    }

    /// The choice kept with these books, or [`ColumnSet::new`] when there is none.
    pub fn load(conn: &Connection, screen: Screen) -> Self {
        let stored = db::meta_get(conn, &screen.meta_key())
            .ok()
            .flatten()
            .unwrap_or_default();
        Self::decode(screen, &stored)
    }

    /// Keep the choice with the books. The next person to open the file gets this table.
    pub fn save(&self, conn: &Connection) -> Result<()> {
        db::meta_set(conn, &self.screen.meta_key(), &self.encode())
    }

    /// Read a stored choice. A column this build no longer has is dropped, the stored order
    /// is kept, and a value that names no column we know is treated as no choice at all --
    /// so a file written by another version can never leave a table with nothing in it.
    pub fn decode(screen: Screen, stored: &str) -> Self {
        let known = screen.columns();
        let mut order: Vec<String> = Vec::new();
        for key in stored.split(',') {
            let key = key.trim();
            if key.is_empty() || !known.contains(&key) || order.iter().any(|have| have == key) {
                continue;
            }
            order.push(key.to_string());
        }
        if order.is_empty() {
            return Self::new(screen);
        }
        Self { screen, order }
    }

    /// The choice as it is stored: the visible columns, in order, comma-separated.
    pub fn encode(&self) -> String {
        self.order.join(",")
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// The columns to draw, left to right.
    pub fn visible(&self) -> &[String] {
        &self.order
    }

    pub fn shows(&self, key: &str) -> bool {
        self.order.iter().any(|have| have == key)
    }

    /// Hide a column, or bring it back at the end. The last visible column stays: a table
    /// with no columns is not a choice, it is a table nobody can read.
    ///
    /// Returns whether anything changed.
    pub fn toggle(&mut self, key: &str) -> bool {
        if !self.screen.columns().contains(&key) {
            return false;
        }
        if let Some(index) = self.order.iter().position(|have| have == key) {
            if self.order.len() == 1 {
                return false;
            }
            self.order.remove(index);
        } else {
            self.order.push(key.to_string());
        }
        true
    }

    /// Move a column one place to the left. False at the left edge, and for a hidden column.
    pub fn move_up(&mut self, key: &str) -> bool {
        match self.order.iter().position(|have| have == key) {
            Some(0) | None => false,
            Some(index) => {
                self.order.swap(index - 1, index);
                true
            }
        }
    }

    /// Move a column one place to the right. False at the right edge.
    pub fn move_down(&mut self, key: &str) -> bool {
        let Some(index) = self.order.iter().position(|have| have == key) else {
            return false;
        };
        if index + 1 >= self.order.len() {
            return false;
        }
        self.order.swap(index, index + 1);
        true
    }

    /// Back to every column, in the order this build ships.
    pub fn reset(&mut self) {
        *self = Self::new(self.screen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bookself_core::db;
    use std::path::Path;

    fn memory() -> Connection {
        db::init(Path::new(":memory:")).expect("in-memory books")
    }

    /// The columns as drawn, left to right, as plain strings: `&[String]` does not compare
    /// against `&[&str]` without this.
    fn shown(set: &ColumnSet) -> Vec<&str> {
        set.visible().iter().map(String::as_str).collect()
    }

    #[test]
    fn a_table_nobody_configured_shows_every_column_in_order() {
        let set = ColumnSet::new(Screen::TrialBalance);
        assert_eq!(
            shown(&set),
            ["ledger", "group", "nature", "debit", "credit"]
        );
        assert!(set.shows("nature"));
    }

    #[test]
    fn hiding_a_column_takes_it_out_and_showing_it_brings_it_back_last() {
        let mut set = ColumnSet::new(Screen::DayBook);
        assert!(set.toggle("narration"));
        assert!(!set.shows("narration"));
        assert_eq!(set.visible().len(), 5);

        assert!(set.toggle("narration"));
        assert_eq!(
            set.visible().last().map(String::as_str),
            Some("narration"),
            "a column brought back is at the end, where the eye expects a new one"
        );
    }

    #[test]
    fn the_last_column_cannot_be_hidden() {
        let mut set = ColumnSet::new(Screen::StockSummary);
        for key in ["unit", "hsn", "closing", "reorder", "rate", "value"] {
            assert!(set.toggle(key), "{key} could be hidden");
        }
        assert_eq!(shown(&set), ["item"]);
        assert!(
            !set.toggle("item"),
            "a table with nothing in it is not a choice"
        );
        assert_eq!(shown(&set), ["item"]);
    }

    #[test]
    fn a_column_moves_one_place_and_stops_at_the_edge() {
        let mut set = ColumnSet::new(Screen::TrialBalance);
        assert!(
            !set.move_up("ledger"),
            "nothing is left of the first column"
        );
        assert!(set.move_up("debit"));
        assert_eq!(
            shown(&set),
            ["ledger", "group", "debit", "nature", "credit"]
        );
        assert!(!set.move_down("credit"), "nothing is right of the last");
        assert!(set.move_down("ledger"));
        assert_eq!(
            shown(&set),
            ["group", "ledger", "debit", "nature", "credit"]
        );
        assert!(!set.move_up("hsn"), "a column this table does not have");
    }

    #[test]
    fn a_choice_survives_the_round_trip_through_the_file() {
        let mut set = ColumnSet::new(Screen::StockSummary);
        set.toggle("hsn");
        set.move_up("value");
        let stored = set.encode();
        assert_eq!(ColumnSet::decode(Screen::StockSummary, &stored), set);
    }

    #[test]
    fn a_column_this_build_no_longer_has_is_dropped() {
        let set = ColumnSet::decode(Screen::TrialBalance, "ledger,profit_centre,debit,credit");
        assert_eq!(shown(&set), ["ledger", "debit", "credit"]);
        assert!(!set.shows("profit_centre"));
    }

    #[test]
    fn the_stored_order_is_the_order_that_is_drawn() {
        let set = ColumnSet::decode(Screen::DayBook, "amount,date,voucher");
        assert_eq!(
            shown(&set),
            ["amount", "date", "voucher"],
            "a table configured for the total first opens with the total first"
        );
    }

    #[test]
    fn a_value_that_names_no_column_is_no_choice_at_all() {
        for stored in ["", "   ", ",,,", "profit_centre,gst_rate_bp"] {
            let set = ColumnSet::decode(Screen::TrialBalance, stored);
            assert_eq!(
                set,
                ColumnSet::new(Screen::TrialBalance),
                "{stored:?} must not leave the table empty"
            );
        }
    }

    #[test]
    fn one_table_s_choice_is_not_another_table_s() {
        let conn = memory();
        let mut day_book = ColumnSet::new(Screen::DayBook);
        day_book.toggle("narration");
        day_book.save(&conn).expect("saved");

        assert!(!ColumnSet::load(&conn, Screen::DayBook).shows("narration"));
        assert_eq!(
            ColumnSet::load(&conn, Screen::TrialBalance),
            ColumnSet::new(Screen::TrialBalance)
        );
    }

    #[test]
    fn a_saved_choice_comes_back_the_next_time_the_books_open() {
        let conn = memory();
        let mut set = ColumnSet::new(Screen::TrialBalance);
        set.toggle("group");
        set.toggle("nature");
        set.move_up("credit");
        set.save(&conn).expect("saved");

        assert_eq!(ColumnSet::load(&conn, Screen::TrialBalance), set);
        assert_eq!(shown(&set), ["ledger", "credit", "debit"]);
    }

    #[test]
    fn reset_brings_every_column_back() {
        let mut set = ColumnSet::new(Screen::DayBook);
        set.toggle("currency");
        set.toggle("narration");
        set.move_down("date");
        set.reset();
        assert_eq!(set, ColumnSet::new(Screen::DayBook));
    }
}
