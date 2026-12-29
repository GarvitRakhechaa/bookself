//! A month under a date field: the calendar a shop uses to pick a day.
//!
//! The financial year start used to be a box you had to type `2026-04-01` into, in the one shape
//! the engine reads -- and a shopkeeper who typed `1-4-2026` got the engine's refusal and no
//! help. This puts a grid beside the box. The box stays, because typing a date you already know
//! is faster than clicking to it, and because a date is sometimes pasted from a letter.
//!
//! Only the drawing lives here. Which weekday a month starts on, and how many days it has, come
//! from [`bookself_core::dates`] -- the engine already knew both, because it validates every date
//! that goes into the books. A second opinion in the window is how two calendars start to
//! disagree about a February.
//!
//! The grid is Monday-first (how a calendar is read here), fixed at six rows (so the window does
//! not jump as months change height), and it stops walking at [`EARLIEST`] and [`LATEST`] (so a
//! slip of the keyboard cannot leave a shop in the year 9999).

use crate::i18n::{Key, Lang};
use bookself_core::dates;
use eframe::egui;

/// The first and last year the grid will walk to.
///
/// A date typed by hand can be anything the engine accepts; a shop's books do not begin in 0202
/// or in 9999, and a grid that can wander there is a grid you can get lost in.
pub const EARLIEST: i64 = 2000;
pub const LATEST: i64 = 2100;

/// One cell's box, in points. The same for every day so the grid does not move as the month
/// changes -- "30" is wider than "1".
///
/// Two things a cell may not be: `ui.add_space`, which a grid layout refuses (a debug build
/// *panics*, which is how the first version of this shipped), and `SelectableLabel`, which egui
/// has deprecated in favour of `Button::selectable`.
const CELL: [f32; 2] = [26.0, 20.0];

/// The grid's state: whether it is open, which month it is showing, and where it drew.
#[derive(Debug, Default, Clone)]
pub struct Calendar {
    open: bool,
    year: i64,
    month: u32,
    /// The box the grid drew in the last frame. The pointer is allowed to cross from the button
    /// into the grid, so the grid is kept while it is inside either.
    rect: Option<egui::Rect>,
}

/// A date box with the grid beside it: the one shape every date field in the window uses, so a
/// shop learns the pattern once and then knows every date on every screen.
///
/// The grid's state lives in the window's own memory, keyed by `salt` and the place on the
/// screen -- not in the screen that owns the box. That is what lets a filter row with two dates
/// in it have two grids, and it is why a new date field costs one line instead of a field on a
/// struct and a line in its constructor.
///
/// Returns the box's response, marked changed when the grid wrote a day: a screen that reloads on
/// `.changed()` reloads for a picked day exactly as it does for a typed one.
pub fn date_field(
    ui: &mut egui::Ui,
    salt: &'static str,
    lang: Lang,
    value: &mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    let id = egui::Id::new(("calendar", salt)).with(ui.id());
    let mut calendar = ui
        .data(|data| data.get_temp::<Calendar>(id))
        .unwrap_or_default();
    let (mut field, wrote) = ui
        .horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(value)
                    .hint_text(hint)
                    .desired_width(width),
            );
            let wrote = calendar.show(ui, id, lang, value);
            (field, wrote)
        })
        .inner;
    ui.data_mut(|data| data.insert_temp(id, calendar));
    if wrote {
        field.mark_changed();
    }
    field
}

impl Calendar {
    pub fn new() -> Self {
        Self::default()
    }

    /// The button, and the grid under it while it is open.
    ///
    /// Writes the chosen day into `value` as `YYYY-MM-DD`, the one shape the engine reads, and
    /// says whether it wrote one. A box holding something that is not a date is left alone: the
    /// engine owns that refusal and its message, and the grid only replaces what is there once
    /// somebody has picked a day.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        id: egui::Id,
        lang: Lang,
        value: &mut String,
    ) -> bool {
        let typed = parts(value);
        let response = ui.small_button(lang.t(Key::ActionPickDay));
        if response.clicked() {
            self.open = !self.open;
            if self.open {
                // Open on the month the box holds, or on this month when it holds nothing:
                // a shop setting up its books is filing for this year, not for 1970.
                let (year, month) = typed
                    .map(|(year, month, _)| (year, month))
                    .unwrap_or_else(today);
                self.year = year.clamp(EARLIEST, LATEST);
                self.month = month.clamp(1, 12);
                self.rect = None;
            }
        }

        let mut chosen: Option<(i64, u32, u32)> = None;
        if self.open {
            let at = egui::pos2(response.rect.left(), response.rect.bottom() + 2.0);
            let area = egui::Area::new(id.with("grid"))
                .order(egui::Order::Foreground)
                .fixed_pos(at)
                .show(ui.ctx(), |ui| {
                    egui::Frame::menu(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.small_button("<<").clicked() {
                                self.step(-12);
                            }
                            if ui.small_button("<").clicked() {
                                self.step(-1);
                            }
                            ui.label(lang.month_and_year(self.month, self.year));
                            if ui.small_button(">").clicked() {
                                self.step(1);
                            }
                            if ui.small_button(">>").clicked() {
                                self.step(12);
                            }
                        });
                        ui.add_space(4.0);
                        egui::Grid::new(id.with("days"))
                            .num_columns(7)
                            .spacing([2.0, 2.0])
                            .show(ui, |ui| {
                                for day in 0..7 {
                                    ui.weak(lang.weekday_short(day));
                                }
                                ui.end_row();
                                for week in grid(self.year, self.month) {
                                    for cell in week {
                                        match cell {
                                            Some(day) => {
                                                let here = typed.is_some_and(|(y, m, d)| {
                                                    y == self.year && m == self.month && d == day
                                                });
                                                let picked = ui.add_sized(
                                                    CELL,
                                                    egui::Button::selectable(here, day.to_string()),
                                                );
                                                if picked.clicked() {
                                                    chosen = Some((self.year, self.month, day));
                                                }
                                            }
                                            // A blank before the 1st or after the last day:
                                            // an empty box of the same size, so the columns
                                            // line up. Not `add_space`: a grid refuses it, and
                                            // in a debug build it panics rather than warn --
                                            // which is how this shipped broken once.
                                            None => {
                                                ui.add_sized(CELL, egui::Label::new(""));
                                            }
                                        }
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                });
            self.rect = Some(area.response.rect);
        }

        if let Some((year, month, day)) = chosen {
            *value = iso(year, month, day);
            self.open = false;
            self.rect = None;
            return true;
        }

        // The grid stays while the pointer is on its button or inside it, and shuts when it is
        // anywhere else -- or on Escape. With no pointer at all (a keyboard, a harness driving
        // the window) nothing shuts it, because nothing has moved away. Same rule as the bar's
        // menus, deliberately: one window, one way for a thing that hangs off a button to close.
        if self.open {
            let pointer = ui.input(|input| input.pointer.hover_pos());
            let escaped = ui.input(|input| input.key_pressed(egui::Key::Escape));
            let inside = pointer.is_some_and(|at| {
                response.rect.expand(4.0).contains(at)
                    || self.rect.is_some_and(|rect| rect.contains(at))
            });
            if escaped || (pointer.is_some() && !inside) {
                self.open = false;
                self.rect = None;
            }
        }
        false
    }

    /// Move the grid by whole months, stopping at the ends.
    fn step(&mut self, months: i32) {
        let index = self.year * 12 + i64::from(self.month.saturating_sub(1)) + i64::from(months);
        let index = index.clamp(EARLIEST * 12, LATEST * 12 + 11);
        self.year = index.div_euclid(12);
        self.month = (index.rem_euclid(12) + 1) as u32;
    }
}

/// The days of one month as the grid draws them: six rows of seven, Monday first, `None` for the
/// blanks before the 1st and after the last day.
///
/// Six rows always, even for a February that needs four: a grid whose height changes with the
/// month makes the button under it move while a hand is on its way to it.
pub fn grid(year: i64, month: u32) -> [[Option<u32>; 7]; 6] {
    let first = dates::weekday(&iso(year, month, 1)).unwrap_or(0);
    let last = dates::days_in_month(year, month);
    let mut weeks = [[None; 7]; 6];
    for day in 1..=last {
        let cell = first + day - 1;
        let row = (cell / 7) as usize;
        let column = (cell % 7) as usize;
        if row < 6 {
            weeks[row][column] = Some(day);
        }
    }
    weeks
}

/// The year, month and day of an ISO date, if it is one.
fn parts(value: &str) -> Option<(i64, u32, u32)> {
    let iso = dates::validate(value).ok()?;
    let mut fields = iso.split('-');
    let year = fields.next()?.parse().ok()?;
    let month = fields.next()?.parse().ok()?;
    let day = fields.next()?.parse().ok()?;
    Some((year, month, day))
}

/// The month the grid opens on when the box is empty.
fn today() -> (i64, u32) {
    parts(&dates::today())
        .map(|(year, month, _)| (year, month))
        .unwrap_or((EARLIEST, 4))
}

/// `YYYY-MM-DD`, zero padded: the one shape the engine reads.
fn iso(year: i64, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every day of the month is on the grid once, and the blanks are only at the ends.
    #[test]
    fn the_grid_holds_every_day_of_the_month_once() {
        for (year, month) in [(2026, 1), (2026, 2), (2026, 4), (2028, 2), (2100, 12)] {
            let weeks = grid(year, month);
            let days: Vec<u32> = weeks.iter().flatten().flatten().copied().collect();
            let last = dates::days_in_month(year, month);
            assert_eq!(days, (1..=last).collect::<Vec<u32>>(), "{year}-{month:02}");
        }
    }

    /// The 1st sits under the weekday it actually fell on, and the week starts on Monday.
    #[test]
    fn the_first_of_the_month_sits_under_its_own_weekday() {
        // 1 April 2026 is a Wednesday, so it is the third cell: Monday, Tuesday, Wednesday.
        assert_eq!(
            grid(2026, 4)[0],
            [None, None, Some(1), Some(2), Some(3), Some(4), Some(5)]
        );
        // 1 February 2026 is a Sunday, the last cell of the first week.
        assert_eq!(grid(2026, 2)[0][6], Some(1));
        // 1 October 2026 is a Thursday: the first cell is Monday, so two blanks.
        assert_eq!(grid(2026, 10)[0][..3], [None, None, None]);
        assert_eq!(grid(2026, 10)[0][3], Some(1));
    }

    /// A February that has a 29th offers it, and one that does not, does not.
    #[test]
    fn a_leap_february_offers_the_twenty_ninth_and_the_next_year_does_not() {
        let leap: Vec<u32> = grid(2028, 2).iter().flatten().flatten().copied().collect();
        assert!(leap.contains(&29), "2028 has a 29 February");
        let plain: Vec<u32> = grid(2026, 2).iter().flatten().flatten().copied().collect();
        assert!(!plain.contains(&29), "2026 does not");
    }

    /// The grid is six rows whatever the month, so nothing under it moves.
    #[test]
    fn every_month_is_six_rows() {
        for month in 1..=12 {
            assert_eq!(grid(2026, month).len(), 6);
        }
    }

    /// Stepping a month at a time walks the year in both directions.
    #[test]
    fn stepping_a_month_at_a_time_walks_the_year() {
        let mut calendar = Calendar::new();
        calendar.year = 2026;
        calendar.month = 12;
        calendar.step(1);
        assert_eq!((calendar.year, calendar.month), (2027, 1));
        calendar.step(-1);
        assert_eq!((calendar.year, calendar.month), (2026, 12));
        calendar.step(12);
        assert_eq!((calendar.year, calendar.month), (2027, 12));
    }

    /// The walk stops at the ends instead of leaving the calendar a shop can read.
    #[test]
    fn stepping_stops_at_the_ends() {
        let mut calendar = Calendar::new();
        calendar.year = EARLIEST;
        calendar.month = 1;
        calendar.step(-1);
        assert_eq!((calendar.year, calendar.month), (EARLIEST, 1));
        calendar.year = LATEST;
        calendar.month = 12;
        calendar.step(1);
        assert_eq!((calendar.year, calendar.month), (LATEST, 12));
    }

    /// A day picked is written zero padded, which is the shape the engine and the reports read.
    #[test]
    fn a_picked_day_is_written_the_way_the_engine_reads_it() {
        assert_eq!(iso(2026, 4, 1), "2026-04-01");
        assert_eq!(iso(2026, 12, 9), "2026-12-09");
        assert_eq!(dates::validate(&iso(2028, 2, 29)).unwrap(), "2028-02-29");
    }

    /// A box that does not hold a date is not one -- and is not thrown away either.
    #[test]
    fn a_box_that_is_not_a_date_is_not_one() {
        assert_eq!(parts("2026-04-01"), Some((2026, 4, 1)));
        assert_eq!(parts(" 2026-04-01 "), Some((2026, 4, 1)));
        assert_eq!(parts("1-4-2026"), None);
        assert_eq!(parts("2026-02-30"), None);
        assert_eq!(parts(""), None);
    }
}

/// The window, driven by a test: a day pressed in the grid is the day in the box.
#[cfg(all(test, feature = "kittest"))]
mod window_tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    struct Picker {
        calendar: Calendar,
        value: String,
    }

    #[test]
    fn a_day_pressed_in_the_grid_is_the_day_in_the_box() {
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut Picker| {
                state
                    .calendar
                    .show(ui, egui::Id::new("test-picker"), Lang::En, &mut state.value);
            },
            Picker {
                calendar: Calendar::new(),
                value: "2026-04-01".to_string(),
            },
        );
        harness.run();
        harness.get_by_label(Lang::En.t(Key::ActionPickDay)).click();
        harness.run();
        // It opens on the month the box already holds, so the heading is that month.
        assert!(
            harness
                .query_all_by_label(&Lang::En.month_and_year(4, 2026))
                .next()
                .is_some(),
            "the grid must open on the month the box holds"
        );
        harness.get_by_label("15").click();
        harness.run();
        assert_eq!(
            harness.state().value,
            "2026-04-15",
            "pressing a day writes it into the box, zero padded"
        );
    }
}

/// A date field, driven by a test: the box says it changed when the grid wrote a day.
#[cfg(all(test, feature = "kittest"))]
mod field_tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    struct Filter {
        value: String,
        reloaded: bool,
    }

    #[test]
    fn a_day_picked_marks_the_box_changed_so_the_screen_reloads() {
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut Filter| {
                let response = date_field(
                    ui,
                    "test-filter",
                    Lang::En,
                    &mut state.value,
                    "2026-04-01",
                    100.0,
                );
                if response.changed() {
                    state.reloaded = true;
                }
            },
            Filter {
                value: "2026-04-01".to_string(),
                reloaded: false,
            },
        );
        harness.run();
        harness.get_by_label(Lang::En.t(Key::ActionPickDay)).click();
        harness.run();
        harness.get_by_label("20").click();
        harness.run();
        assert_eq!(harness.state().value, "2026-04-20");
        assert!(
            harness.state().reloaded,
            "a picked day has to look like a typed one, or the table never reloads"
        );
    }
}
