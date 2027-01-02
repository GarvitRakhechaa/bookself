//! The bar across the top: eight buttons, four of which open a short menu.
//!
//! It used to be one tab per screen and one more per voucher kind -- twenty-seven by 0.11.0,
//! all in a single row. On a 1366-wide shop laptop the last of them ("Settings",
//! "Orders & challans", and every voucher tab after "Receipt") were laid out past the right
//! edge with nothing to scroll them into view: Ctrl+K found them, a mouse did not.
//!
//! So the bar is eight buttons now, and what lives under each one is **data in this module**
//! rather than a run of `if` in the drawing code. That is what makes the check possible:
//! [`tests::every_screen_is_on_the_bar_exactly_once`] walks [`Screen::ALL`] and fails if a
//! screen is on the bar twice or not at all. A new screen with no home here cannot ship
//! unreachable -- the gate says so first.
//!
//! Nothing in this module draws. It is a table, so it can be read and tested without a window.

use crate::entry::Kind;
use crate::gui::Screen;
use crate::i18n::{Key, Lang};
use crate::keys;

/// How long the pointer has to rest on a button before its menu opens, in seconds.
///
/// Long enough that crossing the bar on the way to somewhere else opens nothing, short
/// enough to read as "it opened by itself".
pub(crate) const DWELL: f64 = 0.15;

/// How wide a menu is drawn, in points. Wide enough for "Chart of accounts".
pub(crate) const MENU_WIDTH: f32 = 190.0;

/// The arrow on a button that opens a menu: the promise that it does not go anywhere by
/// itself.
///
/// The glyph matters, and it is not the obvious one. It was `\u{25be}` (a small down triangle),
/// which lives only in **Hack** -- the face egui uses for *monospace*. The bar draws in the
/// proportional face, whose fallbacks are Ubuntu-Light, NotoEmoji and the emoji icon font, none
/// of which has that code point; what a shop saw was an empty box beside every menu. `\u{23f7}`
/// is in the emoji icon font, which every family falls back to, in both languages (the
/// Devanagari font `fonts.rs` borrows is pushed on the end, so it changes nothing here).
///
/// `pub` only so `tests/window.rs` types the same arrow the bar draws, instead of a copy that
/// could drift from it.
pub const ARROW: &str = " \u{23f7}";

/// One row under a button: a screen, or the entry form set to one voucher kind.
///
/// The voucher kinds are rows instead of screens because the eight of them are one screen
/// told apart by a field, which is how the form has always worked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Item {
    Screen(Screen),
    Kind(Kind),
}

impl Item {
    /// The words on the row, from the one table every label comes from.
    pub(crate) fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Screen(screen) => lang.t(keys::screen_key(screen)),
            Self::Kind(kind) => kind.heading(lang),
        }
    }

    /// Is the window standing on this row? This is what highlights it.
    pub(crate) fn is_here(self, screen: Screen, kind: Kind) -> bool {
        match self {
            Self::Screen(own) => own == screen,
            Self::Kind(own) => screen == Screen::Entry && own == kind,
        }
    }
}

/// A button on the bar: a screen of its own, or a menu of them.
pub(crate) struct Group {
    /// The words on the button. A button that opens nothing says the same thing as its only
    /// row -- `a_button_that_opens_nothing_says_what_it_opens` holds the two together.
    pub(crate) title: Key,
    pub(crate) items: &'static [Item],
}

impl Group {
    /// True when this button opens a menu instead of going somewhere.
    pub(crate) fn is_menu(&self) -> bool {
        self.items.len() > 1
    }

    /// Does the window stand on something inside this button?
    pub(crate) fn holds(&self, screen: Screen) -> bool {
        self.items.iter().any(|item| match item {
            Item::Screen(own) => *own == screen,
            // All eight money vouchers are the entry screen; the form's kind tells them apart.
            Item::Kind(_) => screen == Screen::Entry,
        })
    }
}

/// The bar, left to right, in the order a shop works in: home, what to enter, what is already
/// in the books, what the books add up to, the masters behind them, the return, the bank, and
/// the things opened once a month rather than daily.
///
/// Anything not in here is not on the bar. That is the point of the table.
pub(crate) const BAR: [Group; 8] = [
    Group {
        title: Key::NavDashboard,
        items: &[Item::Screen(Screen::Dashboard)],
    },
    Group {
        title: Key::NavEntry,
        items: &[
            Item::Kind(Kind::Sale),
            Item::Kind(Kind::CreditNote),
            Item::Kind(Kind::Purchase),
            Item::Kind(Kind::DebitNote),
            Item::Kind(Kind::Receipt),
            Item::Kind(Kind::Payment),
            Item::Kind(Kind::Contra),
            Item::Kind(Kind::Journal),
            // The ninth entry form: goods move and no money does. It is a row in this menu, not
            // a button on the bar -- the bar is eight, and stays eight (m113).
            Item::Kind(Kind::StockJournal),
        ],
    },
    Group {
        title: Key::NavGroupBooks,
        items: &[
            Item::Screen(Screen::Books),
            Item::Screen(Screen::Vouchers),
            Item::Screen(Screen::Clarify),
            Item::Screen(Screen::Exceptions),
            Item::Screen(Screen::EditLog),
        ],
    },
    Group {
        title: Key::NavReports,
        items: &[Item::Screen(Screen::Reports)],
    },
    Group {
        title: Key::NavGroupMasters,
        items: &[
            Item::Screen(Screen::Masters),
            Item::Screen(Screen::Chart),
            Item::Screen(Screen::Items),
            Item::Screen(Screen::Count),
            Item::Screen(Screen::PriceList),
            Item::Screen(Screen::Recurring),
            Item::Screen(Screen::Documents),
            Item::Screen(Screen::Shop),
        ],
    },
    Group {
        title: Key::NavReturns,
        items: &[Item::Screen(Screen::Returns)],
    },
    Group {
        title: Key::NavBank,
        items: &[Item::Screen(Screen::Bank)],
    },
    Group {
        title: Key::NavGroupSetup,
        items: &[
            Item::Screen(Screen::Safety),
            Item::Screen(Screen::Exchange),
            Item::Screen(Screen::Settings),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// How many buttons claim a screen. One, or the bar cannot say where the window is.
    fn claims(screen: Screen) -> usize {
        BAR.iter().filter(|group| group.holds(screen)).count()
    }

    /// Every screen is reachable from the bar, and no screen is under two buttons.
    ///
    /// This is the whole reason the bar is a table: a screen added to `Screen::ALL` and left
    /// out of `BAR` used to be a screen nobody could open -- found by Ctrl+K, not by a mouse.
    #[test]
    fn every_screen_is_on_the_bar_exactly_once() {
        for screen in Screen::ALL {
            assert_eq!(
                claims(screen),
                1,
                "{} buttons claim one screen; the bar must hold it once",
                claims(screen)
            );
        }
    }

    /// All eight money vouchers are one row each, and the three documents are not on the bar.
    ///
    /// Documents are not money: they are opened from the orders screen, where they are
    /// listed beside the sale they came from. Putting them on the bar would promise a posting
    /// they do not make.
    #[test]
    fn every_money_voucher_is_one_row_somewhere() {
        for kind in Kind::ALL {
            let rows = BAR
                .iter()
                .flat_map(|group| group.items.iter())
                .filter(|item| **item == Item::Kind(kind))
                .count();
            assert_eq!(rows, 1, "a voucher kind is on the bar {rows} times");
        }
    }

    /// A button that opens nothing draws as a plain button, so its title *is* its row: the two
    /// drifting apart would mean a button that says "Reports" and opens something else.
    #[test]
    fn a_button_that_opens_nothing_says_what_it_opens() {
        for group in BAR.iter().filter(|group| !group.is_menu()) {
            let row = group.items.first().expect("a button with no row");
            assert_eq!(Lang::En.t(group.title), row.label(Lang::En));
            assert_eq!(Lang::Hi.t(group.title), row.label(Lang::Hi));
        }
    }

    /// No menu lists the same row twice -- two identical lines, only one of which works.
    #[test]
    fn no_menu_lists_the_same_row_twice() {
        for group in BAR.iter() {
            for (index, item) in group.items.iter().enumerate() {
                assert!(
                    !group.items[index + 1..].contains(item),
                    "the same row is listed twice under one button"
                );
            }
        }
    }

    /// Eight buttons, and no menu so long that it needs a scroll of its own.
    ///
    /// The whole change is about fitting a 1366-wide window; a menu taller than the screen
    /// would be the same problem standing up. The entry menu holds nine rows since m113 (the
    /// eight money vouchers and the stock journal, which posts no money but is entered like a
    /// voucher), so nine is the ceiling -- a tenth would have to be a screen of its own.
    #[test]
    fn the_bar_is_eight_buttons_and_no_menu_is_a_wall() {
        assert_eq!(BAR.len(), 8);
        for group in BAR.iter() {
            assert!(
                group.items.len() <= 9,
                "a menu with {} rows is a screen, not a menu",
                group.items.len()
            );
        }
    }
}
