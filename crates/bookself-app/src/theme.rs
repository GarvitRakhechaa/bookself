//! Light, dark, or whatever this machine is set to: one setting, kept with the books.
//!
//! A shop reads these books under a tube light at two in the afternoon and under a counter lamp
//! at nine at night, and the window that is comfortable in one is a glare in the other. So there
//! are three answers and not two: **light**, **dark**, and **follow this PC** -- the last one is
//! the answer that is right on the first morning, and it asks nobody to decide anything.
//!
//! The choice lives in `app_meta` beside the language and the window size, so it travels with
//! the books file rather than with the machine. Nothing here draws: this is a choice, the word
//! for it, and what that choice means for the window -- which is the part that can be wrong, and
//! therefore the part with tests.

use crate::i18n::Key;

/// What the shop wants the window to look like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    /// Follow this machine's own light/dark setting.
    #[default]
    System,
    /// Dark text on a light background.
    Light,
    /// Light text on a dark background.
    Dark,
}

impl Theme {
    /// The three answers, in the order the Settings screen offers them: the one that asks
    /// nothing of anybody first, then the two a shop may have already decided on.
    pub const ALL: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];

    /// What is written in `app_meta`.
    pub fn code(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    /// Read a stored choice. A value this build does not know is not a choice at all: the caller
    /// keeps the default instead of being handed an error for a preference.
    pub fn from_code(text: &str) -> Option<Self> {
        let text = text.trim();
        Theme::ALL
            .into_iter()
            .find(|theme| theme.code().eq_ignore_ascii_case(text))
    }

    /// The name to draw for this choice, in the shop's language.
    pub fn label(self) -> Key {
        match self {
            Theme::System => Key::ThemeSystem,
            Theme::Light => Key::ThemeLight,
            Theme::Dark => Key::ThemeDark,
        }
    }

    /// Is the window to be dark? `None` means "ask the machine".
    pub fn dark(self) -> Option<bool> {
        match self {
            Theme::System => None,
            Theme::Light => Some(false),
            Theme::Dark => Some(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    #[test]
    fn a_choice_survives_the_file_and_a_stranger_is_no_choice() {
        for theme in Theme::ALL {
            assert_eq!(Theme::from_code(theme.code()), Some(theme));
        }
        // What a person or a hex editor may leave behind: spaces and capitals are the same
        // answer, anything else is no answer and the window keeps what it had.
        assert_eq!(Theme::from_code("  DARK\n"), Some(Theme::Dark));
        assert_eq!(Theme::from_code("System"), Some(Theme::System));
        assert_eq!(Theme::from_code("darkk"), None);
        assert_eq!(Theme::from_code(""), None);
        // Two choices may not share a code, or one of them can never be read back.
        let mut codes: Vec<&str> = Theme::ALL.iter().map(|theme| theme.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), Theme::ALL.len());
    }

    #[test]
    fn the_default_asks_the_machine_instead_of_deciding_for_it() {
        // A fresh install has no opinion, which is the only defensible default: the shop's
        // machine already knows whether it is light or dark.
        assert_eq!(Theme::default(), Theme::System);
        assert_eq!(Theme::System.dark(), None);
        assert_eq!(Theme::Light.dark(), Some(false));
        assert_eq!(Theme::Dark.dark(), Some(true));
    }

    #[test]
    fn every_choice_has_a_name_in_both_languages() {
        for theme in Theme::ALL {
            for lang in Lang::ALL {
                let written = lang.t(theme.label());
                assert!(!written.trim().is_empty(), "{theme:?} has no name");
                assert_eq!(written.trim(), written, "{theme:?} has padding");
                assert!(!written.contains("  "), "{theme:?} has a double space");
            }
        }
    }
}
