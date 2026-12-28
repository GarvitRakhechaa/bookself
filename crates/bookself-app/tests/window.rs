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
//! The next four tests, in the order they are worth writing, once the accessibility names of
//! the *form* widgets are settled (the entry screen's fields are `text_edit_singleline` with
//! their label beside them in a grid, so they carry no name of their own yet):
//!
//! 1. a receipt typed into the form is in the books (`voucher::count` on the same file)
//! 2. an operator is not offered the owner-only buttons
//! 3. the edit log names who posted
//! 4. a figure on the trial balance is a door, and Back returns
//!
//! Run them with `cargo test -p bookself-app --features kittest --test window`.

use bookself_app::gui::Books;
use bookself_app::i18n::{Key, Lang};
use bookself_core::users::{self, Role};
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

/// Type the PIN into the one field on the login screen and press the button.
///
/// The field's role is `PasswordInput`, not `TextInput`: egui tells the accessibility tree
/// that a masked field is a password. That is the kind of thing a test finds out on its first
/// run and a person never notices -- and the whole reason the tree is worth asserting on.
fn sign_in(harness: &mut Harness<'static, Books>, pin: &str) {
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
