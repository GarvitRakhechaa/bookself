//! Bookself app: everything the user actually touches.
//!
//! Three layers live here, and all of them survive the move to a window:
//!
//! * [`i18n`] — every user-facing string, in one table. Nothing in the app types a
//!   label inline, which is what makes a Hindi table a data change later instead of
//!   a hunt through the UI code.
//! * [`preview`] — the reports rendered as plain text, which is enough to use the
//!   books from a terminal today and is the same data the egui report screen will
//!   draw tomorrow (see `docs/beta-scope.md`, M1).
//! * [`books`] — the trial balance rolled up to its groups, and which ledgers count as
//!   cash or bank. Pure functions over engine rows, so a window is not needed to test
//!   them.

/// The returns screen: one month of GSTR-1 and GSTR-3B, written out as files to upload.
#[cfg(feature = "gui")]
pub mod returns;

/// The bank screen: read a statement file, match it against one ledger, read the three
/// lists. It draws, so it lives behind the same feature as the rest of the window -- an
/// ungated `use eframe::egui` here was what broke the plain release build.
#[cfg(feature = "gui")]
pub mod bank;

pub mod books;
/// F12: which columns a table shows, and in what order -- kept with the books.
pub mod columns;
/// Where a pressed figure leads: the reports screen's doors, kept away from egui so the
/// rule can be tested without a window.
pub mod drill;
pub mod fonts;
pub mod i18n;
pub mod preview;
/// Light, dark, or whatever this PC is set to -- one setting, kept with the books. Kept away
/// from egui so the choice and its words can be tested without a window.
pub mod theme;
/// Is there a newer Bookself? One request, one answer, nothing of the shop's in it. Kept away
/// from egui so the version arithmetic and the day's wait can be tested without a window.
pub mod update;

/// The egui window, behind the `gui` feature so the default build stays small and the
/// engine tests never compile egui.
#[cfg(feature = "gui")]
pub mod gui;

/// A month under a date field: the grid a shop picks a day from, instead of typing
/// `2026-04-01` into a box and hoping. The engine still owns the calendar -- see
/// [`bookself_core::dates`].
#[cfg(feature = "gui")]
pub mod calendar;

/// The bar across the top of the window: eight buttons, and the table that says which
/// screens live under which one. `pub` so `tests/window.rs` can read the arrow a menu button
/// draws; everything in it is crate-private, because nothing outside the window draws it.
#[cfg(feature = "gui")]
pub mod nav;

/// The voucher entry form. Draws the numbers `bookself_core` quotes and posts through
/// the engine; it is a view, not a second implementation.
#[cfg(feature = "gui")]
pub mod entry;

/// The voucher list and the cancel box: what is in the books, and how a wrong entry is
/// voided instead of deleted.
#[cfg(feature = "gui")]
pub mod vouchers;

/// The reports screen: pick a report, read it, export it as CSV or JSON.
#[cfg(feature = "gui")]
pub mod reportview;

/// The edit log on screen: what changed, when, and by what. Read-only.
#[cfg(feature = "gui")]
pub mod editlogview;

/// The chart of accounts on screen: the tree of groups, the ledgers under them, and one
/// figure each. A ledger row opens its statement on the reports screen.
#[cfg(feature = "gui")]
pub mod coaview;

/// The exchange hub: masters and vouchers out to a JSON file and back in, with a check before
/// either of them comes in. The folder, the words and the read-before-write rule live here so
/// the masters screen's toolbar and the hub are one implementation, not two.
#[cfg(feature = "gui")]
pub mod exchange;

/// The clarification worksheet: which vouchers have been looked at, and which are still to
/// check. The mark itself lives in the engine (`bookself_core::clarify`); this is the table,
/// the filter and the two buttons.
#[cfg(feature = "gui")]
pub mod clarifyview;

/// The exceptions list: what the doctor found, one row per hole, filtered and openable. The
/// checks live in the engine (`bookself_core::integrity`); this is the reading of them.
#[cfg(feature = "gui")]
pub mod exceptionsview;

/// The key map: one table for every chord the window answers to, and the "go to" list that
/// makes every screen reachable without a mouse. The help window draws the same table, so a
/// chord on screen is a chord that is wired.
///
/// `pub(crate)` throughout: it speaks `Screen`, which is the window's own business, so nothing
/// here is offered past the crate.
#[cfg(feature = "gui")]
pub(crate) mod keys;

/// Backup, restore and "check my books": the safety net behind the books file.
#[cfg(feature = "gui")]
pub mod safety;

/// Where the files live, what version this is, and where the crash logs go.
#[cfg(feature = "gui")]
pub mod settings;

/// The panic hook that leaves a note on disk when the window dies.
#[cfg(feature = "gui")]
pub mod diagnostics;

/// The two documents of F3b -- an order each way, and the delivery challan -- drawn in egui
/// like every other screen, so it waits behind the same gate. It was the one module left
/// outside it, and that is why `cargo test -p bookself-app` with no features could not build
/// the crate at all: the module wanted egui, and the gate was not there to say no.
#[cfg(feature = "gui")]
pub mod documents;

/// The first run: name the company before there are any books to show.
#[cfg(feature = "gui")]
pub mod wizard;

/// Ledger masters: create, edit and delete a ledger with the engine's guard rails.
#[cfg(feature = "gui")]
pub mod masters;

/// The item master and the shelf underneath it: what the shop trades in, and what the
/// stock book says is left of it.
#[cfg(feature = "gui")]
pub mod items;

/// The physical count: what the shelf actually holds against what the books say, posted
/// as one stock journal of the differences. Behind the same `gui` gate as every screen.
#[cfg(feature = "gui")]
pub mod count;

/// The price list: the shelf's cost, the last rates actually charged, and a suggested
/// price read off both, with its sheet and CSV beside the bills.
#[cfg(feature = "gui")]
pub mod pricelist;

/// The recurring vouchers screen: the templates that come round again, and the one button
/// that posts what has come due. Nothing here posts by itself.
#[cfg(feature = "gui")]
pub mod recurring;

/// The shop's own details: the lines that print at the top and the bottom of every bill.
#[cfg(feature = "gui")]
pub mod shop;

/// Printing a bill: write the sheet, then hand it to the shop's own browser.
#[cfg(feature = "gui")]
pub mod print;
