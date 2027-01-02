//! The key map: one table for every chord the window answers to.
//!
//! Until now the chords were scattered -- `F1` and `Esc` were read in the window, `Alt+S` was
//! read inside the voucher form, and the help window was a hand-written list of five lines that
//! promised what the code had to remember to implement. That is a list that drifts: the map on
//! screen and the map in the code were two different things that happened to agree.
//!
//! Here they are one thing. [`MAP`] is the table: the chord as it is written, the key it is read
//! from, what it does. [`action`] answers from that table, the window asks it what a press
//! meant, and the help window draws [`MAP`] itself -- so a chord that is on screen is a chord
//! that is wired, and the test in this file holds the two together.
//!
//! Two chords are deliberately *not* this window's: `Tab`/`Shift+Tab`, which egui uses to walk
//! the fields of whatever form has the keyboard, and `Ctrl+1..9`, one line standing for nine
//! chords. Both are named on the map and both are looked up beside it, because a shop that
//! presses `Ctrl+4` should get the fourth screen and not nothing.

use crate::gui::Screen;
use crate::i18n::{Key, Lang};
use eframe::egui;

/// The nine screens that answer to `Ctrl+1` .. `Ctrl+9`, in the order the digits count.
///
/// They were chosen when the digits were first wired and they are kept as they are: a keyboard
/// habit is worth more than a tidier order. Every other screen is behind `Ctrl+K`.
pub(crate) const DIGITS: [Screen; 9] = [
    Screen::Dashboard,
    Screen::Books,
    Screen::Vouchers,
    Screen::Reports,
    Screen::Safety,
    Screen::Settings,
    Screen::Bank,
    Screen::Returns,
    Screen::Documents,
];

/// The modifiers a chord is read with.
///
/// Shift is not here on purpose: `Shift+Tab` belongs to egui's own field walking, and a capital
/// letter in a field is a letter, not a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Mods {
    pub ctrl: bool,
    pub alt: bool,
}

impl Mods {
    pub(crate) fn new(ctrl: bool, alt: bool) -> Self {
        Self { ctrl, alt }
    }

    /// The modifiers as the keyboard reports them. `command` is what a Mac calls Ctrl.
    pub(crate) fn of(command_or_ctrl: bool, alt: bool) -> Self {
        Self::new(command_or_ctrl, alt)
    }
}

/// What a chord does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Show or hide the key map.
    ToggleHelp,
    /// Close what is open: the key map, the list of screens.
    Close,
    /// Open the list of every screen, with a box to narrow it in.
    OpenGoTo,
    /// Go straight to a screen: `Ctrl+1` .. `Ctrl+9`.
    Screen(Screen),
    /// Start a voucher.
    NewVoucher,
    /// Post what is in the form.
    Post,
    /// Make the window's type bigger, smaller, or the size it was written for.
    ///
    /// The figures this app draws are laid out for one size, so this is a *whole window*
    /// change, not a per-screen one: egui scales the layout with the type, which is what a
    /// shop that cannot read 11-point monospace needs, and what a shop with a 27-inch counter
    /// screen needs in the other direction.
    Zoom(Zoom),
    /// Fill the screen the window is on, or put it back where it was.
    ///
    /// Windows' own `Win+Shift+Left/Right` moves a window between monitors, and it does not
    /// always land: a window whose size was set for one monitor can sit half on the seam and
    /// refuse to cross. One chord that maximises on whatever screen the window's top-left
    /// corner is on gets it unstuck and is right for a shop counter either way.
    FillScreen,
}

/// Which way a zoom chord moves the type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Zoom {
    /// `Ctrl +`: bigger.
    In,
    /// `Ctrl -`: smaller.
    Out,
    /// `Ctrl 0`: back to the size the window was laid out for, which is the chord every other
    /// program uses for "undo the zoom".
    Reset,
}

/// One line of the map: the chord, the key it is read from, what it does, and its own words.
///
/// `action` is `None` for the three lines this table names without answering: the digits (one
/// line for nine chords, looked up in [`digit_screen`]), `Tab` (egui walks the fields itself),
/// and `F12` (the reports screen reads it, because the column chooser belongs to the table that
/// is on screen). They are on the map because a shop should be able to see them, and they are
/// not wired here because this is not where they are decided.
pub(crate) struct Line {
    /// How the chord is written on screen: `Ctrl+K`. A chord is not a sentence -- it is the
    /// same in both languages -- but it lives in the same tables as everything else the
    /// window says, so the help window has one place to read from.
    pub keys: Key,
    /// The modifiers it needs.
    pub(crate) mods: Mods,
    /// The key it is read from. For a line that stands for a family (`Ctrl+1 .. 9`) this is the
    /// first of them.
    pub key: egui::Key,
    /// What it does. `None` for the two lines egui answers itself -- see the module notes.
    pub action: Option<Action>,
    /// The words the map says it does, in the shop's language.
    pub what: Key,
}

/// The whole map, in the order it is read on screen: help first, then going places, then the
/// two things a shop does all day.
pub(crate) const MAP: [Line; 12] = [
    Line {
        keys: Key::KeysF1,
        mods: Mods {
            ctrl: false,
            alt: false,
        },
        key: egui::Key::F1,
        action: Some(Action::ToggleHelp),
        what: Key::ShortcutHelp,
    },
    Line {
        keys: Key::KeysEsc,
        mods: Mods {
            ctrl: false,
            alt: false,
        },
        key: egui::Key::Escape,
        action: Some(Action::Close),
        what: Key::ShortcutClose,
    },
    Line {
        keys: Key::KeysCtrlK,
        mods: Mods {
            ctrl: true,
            alt: false,
        },
        key: egui::Key::K,
        action: Some(Action::OpenGoTo),
        what: Key::ShortcutGoTo,
    },
    Line {
        keys: Key::KeysCtrlDigits,
        mods: Mods {
            ctrl: true,
            alt: false,
        },
        key: egui::Key::Num1,
        // One line, nine chords: `digit_screen` below answers for the rest.
        action: None,
        what: Key::ShortcutScreens,
    },
    Line {
        keys: Key::KeysCtrlN,
        mods: Mods {
            ctrl: true,
            alt: false,
        },
        key: egui::Key::N,
        action: Some(Action::NewVoucher),
        what: Key::ShortcutNew,
    },
    Line {
        keys: Key::KeysAltS,
        mods: Mods {
            ctrl: false,
            alt: true,
        },
        key: egui::Key::S,
        action: Some(Action::Post),
        what: Key::ShortcutPost,
    },
    Line {
        keys: Key::KeysF11,
        mods: Mods {
            ctrl: false,
            alt: false,
        },
        key: egui::Key::F11,
        action: Some(Action::FillScreen),
        what: Key::ShortcutFillScreen,
    },
    Line {
        keys: Key::KeysCtrlPlus,
        mods: Mods {
            ctrl: true,
            alt: false,
        },
        key: egui::Key::Equals,
        action: Some(Action::Zoom(Zoom::In)),
        what: Key::ShortcutZoomIn,
    },
    Line {
        keys: Key::KeysCtrlMinus,
        mods: Mods {
            ctrl: true,
            alt: false,
        },
        key: egui::Key::Minus,
        action: Some(Action::Zoom(Zoom::Out)),
        what: Key::ShortcutZoomOut,
    },
    Line {
        keys: Key::KeysCtrlZero,
        mods: Mods {
            ctrl: true,
            alt: false,
        },
        key: egui::Key::Num0,
        action: Some(Action::Zoom(Zoom::Reset)),
        what: Key::ShortcutZoomReset,
    },
    Line {
        keys: Key::KeysF12,
        mods: Mods {
            ctrl: false,
            alt: false,
        },
        key: egui::Key::F12,
        // The reports screen reads this one: the column chooser is the table's, not the
        // window's.
        action: None,
        what: Key::ActionConfigure,
    },
    Line {
        keys: Key::KeysTab,
        mods: Mods {
            ctrl: false,
            alt: false,
        },
        key: egui::Key::Tab,
        // egui walks the fields itself; the map says so without claiming the chord.
        action: None,
        what: Key::ShortcutTab,
    },
];

/// Every key the map is read from: what the window listens for.
///
/// A key that is not here is a key the window never hears, which is why the test in this file
/// checks that every line of [`MAP`] is in it.
pub(crate) const PROBED: [egui::Key; 21] = [
    egui::Key::F1,
    egui::Key::Escape,
    egui::Key::K,
    egui::Key::N,
    egui::Key::S,
    egui::Key::F11,
    egui::Key::F12,
    egui::Key::Tab,
    egui::Key::Num1,
    egui::Key::Num2,
    egui::Key::Num3,
    egui::Key::Num4,
    egui::Key::Num5,
    egui::Key::Num6,
    egui::Key::Num7,
    egui::Key::Num8,
    egui::Key::Num9,
    // The three zoom chords (m104), and the keypad's own `+` beside them: on the keyboard every
    // Windows machine has, `+` is Shift and `=`, so `Ctrl +` arrives as `Equals`, and the one
    // key that really is a plus is the numeric keypad's.
    egui::Key::Equals,
    egui::Key::Plus,
    egui::Key::Minus,
    egui::Key::Num0,
];

/// What a chord does, or `None` when the window has no use for it.
///
/// This is the only place a chord is decided: the window asks here, and the voucher form asks
/// here, so `Alt+S` means the same thing wherever it is pressed.
pub(crate) fn action(mods: Mods, key: egui::Key) -> Option<Action> {
    for line in MAP.iter() {
        if line.mods == mods && line.key == key {
            // A line that names a family, or a chord egui answers itself, says nothing here:
            // the digits are looked up below, and Tab belongs to the form.
            if let Some(action) = line.action {
                return Some(action);
            }
        }
    }
    // The keypad's own `+` is the same chord as the `+` above the letters, which the map names
    // on the key every keyboard has (m104). One line on the help window, two keys that answer
    // to it.
    if key == egui::Key::Plus && mods.ctrl && !mods.alt {
        return Some(Action::Zoom(Zoom::In));
    }
    if mods.ctrl && !mods.alt {
        return digit_screen(key).map(Action::Screen);
    }
    None
}

/// The screen a digit opens: `Ctrl+1` is the first of [`DIGITS`], and zero is nobody.
pub(crate) fn digit_screen(key: egui::Key) -> Option<Screen> {
    let index = match key {
        egui::Key::Num1 => 0,
        egui::Key::Num2 => 1,
        egui::Key::Num3 => 2,
        egui::Key::Num4 => 3,
        egui::Key::Num5 => 4,
        egui::Key::Num6 => 5,
        egui::Key::Num7 => 6,
        egui::Key::Num8 => 7,
        egui::Key::Num9 => 8,
        _ => return None,
    };
    DIGITS.get(index).copied()
}

/// Was `Alt+S` -- or whatever the map binds posting to -- pressed in this frame?
///
/// The form asks this instead of testing for `S` itself, so the chord lives in the table.
pub(crate) fn posts(mods: Mods, key: egui::Key) -> bool {
    action(mods, key) == Some(Action::Post)
}

/// The screen a key on the palette stands for, in the shop's language.
pub(crate) fn screen_key(screen: Screen) -> Key {
    match screen {
        Screen::Dashboard => Key::NavDashboard,
        Screen::Books => Key::ReportTrialBalance,
        Screen::Chart => Key::NavChart,
        Screen::Entry => Key::NavEntry,
        Screen::Vouchers => Key::NavVouchers,
        Screen::Reports => Key::NavReports,
        Screen::Returns => Key::NavReturns,
        Screen::Bank => Key::NavBank,
        Screen::Safety => Key::NavSafety,
        Screen::Exchange => Key::NavExchange,
        Screen::Clarify => Key::NavClarify,
        Screen::Exceptions => Key::HeadingExceptions,
        Screen::EditLog => Key::NavEditLog,
        Screen::Settings => Key::NavSettings,
        Screen::Masters => Key::HeadingMasters,
        Screen::Items => Key::NavItems,
        Screen::Count => Key::NavPhysicalCount,
        Screen::PriceList => Key::NavPriceList,
        Screen::Recurring => Key::NavRecurring,
        Screen::Documents => Key::NavDocuments,
        Screen::Shop => Key::NavShop,
    }
}

/// The "go to" list: every screen, narrowed by what has been typed into it.
///
/// The narrowing is a plain case-insensitive `contains` over the name the bar shows, in the
/// language the window is in -- so a Hindi shop types Hindi and a screen with a name in both
/// languages is found in either.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Palette {
    pub query: String,
    /// Which of the matches is chosen. Kept in range by [`Palette::chosen_index`] rather than
    /// by rewriting it on every keystroke, so narrowing the list never loses where you were.
    pub chosen: usize,
}

impl Palette {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Open it fresh: nothing typed, the first screen chosen.
    pub(crate) fn reset(&mut self) {
        self.query.clear();
        self.chosen = 0;
    }

    /// The screens whose name holds what has been typed, in bar order.
    pub(crate) fn filtered(&self, lang: Lang) -> Vec<Screen> {
        let needle = self.query.trim().to_lowercase();
        Screen::ALL
            .into_iter()
            .filter(|screen| {
                needle.is_empty() || lang.t(screen_key(*screen)).to_lowercase().contains(&needle)
            })
            .collect()
    }

    /// Which match is chosen, when there is one.
    pub(crate) fn chosen_index(&self, lang: Lang) -> Option<usize> {
        let count = self.filtered(lang).len();
        if count == 0 {
            None
        } else {
            Some(self.chosen.min(count - 1))
        }
    }

    /// The screen a press on Enter opens.
    pub(crate) fn chosen_screen(&self, lang: Lang) -> Option<Screen> {
        let index = self.chosen_index(lang)?;
        self.filtered(lang).into_iter().nth(index)
    }

    /// Move the choice, wrapping at both ends: down from the last is the first.
    pub(crate) fn move_by(&mut self, delta: isize, lang: Lang) {
        let Some(index) = self.chosen_index(lang) else {
            self.chosen = 0;
            return;
        };
        let count = self.filtered(lang).len() as isize;
        let mut next = index as isize + delta;
        while next < 0 {
            next += count;
        }
        self.chosen = (next % count) as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f11_is_the_chord_that_fills_the_screen() {
        // The way out of a window stuck on the seam between two monitors: one chord, read
        // from the map like every other, that maximises the window on the screen it is on.
        assert_eq!(
            action(Mods::new(false, false), egui::Key::F11),
            Some(Action::FillScreen)
        );
        // And it is not a chord that does something else with a modifier held.
        assert_eq!(action(Mods::new(true, false), egui::Key::F11), None);
    }

    #[test]
    fn every_line_of_the_map_is_a_key_the_window_listens_for() {
        for line in MAP.iter() {
            assert!(
                PROBED.contains(&line.key),
                "the window never hears {:?} ({:?})",
                line.keys,
                line.key
            );
            for lang in Lang::ALL {
                let written = lang.t(line.keys);
                assert!(!written.trim().is_empty(), "{:?} has no chord", line.keys);
                assert_eq!(written.trim(), written, "{:?} has padding", line.keys);
            }
        }
    }

    #[test]
    fn the_map_and_the_reader_are_the_same_table() {
        for line in MAP.iter() {
            if let Some(action) = line.action {
                assert_eq!(
                    crate::keys::action(line.mods, line.key),
                    Some(action),
                    "{:?} is on the map but is read as something else",
                    line.keys
                );
            }
        }
        // And a chord nobody bound is nobody's.
        assert_eq!(action(Mods::new(false, false), egui::Key::Q), None);
        assert_eq!(action(Mods::new(true, false), egui::Key::Q), None);
        assert_eq!(action(Mods::new(false, true), egui::Key::K), None);
    }

    #[test]
    fn alt_s_posts_and_ctrl_n_starts_one() {
        assert!(posts(Mods::new(false, true), egui::Key::S));
        assert_eq!(
            action(Mods::new(true, false), egui::Key::N),
            Some(Action::NewVoucher)
        );
        // The same letters without the modifier are just letters in a field.
        assert!(!posts(Mods::new(false, false), egui::Key::S));
        assert_eq!(action(Mods::new(false, false), egui::Key::N), None);
    }

    #[test]
    fn the_digits_reach_nine_screens_and_no_more() {
        let keys = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
            egui::Key::Num8,
            egui::Key::Num9,
        ];
        let mut seen = Vec::new();
        for (index, key) in keys.iter().enumerate() {
            assert_eq!(
                action(Mods::new(true, false), *key),
                Some(Action::Screen(DIGITS[index])),
                "{key:?} is the {}th digit",
                index + 1
            );
            seen.push(DIGITS[index]);
        }
        assert_eq!(seen.len(), 9);
        // Nine different screens: a digit that opened what another digit opens would be a lie.
        let mut unique = seen.clone();
        unique.sort_by_key(|screen| *screen as u8);
        unique.dedup();
        assert_eq!(unique.len(), 9);
        // A digit with Alt is nobody's chord.
        assert_eq!(action(Mods::new(false, true), egui::Key::Num3), None);
    }

    #[test]
    fn every_screen_has_a_name_in_both_languages() {
        for screen in Screen::ALL {
            for lang in Lang::ALL {
                let name = lang.t(screen_key(screen));
                assert!(!name.trim().is_empty(), "{screen:?} has no name");
                assert_eq!(name.trim(), name, "{screen:?} has padding: {name:?}");
                assert!(
                    !name.contains("  "),
                    "{screen:?} has a double space: {name:?}"
                );
            }
        }
    }

    #[test]
    fn the_palette_lists_every_screen_exactly_once() {
        let palette = Palette::new();
        let listed = palette.filtered(Lang::En);
        assert_eq!(listed.len(), Screen::ALL.len());

        // Every screen is in the list, and none is in it twice: the promises are that a screen
        // can be reached by name, and that one name is one screen.
        let mut discriminants: Vec<u8> = Screen::ALL.iter().map(|screen| *screen as u8).collect();
        discriminants.sort_unstable();
        let expected: Vec<u8> = (0..Screen::ALL.len() as u8).collect();
        assert_eq!(
            discriminants, expected,
            "a screen that is missing from the list cannot be reached"
        );

        for screen in DIGITS {
            assert!(listed.contains(&screen), "{screen:?} is not on the list");
        }
    }

    #[test]
    fn the_palette_narrows_as_a_person_types() {
        let mut palette = Palette::new();
        assert_eq!(
            palette.filtered(Lang::En).len(),
            Screen::ALL.len(),
            "an empty box lists every screen"
        );

        palette.query = "bank".to_string();
        assert_eq!(palette.filtered(Lang::En), vec![Screen::Bank]);

        palette.query = "  BANK ".to_string();
        assert_eq!(
            palette.filtered(Lang::En),
            vec![Screen::Bank],
            "the box is trimmed and case-blind"
        );

        // Hindi finds the Hindi name of the same screen.
        palette.query = "बैंक".to_string();
        assert_eq!(palette.filtered(Lang::Hi), vec![Screen::Bank]);

        palette.query = "no such screen".to_string();
        assert!(palette.filtered(Lang::En).is_empty());
        assert_eq!(palette.chosen_screen(Lang::En), None);
    }

    #[test]
    fn the_choice_wraps_and_never_points_at_nothing() {
        let mut palette = Palette::new();
        assert_eq!(palette.chosen_index(Lang::En), Some(0));
        palette.move_by(-1, Lang::En);
        assert_eq!(
            palette.chosen_index(Lang::En),
            Some(Screen::ALL.len() - 1),
            "up from the first is the last"
        );
        palette.move_by(1, Lang::En);
        assert_eq!(palette.chosen_index(Lang::En), Some(0), "and round again");

        // Narrowing the list keeps the choice inside it.
        palette.query = "bank".to_string();
        palette.chosen = 7;
        assert_eq!(palette.chosen_index(Lang::En), Some(0));
        assert_eq!(palette.chosen_screen(Lang::En), Some(Screen::Bank));

        // An empty list has no choice at all.
        palette.query = "zzz".to_string();
        assert_eq!(palette.chosen_index(Lang::En), None);
        palette.move_by(1, Lang::En);
        assert_eq!(palette.chosen, 0);
    }
}
