//! Pressing a figure opens what it is made of.
//!
//! A report that shows a number nobody can open sends the shopkeeper hunting for the vouchers
//! by hand, which is the work the books were supposed to save. So every row that stands for
//! something the books know by name is a door: a ledger opens its own account, an item opens
//! its ledger, a movement opens the day it was entered on.
//!
//! The rule lives here, away from egui, for one reason: a place in a screen is a value, so
//! what the window does when a figure is pressed can be tested without a window. Nothing in
//! this module reads the books -- it only says which report is behind which row.

use bookself_core::export::ReportKind;
use bookself_core::search::{Hit, HitKind};

/// How many steps the trail keeps. The point of it is the way back, not the history of the
/// afternoon; past a dozen the oldest step is dropped.
const TRAIL_LIMIT: usize = 12;

/// What a pressed row stands for: the one thing the next report is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A ledger by name -- the account behind a figure.
    Ledger(String),
    /// One item by name -- the moves behind a quantity.
    Item(String),
    /// One day -- the vouchers behind a closing balance.
    Day(String),
    /// One group -- every voucher whose legs landed on it or anywhere under it.
    Group(String),
}

impl Target {
    /// The report this target opens.
    pub fn kind(&self) -> ReportKind {
        match self {
            Self::Ledger(_) => ReportKind::LedgerStatement,
            Self::Item(_) => ReportKind::ItemLedger,
            Self::Day(_) => ReportKind::DayBook,
            Self::Group(_) => ReportKind::GroupVouchers,
        }
    }
}

/// Where a SmartFind hit leads: a ledger to its account, an item to its ledger, a voucher to
/// the day it was written on. A voucher with no date is not a door -- the day book needs one.
pub fn target_for(hit: &Hit) -> Option<Target> {
    match hit.kind {
        HitKind::Ledger => Some(Target::Ledger(hit.label.clone())),
        HitKind::Item => Some(Target::Item(hit.label.clone())),
        HitKind::Voucher => hit.date.clone().map(Target::Day),
    }
}

/// A place in the reports screen: which report, over which window, narrowed to what.
///
/// This is everything that decides which figures are on screen, so a place is enough to go
/// back to -- which is what makes the trail cheap and exact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub kind: ReportKind,
    /// The window the report is read over, as typed: `2026-04-01`.
    pub from: String,
    pub to: String,
    /// Only a ledger statement uses this.
    pub ledger: String,
    /// Only the item ledger uses this.
    pub item: String,
    /// Only group vouchers uses this: the branch of the chart being read.
    pub group: String,
}

impl Place {
    pub fn new(kind: ReportKind) -> Self {
        Self {
            kind,
            from: String::new(),
            to: String::new(),
            ledger: String::new(),
            item: String::new(),
            group: String::new(),
        }
    }

    /// This place after pressing a row: the window is kept, and the narrowing that does not
    /// belong to the new report is dropped, so going back finds what was on screen.
    ///
    /// A row whose name is blank opens nothing -- a statement of no ledger is not a report.
    pub fn drilled(&self, target: Target) -> Option<Self> {
        let mut next = Place::new(self.kind);
        next.from = self.from.clone();
        next.to = self.to.clone();
        match target {
            Target::Ledger(name) => {
                let name = name.trim();
                if name.is_empty() {
                    return None;
                }
                next.kind = ReportKind::LedgerStatement;
                next.ledger = name.to_string();
            }
            Target::Item(name) => {
                let name = name.trim();
                if name.is_empty() {
                    return None;
                }
                next.kind = ReportKind::ItemLedger;
                next.item = name.to_string();
            }
            Target::Day(date) => {
                let date = date.trim();
                if date.is_empty() {
                    return None;
                }
                next.kind = ReportKind::DayBook;
                next.from = date.to_string();
                next.to = date.to_string();
            }
            Target::Group(name) => {
                let name = name.trim();
                if name.is_empty() {
                    return None;
                }
                next.kind = ReportKind::GroupVouchers;
                next.group = name.to_string();
            }
        }
        Some(next)
    }

    /// What this place is narrowed to, once it is: the ledger, the item, or the day.
    pub fn narrowed_to(&self) -> Option<&str> {
        let narrowed = match self.kind {
            ReportKind::LedgerStatement => self.ledger.as_str(),
            ReportKind::ItemLedger => self.item.as_str(),
            ReportKind::GroupVouchers => self.group.as_str(),
            ReportKind::DayBook => self.to.as_str(),
            _ => "",
        };
        let narrowed = narrowed.trim();
        if narrowed.is_empty() {
            None
        } else {
            Some(narrowed)
        }
    }

    /// The same place with a fresh window: what the two date boxes do.
    pub fn in_window(&self, from: &str, to: &str) -> Self {
        let mut next = self.clone();
        next.from = from.to_string();
        next.to = to.to_string();
        next
    }
}

/// The way back: every place walked through to get here, newest last.
#[derive(Debug, Clone, Default)]
pub struct Trail {
    places: Vec<Place>,
}

impl Trail {
    /// Step from `current` to `next`. Walking to the place you are already standing on is
    /// not a step, so pressing the same row twice does not fill the trail with itself.
    pub fn walk(&mut self, current: &Place, next: Place) {
        if *current == next {
            return;
        }
        self.places.push(current.clone());
        if self.places.len() > TRAIL_LIMIT {
            self.places.remove(0);
        }
    }

    /// One step back, if there is one.
    pub fn back(&mut self) -> Option<Place> {
        self.places.pop()
    }

    /// Where the screen came from, oldest first -- what the breadcrumb shows.
    pub fn steps(&self) -> impl Iterator<Item = &Place> {
        self.places.iter()
    }

    pub fn depth(&self) -> usize {
        self.places.len()
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Forget the trail: the next drill starts a new one.
    pub fn clear(&mut self) {
        self.places.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trial_balance() -> Place {
        Place {
            kind: ReportKind::TrialBalance,
            from: "2026-04-01".to_string(),
            to: "2026-12-31".to_string(),
            ledger: String::new(),
            item: String::new(),
            group: String::new(),
        }
    }

    #[test]
    fn a_ledger_row_opens_its_own_statement() {
        let next = trial_balance()
            .drilled(Target::Ledger("Ram Traders".to_string()))
            .expect("a place");
        assert_eq!(next.kind, ReportKind::LedgerStatement);
        assert_eq!(next.ledger, "Ram Traders");
        assert_eq!(next.narrowed_to(), Some("Ram Traders"));
    }

    #[test]
    fn an_item_row_opens_the_item_ledger() {
        let next = trial_balance()
            .drilled(Target::Item("MS Angle 40x40".to_string()))
            .expect("a place");
        assert_eq!(next.kind, ReportKind::ItemLedger);
        assert_eq!(next.narrowed_to(), Some("MS Angle 40x40"));
    }

    #[test]
    fn a_movement_opens_the_day_it_happened_on() {
        let next = trial_balance()
            .drilled(Target::Day("2026-09-14".to_string()))
            .expect("a place");
        assert_eq!(next.kind, ReportKind::DayBook);
        assert_eq!(
            (next.from.as_str(), next.to.as_str()),
            ("2026-09-14", "2026-09-14")
        );
        assert_eq!(next.narrowed_to(), Some("2026-09-14"));
    }

    #[test]
    fn the_drill_keeps_the_window_the_report_was_read_over() {
        let place = trial_balance();
        let next = place
            .drilled(Target::Ledger("Cash".to_string()))
            .expect("a place");
        assert_eq!(next.from, place.from);
        assert_eq!(next.to, place.to);
    }

    #[test]
    fn a_drill_drops_the_narrowing_the_new_report_cannot_use() {
        let statement = trial_balance()
            .drilled(Target::Ledger("Cash".to_string()))
            .expect("a place");
        let item = statement
            .drilled(Target::Item("MS Angle 40x40".to_string()))
            .expect("a place");
        assert_eq!(item.kind, ReportKind::ItemLedger);
        assert!(
            item.ledger.is_empty(),
            "a ledger name left behind would be read by the wrong report"
        );
    }

    #[test]
    fn a_row_with_no_name_opens_nothing() {
        assert_eq!(
            trial_balance().drilled(Target::Ledger("   ".to_string())),
            None
        );
        assert_eq!(trial_balance().drilled(Target::Item(String::new())), None);
        assert_eq!(trial_balance().drilled(Target::Day("".to_string())), None);
    }

    #[test]
    fn a_group_row_opens_every_voucher_that_touched_it() {
        let next = trial_balance()
            .drilled(Target::Group("Current Assets".to_string()))
            .expect("a place");
        assert_eq!(next.kind, ReportKind::GroupVouchers);
        assert_eq!(next.group, "Current Assets");
        assert_eq!(next.narrowed_to(), Some("Current Assets"));
    }

    #[test]
    fn a_drill_into_a_group_drops_the_ledger_it_was_read_from() {
        let statement = trial_balance()
            .drilled(Target::Ledger("Cash".to_string()))
            .expect("a place");
        let group = statement
            .drilled(Target::Group("Current Assets".to_string()))
            .expect("a place");
        assert!(
            group.ledger.is_empty(),
            "a ledger name left behind would be read by the wrong report"
        );
        assert!(!group.group.is_empty(), "the group is what it is about");
    }

    #[test]
    fn a_group_with_no_name_opens_nothing() {
        assert_eq!(
            trial_balance().drilled(Target::Group("   ".to_string())),
            None
        );
    }

    #[test]
    fn a_report_nobody_narrowed_says_so() {
        let place = trial_balance();
        assert_eq!(place.narrowed_to(), None);
        assert_eq!(
            Place::new(ReportKind::BalanceSheet).narrowed_to(),
            None,
            "an empty ledger box is not a narrowing"
        );
    }

    #[test]
    fn back_returns_to_where_the_press_happened() {
        let mut trail = Trail::default();
        let root = trial_balance();
        let statement = root
            .drilled(Target::Ledger("Ram Traders".to_string()))
            .expect("a place");
        trail.walk(&root, statement.clone());
        let day = statement
            .drilled(Target::Day("2026-09-14".to_string()))
            .expect("a place");
        trail.walk(&statement, day.clone());

        assert_eq!(trail.depth(), 2);
        assert_eq!(trail.back(), Some(statement.clone()));
        assert_eq!(trail.back(), Some(root.clone()));
        assert_eq!(trail.back(), None, "the root is where the trail ends");
        assert!(trail.is_empty());
    }

    #[test]
    fn walking_to_the_place_you_are_standing_on_is_not_a_step() {
        let mut trail = Trail::default();
        let place = trial_balance();
        trail.walk(&place, place.clone());
        assert!(trail.is_empty());
    }

    #[test]
    fn the_trail_is_the_way_back_and_not_the_afternoon() {
        let mut trail = Trail::default();
        let mut here = trial_balance();
        // One walk more than the trail can hold, so the oldest steps must fall off.
        let mut left_behind = String::new();
        for step in 0..TRAIL_LIMIT + 4 {
            let next = here
                .drilled(Target::Ledger(format!("Ledger {step}")))
                .expect("a place");
            left_behind = here.ledger.clone();
            trail.walk(&here, next.clone());
            here = next;
        }
        assert_eq!(trail.depth(), TRAIL_LIMIT);
        // A step back lands on the place the last press was made from, not the press itself.
        assert_eq!(
            trail.back().expect("a step back").ledger,
            left_behind,
            "the newest step is the one kept"
        );
        assert_eq!(
            here.ledger,
            format!("Ledger {}", TRAIL_LIMIT + 3),
            "and the screen is where the last press took it"
        );
    }

    fn a_hit(kind: HitKind, label: &str, date: Option<&str>) -> Hit {
        Hit {
            kind,
            label: label.to_string(),
            detail: String::new(),
            date: date.map(str::to_string),
            score: 900,
        }
    }

    #[test]
    fn a_ledger_hit_opens_its_account() {
        let hit = a_hit(HitKind::Ledger, "Ram Traders", None);
        assert_eq!(
            target_for(&hit),
            Some(Target::Ledger("Ram Traders".to_string()))
        );
    }

    #[test]
    fn an_item_hit_opens_the_item_ledger() {
        let hit = a_hit(HitKind::Item, "MS Angle 40x40", None);
        assert_eq!(
            target_for(&hit),
            Some(Target::Item("MS Angle 40x40".to_string()))
        );
    }

    #[test]
    fn a_voucher_hit_opens_the_day_it_was_written_on() {
        let hit = a_hit(HitKind::Voucher, "INV-12", Some("2026-09-14"));
        assert_eq!(
            target_for(&hit),
            Some(Target::Day("2026-09-14".to_string()))
        );
    }

    #[test]
    fn a_voucher_with_no_day_opens_nothing() {
        let hit = a_hit(HitKind::Voucher, "INV-12", None);
        assert_eq!(target_for(&hit), None);
    }

    #[test]
    fn what_the_breadcrumb_shows_is_what_was_walked_through() {
        let mut trail = Trail::default();
        let root = trial_balance();
        let statement = root
            .drilled(Target::Ledger("Cash".to_string()))
            .expect("a place");
        trail.walk(&root, statement);
        let kinds: Vec<ReportKind> = trail.steps().map(|place| place.kind).collect();
        assert_eq!(kinds, vec![ReportKind::TrialBalance]);
        trail.clear();
        assert_eq!(trail.steps().count(), 0);
    }
}
