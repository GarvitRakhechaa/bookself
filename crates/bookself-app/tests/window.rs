//! The window, driven by a test.
//!
//! `egui_kittest` runs the same `eframe::App` the shop runs -- [`Books`] -- against a
//! headless egui context: no screen, no GPU, no window manager, so this runs on a runner.
//! Widgets are found through the accessibility tree, clicked, typed into, and the chords the
//! key map promises are pressed for real. Every label comes out of [`Key`], never a copy of
//! the English string, so a renamed button fails here instead of drifting quietly.
//!
//! What this buys: the checks that used to need a human, a mouse and a free screen -- "the
//! window stays shut until somebody says who they are", "a wrong PIN does not open it" -- are
//! now part of `cargo test`, on all three platforms, in the same gate as the engine.
//!
//! What is deliberately not here:
//!
//! * **Image snapshots.** `harness.snapshot` needs the `wgpu` feature and a reference image
//!   per platform, and the pixels an Ubuntu runner draws are not the pixels a Mac draws.
//!   That is a decision (and a `kittest.toml` threshold), not an oversight.
//! * **The Hindi switch.** The window refuses Hindi when it borrowed no Devanagari font
//!   (`MsgLanguageNeedsFont`), so testing it here would test the machine, not the app.
//!
//! The next test, and why it is last:
//!
//! a receipt typed into the form is in the books (`voucher::count` on the same file). It waits
//! because the form's fields are `text_edit_singleline` with their label beside them in a grid:
//! they carry no accessibility name of their own, so a test has to reach them by draw order.
//! Naming them is a small window change in its own right, worth doing *before* this test rather
//! than after it.
//!
//! Run them with `cargo test -p bookself-app --features kittest --test window`.

use bookself_app::gui::Books;
use bookself_app::i18n::{Key, Lang};
use bookself_core::users::{self, Role};
use bookself_core::voucher::{self, JournalInput};
use bookself_core::{company, db, CompanyOptions};
use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use rusqlite::Connection;
use std::path::Path;

/// The window speaks English here: a test that reads labels should read them from the same
/// table the window reads them from.
const LANG: Lang = Lang::En;

fn text(key: Key) -> &'static str {
    LANG.t(key)
}

/// Every test's books file. The file the window writes and the file the assertions read are
/// the same one, which is the point: no fixture pasted into an assertion.
fn path_in(dir: &tempfile::TempDir) -> std::path::PathBuf {
    dir.path().join("books.db")
}

/// A books file with one owner and one company in it, written by the engine.
///
/// The company matters: the nav bar is not drawn until there is one to draw it for, so a test
/// that presses a key on the dashboard needs a company the way a real shop does.
fn books_with_an_owner(path: &Path, name: &str, pin: &str) -> Connection {
    let conn = db::init(path).expect("books file");
    users::create(&conn, name, Role::Owner, pin).expect("the first owner");
    company::create(
        &conn,
        "Test Traders",
        &CompanyOptions {
            fiscal_year_start: Some("2026-04-01".to_string()),
            gstin: Some("08ABCDE1234F1Z5".to_string()),
            state_code: Some("08".to_string()),
        },
    )
    .expect("a company");
    conn
}

/// The window on that file, its first frame drawn.
fn window(path: &Path) -> Harness<'static, Books> {
    let mut harness = Harness::new_eframe(|_cc| Books::open(path.to_path_buf(), None));
    harness.run();
    harness
}

/// Is anything on screen carrying this label?
///
/// A question, not `get_by_label`, because half of what these tests prove is that something is
/// **not** there -- and `query_by_label`, which is what "not there" needs, panics the moment a
/// word appears twice. "Dashboard" legitimately appears twice once the window is open: the
/// button on the nav bar and the heading of the screen it opens. Asking `query_all` and taking
/// the first answers "is it anywhere", which is the question these assertions are actually
/// asking.
fn shown(harness: &Harness<'_, Books>, label: &str) -> bool {
    harness.query_all_by_label(label).next().is_some()
}

/// Is anything on screen carrying this *value*?
///
/// The line under the toolbar on a report names the place in words a picker shows as a
/// `ComboBox`, and a combo carries its chosen words as a value rather than a label -- so
/// "which report am I looking at" is a question about values.
fn shown_as(harness: &Harness<'_, Books>, value: &str) -> bool {
    harness.query_all_by_value(value).next().is_some()
}

/// Open a screen by typing its name into the list of screens: Ctrl+K, the name, Enter.
///
/// The name comes from [`Key`], never a copy of the English string.
fn open_by_name(harness: &mut Harness<'static, Books>, name: &str) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    harness.run();
    // The screen behind the list has no text field of its own, so the box the list draws is
    // the only one in the tree -- asked for by role and taken as the first, so a screen that
    // grows a field later breaks nothing here.
    {
        let field = harness
            .get_all_by_role(egui::accesskit::Role::TextInput)
            .next()
            .expect("the list's box");
        field.click();
    }
    harness.run();
    harness.event(egui::Event::Text(name.to_string()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
}

/// Pick a person on the login screen and sign in as them.
///
/// The name is a `ComboBox`: it carries the chosen name as its **value** and not as its label,
/// and the list of people is only in the tree once the box is open. So the box is opened, the
/// person is pressed, and then the PIN is typed -- in that order, because choosing a person
/// clears the field.
fn sign_in_as(harness: &mut Harness<'static, Books>, name: Option<&str>, pin: &str) {
    if let Some(name) = name {
        harness.get_by_role(egui::accesskit::Role::ComboBox).click();
        harness.run();
        {
            let person = harness
                .query_all_by_label(name)
                .next()
                .expect("the person on the login list");
            person.click();
        }
        harness.run();
    }
    {
        let field = harness
            .get_all_by_role(egui::accesskit::Role::PasswordInput)
            .next()
            .expect("the PIN field on the login screen");
        field.click();
    }
    harness.run();
    harness.event(egui::Event::Text(pin.to_string()));
    harness.run();
    harness.get_by_label(text(Key::LoginSignIn)).click();
    harness.run();
}

/// Type the PIN into the one field on the login screen and press the button.
///
/// The field's role is `PasswordInput`, not `TextInput`: egui tells the accessibility tree
/// that a masked field is a password. That is the kind of thing a test finds out on its first
/// run and a person never notices -- and the whole reason the tree is worth asserting on.
fn sign_in(harness: &mut Harness<'static, Books>, pin: &str) {
    sign_in_as(harness, None, pin);
}

#[test]
fn a_file_with_nobody_in_it_asks_who_is_posting_and_keeps_the_window_shut() {
    let dir = tempfile::tempdir().expect("temp dir");
    let harness = window(&path_in(&dir));

    assert!(
        shown(&harness, text(Key::LoginHeading)),
        "the file must ask who is posting"
    );
    assert!(
        shown(&harness, text(Key::LoginFirstOwner)),
        "a file with no people in it must offer the first owner"
    );
    assert!(
        !shown(&harness, text(Key::NavDashboard)),
        "the window must not be open before somebody signs in"
    );
}

#[test]
fn the_wrong_pin_does_not_open_the_window() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(&dir);
    let conn = books_with_an_owner(&path, "Garvit", "1234");

    let mut harness = window(&path);
    sign_in(&mut harness, "9999");

    assert!(
        !shown(&harness, text(Key::NavDashboard)),
        "a wrong PIN must leave the window shut"
    );
    assert!(
        users::current_name(&conn).expect("app_meta").is_empty(),
        "and must sign nobody in on the file either"
    );
}

#[test]
fn the_right_pin_opens_the_window_and_the_file_says_who_it_was() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(&dir);
    let conn = books_with_an_owner(&path, "Garvit", "1234");

    let mut harness = window(&path);
    sign_in(&mut harness, "1234");

    assert!(
        shown(&harness, text(Key::NavDashboard)),
        "the right PIN opens the window"
    );
    assert_eq!(
        users::current_name(&conn).expect("app_meta"),
        "Garvit",
        "and the name is in the file, where the edit log reads it"
    );
}

#[test]
fn f1_shows_the_key_map_and_escape_closes_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(&dir);
    books_with_an_owner(&path, "Garvit", "1234");
    let mut harness = window(&path);
    sign_in(&mut harness, "1234");

    harness.key_press(egui::Key::F1);
    harness.run();
    assert!(
        shown(&harness, text(Key::HeadingShortcuts)),
        "F1 must show the key map"
    );

    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(
        !shown(&harness, text(Key::HeadingShortcuts)),
        "Esc must close it again"
    );
}

#[test]
fn the_go_to_list_opens_from_the_keyboard_and_says_when_it_knows_no_name() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(&dir);
    books_with_an_owner(&path, "Garvit", "1234");
    let mut harness = window(&path);
    sign_in(&mut harness, "1234");

    // `COMMAND` is Ctrl on Windows and Linux and Cmd on macOS, which is the chord the map
    // names as Ctrl+K -- so this test means the same thing on all three.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    harness.run();
    assert!(
        shown(&harness, text(Key::HeadingGoTo)),
        "Ctrl+K must open the list of screens"
    );

    // The dashboard behind the list has no text field of its own, so the one the list draws
    // is the only one in the tree -- but it is asked for by role and taken as the first,
    // rather than by `get_by_role`, so a screen that grows a field later breaks nothing here.
    {
        let field = harness
            .get_all_by_role(egui::accesskit::Role::TextInput)
            .next()
            .expect("the go-to list's box");
        field.click();
    }
    harness.run();
    harness.event(egui::Event::Text("zzzz".to_string()));
    harness.run();
    assert!(
        shown(&harness, text(Key::MsgGoToNothing)),
        "a name no screen has must be answered, not ignored"
    );

    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(
        !shown(&harness, text(Key::HeadingGoTo)),
        "Esc must close the list"
    );
}

// ---------------------------------------------------------------------------------------------
// Who is offered what.
// ---------------------------------------------------------------------------------------------

/// The one role-gated *button* in the window is the way into People: everything else that a
/// role cannot do -- delete, back up, cancel -- is offered and then refused with words, which
/// is the shop's own choice and not an oversight. So this is the small, exact claim the window
/// can make, and the claim worth locking down: the owner is offered People, an operator is not.
#[test]
fn an_operator_is_not_offered_the_button_only_an_owner_may_press() {
    let dir = tempfile::tempdir().expect("a temp folder");
    let path = path_in(&dir);
    let conn = books_with_an_owner(&path, "Garvit", "1234");
    users::create(&conn, "Op", Role::Operator, "4321").expect("a second pair of hands");

    let mut harness = window(&path);
    sign_in_as(&mut harness, Some("Op"), "4321");

    assert!(
        shown(&harness, text(Key::NavDashboard)),
        "an operator may still use the window -- refusing People is not refusing the shop"
    );
    assert!(
        !shown(&harness, text(Key::ActionPeople)),
        "the way into People must not be offered to somebody who may not use it"
    );
}

/// The other half of the same claim. Without this the test above would pass just as happily
/// if the button had been dropped from the window altogether.
#[test]
fn the_owner_is_offered_the_button_only_an_owner_may_press() {
    let dir = tempfile::tempdir().expect("a temp folder");
    let path = path_in(&dir);
    books_with_an_owner(&path, "Garvit", "1234");

    let mut harness = window(&path);
    sign_in_as(&mut harness, None, "1234");

    assert!(
        shown(&harness, text(Key::ActionPeople)),
        "the owner must be offered the way into People"
    );
}

// ---------------------------------------------------------------------------------------------
// What the file remembers.
// ---------------------------------------------------------------------------------------------

/// The log names who wrote the line.
///
/// Nobody threads the poster down through the engine: `editlog::record` reads the name the
/// sign-in left in the file. So this test signs in through the *window*, writes through the
/// *engine* on the same file, and then asks the window what it makes of that. It also reaches
/// the screen through the list of screens, which is the first time that list is asked for a
/// name it knows rather than one it does not.
#[test]
fn the_edit_log_names_who_posted() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(&dir);
    let conn = books_with_an_owner(&path, "Garvit", "1234");

    let mut harness = window(&path);
    sign_in(&mut harness, "1234");

    // Cash and Capital are among the ledgers every company is opened with, so the engine
    // needs no masters set up by hand to write one journal.
    let books = company::get_single(&conn).expect("the company");
    voucher::journal(
        &conn,
        &books,
        &JournalInput {
            debit: "Cash",
            credit: "Capital",
            amount: 500_000,
            date: Some("2026-04-01"),
            narration: "Opening capital",
            number: None,
        },
    )
    .expect("one journal, written by the engine");

    open_by_name(&mut harness, text(Key::NavEditLog));

    assert!(
        !shown(&harness, text(Key::HeadingGoTo)),
        "Enter on a name the list knows must open the screen and close the list"
    );
    assert!(
        !shown(&harness, text(Key::MsgGoToNothing)),
        "a screen that exists must not be answered with \"no screen by that name\""
    );
    assert!(
        shown(&harness, text(Key::ColumnWho)),
        "the edit log has a Who column; the screen behind the list has none"
    );
    assert!(
        shown(&harness, "Garvit"),
        "the line must carry the name of the person who was signed in when it was written"
    );
}

// ---------------------------------------------------------------------------------------------
// A report is made of doors.
// ---------------------------------------------------------------------------------------------

/// A ledger's name on the trial balance opens its own account, and Back walks back.
///
/// Both halves matter: a report that opens and cannot be left is worse than one that never
/// opened, because the shopkeeper is then stuck in a screen he did not ask for. The press is
/// the *name*, not the figure -- a figure is a number and egui draws it as text, while the name
/// beside it is the thing the window made pressable.
#[test]
fn a_ledger_on_the_trial_balance_opens_its_account_and_back_returns() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(&dir);
    let conn = books_with_an_owner(&path, "Garvit", "1234");
    let mut harness = window(&path);
    sign_in(&mut harness, "1234");

    // One journal is enough for the trial balance to have two ledgers on it, and both are
    // ledgers every company is opened with.
    let books = company::get_single(&conn).expect("the company");
    voucher::journal(
        &conn,
        &books,
        &JournalInput {
            debit: "Cash",
            credit: "Capital",
            amount: 500_000,
            date: Some("2026-04-01"),
            narration: "Opening capital",
            number: None,
        },
    )
    .expect("one journal, written by the engine");

    open_by_name(&mut harness, text(Key::NavReports));
    assert!(
        shown(&harness, text(Key::MsgDrillHint)),
        "the reports screen, and the hint that its rows are doors"
    );
    assert!(
        !shown_as(&harness, text(Key::ReportLedgerStatement)),
        "the reports screen opens on the trial balance, not on a ledger statement"
    );
    assert!(
        !shown(&harness, text(Key::ActionBack)),
        "nothing has been walked through yet, so there is nowhere to go back to"
    );

    {
        let ledger = harness
            .get_all_by_label("Cash")
            .next()
            .expect("Cash on the trial balance");
        ledger.click();
    }
    harness.run();

    assert!(
        shown_as(&harness, text(Key::ReportLedgerStatement)),
        "pressing a ledger's name must open that ledger's own account"
    );
    assert!(
        shown(&harness, text(Key::ActionBack)),
        "the way back must appear once there is somewhere to go back to"
    );

    harness.get_by_label(text(Key::ActionBack)).click();
    harness.run();

    assert!(
        !shown_as(&harness, text(Key::ReportLedgerStatement)),
        "Back must leave the ledger statement behind"
    );
    assert!(
        shown(&harness, text(Key::MsgDrillHint)),
        "and land on the screen the press happened on"
    );
    assert!(
        !shown(&harness, text(Key::ActionBack)),
        "the trail is empty again, so there is no second way back"
    );
}
