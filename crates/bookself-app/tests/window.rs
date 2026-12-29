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
//! A form's fields are asked for by *what they are*, not where they are drawn: the entry
//! screen binds each field to the label beside it (`Response::labelled_by`), and `type_into`
//! walks that relation. That binding is not decoration -- without it a screen reader says
//! "text field" for every field and nothing tells them apart -- so the tests here are also the
//! proof that it is still there.
//!
//! Run them with `cargo test -p bookself-app --features kittest --test window`.

use bookself_app::gui::Books;
use bookself_app::i18n::{Key, Lang};
use bookself_core::chart::GROUP_DEBTORS;
use bookself_core::ledger::{self, NewLedger};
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
///
/// It is opened larger than the harness's default 800x600 so that a form and a wide report
/// have room; the bar is no longer the reason (m96 gave it eight buttons and a menu each), and
/// `the_bar_fits_a_shop_screen_and_every_menu_opens` is what checks the bar fits a shop's
/// 1366-wide screen.
fn window(path: &Path) -> Harness<'static, Books> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(2560.0, 1440.0))
        .build_eframe(|_cc| Books::open(path.to_path_buf(), None));
    harness.run();
    harness
}

/// The same window at the smallest screen a shop buys: 1366x768.
///
/// The wide window above is wide because a *form* has room for it; the bar no longer needs it,
/// which is what `the_bar_fits_a_shop_screen_and_every_menu_opens` is about. Anything drawn
/// past this width cannot be pressed with a mouse, so this is the size the layout is checked
/// at.
fn shop_screen(path: &Path) -> Harness<'static, Books> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1366.0, 768.0))
        .build_eframe(|_cc| Books::open(path.to_path_buf(), None));
    harness.run();
    harness
}

/// What the bar writes on a button that opens a menu: the words, then the arrow.
///
/// The arrow is a character and not a drawing, so the test's button *is* the shop's button --
/// including the one thing that went wrong once: a glyph no bundled font had, which drew as an
/// empty box beside every menu.
///
/// The arrow comes from `bookself_app::nav`, not from a copy, so the test presses the button
/// the bar actually draws.
fn with_arrow(title: &str) -> String {
    format!("{title}{}", bookself_app::nav::ARROW)
}

/// Open the entry form on one voucher kind, the way a shopkeeper does: the pointer rests on
/// the bar's "New voucher" button until its menu opens, then presses the row.
///
/// The menu opens on a rest, not on a click, and a test has no clock of its own -- stepping
/// the harness twice is more than the dwell the button waits for.
fn open_voucher(harness: &mut Harness<'static, Books>, kind: Key) {
    let button = with_arrow(text(Key::NavEntry));
    {
        let found = harness
            .get_all_by_label(&button)
            .next()
            .unwrap_or_else(|| panic!("the bar has no {button:?} button"));
        found.hover();
    }
    harness.run_steps(4);
    harness.get_by_label(text(kind)).click();
    harness.run();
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

/// What the fields on this screen actually carry, for a failure that explains itself.
///
/// The accessors (`role`, `id`, `label`, `value`, `placeholder`, `labelled_by`) live on the
/// raw accessibility node, which is what the *predicate* of `query_all_by` receives -- the
/// item the iterator hands back is `egui_kittest::Node`, which has none of them. So this is a
/// query that matches nothing and keeps notes on the way past.
fn describe(harness: &Harness<'_, Books>) -> String {
    use std::cell::RefCell;
    let names = [
        text(Key::ColumnDate),
        text(Key::FieldFrom),
        text(Key::FieldTo),
        text(Key::ColumnAmount),
        text(Key::FieldNarration),
    ];
    let seen = RefCell::new(Vec::<String>::new());
    let _ = harness
        .query_all_by(|node| {
            let named = node
                .label()
                .is_some_and(|label| names.contains(&label.as_str()));
            let field = matches!(
                node.role(),
                egui::accesskit::Role::TextInput | egui::accesskit::Role::PasswordInput
            );
            if field || named {
                let by: Vec<String> = node
                    .labelled_by()
                    .map(|label| format!("{:?}={:?}", label.id(), label.label()))
                    .collect();
                seen.borrow_mut().push(format!(
                    "{:?} id={:?} label={:?} value={:?} placeholder={:?} labelled_by={by:?}",
                    node.role(),
                    node.id(),
                    node.label(),
                    node.value(),
                    node.placeholder()
                ));
            }
            false
        })
        .count();
    seen.into_inner().join(" | ")
}

/// Type into the field the form labels `name`.
///
/// Asked for by what it *is*, not by the order it is drawn in: the form binds each field to
/// the label beside it, and the field then reaches the tree carrying that name of its own --
/// which is exactly what a screen reader reads out. So this query is also the proof that the
/// binding is still in place: take it out of the form and the field loses its name, and this
/// fails at the name instead of quietly typing into its neighbour.
///
/// A field that already holds something -- the date, filled in from the company -- is replaced
/// rather than appended to, which is why every field is selected first: the same three steps
/// work whether it was empty or not.
fn type_into(harness: &mut Harness<'static, Books>, name: &'static str, typed: &str) {
    {
        let mut found = harness.query_all_by_role_and_label(egui::accesskit::Role::TextInput, name);
        match found.next() {
            Some(field) => field.click(),
            None => panic!(
                "no field on screen labelled {name:?}: {}",
                describe(harness)
            ),
        }
    }
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness.event(egui::Event::Text(typed.to_string()));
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

// ---------------------------------------------------------------------------------------------
// The work of the shop.
// ---------------------------------------------------------------------------------------------

/// A receipt typed into the form is in the books.
///
/// The claim is deliberately made on the file, not on the screen: what a shopkeeper needs is
/// that the money he entered is in his books, and the window saying "posted" is only how he
/// finds out. So this reads `voucher::count` on the same file the window wrote, through a
/// second connection, and checks that the window *also* said so.
///
/// The date is typed rather than left as the form fills it in. The form fills it with today,
/// and a test that depends on today would start failing on the first day of the next financial
/// year -- a test that quietly rots is worse than no test.
#[test]
fn a_receipt_typed_into_the_form_is_in_the_books() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(&dir);
    let conn = books_with_an_owner(&path, "Garvit", "1234");
    let books = company::get_single(&conn).expect("the company");

    // A receipt is money that came from a debtor, so the form's first picker only offers
    // Sundry Debtors -- the ledger has to exist before the form can be filled in at all.
    ledger::create(
        &conn,
        books.id,
        &NewLedger::new("Ram Traders", GROUP_DEBTORS),
    )
    .expect("a debtor to receive from");

    let mut harness = window(&path);
    sign_in(&mut harness, "1234");

    // Receipt is a row under the bar's "New voucher" button: resting the pointer on the button
    // opens the menu, and pressing the row opens the entry screen on that kind -- which is what
    // a shopkeeper does.
    open_voucher(&mut harness, Key::NavReceipt);
    // The preview heading is drawn by the entry screen and by nothing else, so it says the
    // press did open it -- and if it did not, the message says which screen is still showing.
    assert!(
        shown(&harness, text(Key::HeadingPreview)),
        "pressing the Receipt tab must open the entry screen (still on the dashboard: {}; \
         Received from on screen: {}; Narration on screen: {})",
        shown(&harness, text(Key::NavDashboard)),
        shown(&harness, text(Key::FieldFrom)),
        shown(&harness, text(Key::FieldNarration)),
    );

    // Each field by the words the form puts beside it. The narration is left alone: a receipt
    // is understood without one.
    type_into(&mut harness, text(Key::ColumnDate), "2026-04-15");
    type_into(&mut harness, text(Key::FieldFrom), "Ram Traders");
    type_into(&mut harness, text(Key::FieldTo), "Cash");
    type_into(&mut harness, text(Key::ColumnAmount), "5000");

    harness.get_by_label(text(Key::ActionPost)).click();
    harness.run();

    assert!(
        harness
            .query_all_by_label_contains(text(Key::MsgVoucherPosted))
            .next()
            .is_some(),
        "the form must say that it posted, and which voucher it posted"
    );
    assert_eq!(
        voucher::count(&conn, books.id).expect("count the vouchers"),
        1,
        "one receipt, in the file, put there by pressing a button in the window"
    );
}

/// The bar on the smallest screen a shop buys: eight buttons on one row, drawn inside the
/// window, and every row under them reachable.
///
/// 1366x768 is that screen, and it is the width the old bar broke at. It drew 19 screens and 8
/// voucher kinds in one row, so its last buttons -- "Settings", "Orders & challans", the
/// voucher tabs after "Receipt" -- were laid out past the right edge with nothing to scroll
/// them into view. A widget out there still has an accessibility node, so `query_all_by_label`
/// found it while a press landed on nothing, and the failure surfaced somewhere else entirely.
/// That is why this test asks where a button is *drawn*, not only whether it can be found.
#[test]
fn the_bar_fits_a_shop_screen_and_every_menu_opens() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(&dir);
    books_with_an_owner(&path, "Garvit", "1234");
    let mut harness = shop_screen(&path);
    sign_in(&mut harness, "1234");

    /// How wide the screen is, in points.
    const WIDTH: f32 = 1366.0;

    // The four that go somewhere at once, and the four that open a list.
    let plain = [
        text(Key::NavDashboard),
        text(Key::NavReports),
        text(Key::NavReturns),
        text(Key::NavBank),
    ];
    let menus: [(Key, &[Key]); 4] = [
        (
            Key::NavEntry,
            &[
                Key::NavSale,
                Key::NavCreditNote,
                Key::NavPurchase,
                Key::NavDebitNote,
                Key::NavReceipt,
                Key::NavPayment,
                Key::NavContra,
                Key::NavJournal,
            ],
        ),
        (
            Key::NavGroupBooks,
            &[
                Key::ReportTrialBalance,
                Key::NavVouchers,
                Key::NavClarify,
                Key::HeadingExceptions,
                Key::NavEditLog,
            ],
        ),
        (
            Key::NavGroupMasters,
            &[
                Key::HeadingMasters,
                Key::NavChart,
                Key::NavItems,
                Key::NavRecurring,
                Key::NavDocuments,
                Key::NavShop,
            ],
        ),
        (
            Key::NavGroupSetup,
            &[Key::NavSafety, Key::NavExchange, Key::NavSettings],
        ),
    ];

    // Every button is on the bar: inside the window left to right, and in the top band of the
    // screen rather than somewhere down the page.
    let mut bar_bottom: f32 = 0.0;
    for label in plain
        .iter()
        .map(|label| label.to_string())
        .chain(menus.iter().map(|(title, _)| with_arrow(text(*title))))
    {
        let rect = {
            let found = harness
                .get_all_by_label(&label)
                .next()
                .unwrap_or_else(|| panic!("the bar has no {label:?} button"));
            found.rect()
        };
        assert!(
            rect.left() >= 0.0 && rect.right() <= WIDTH,
            "the {label:?} button is drawn outside a 1366-wide window: {rect:?}"
        );
        assert!(
            rect.top() < 120.0,
            "the {label:?} button is not on the bar: {rect:?}"
        );
        bar_bottom = bar_bottom.max(rect.bottom());
    }

    // Each menu opens on a rest, and every row inside it is drawn inside the window too.
    for (title, rows) in menus {
        let button = with_arrow(text(title));
        {
            let found = harness
                .get_all_by_label(&button)
                .next()
                .unwrap_or_else(|| panic!("the bar has no {button:?} button"));
            found.hover();
        }
        harness.run_steps(4);
        for row in rows {
            let name = text(*row);
            let drawn: Vec<egui::Rect> = harness
                .query_all_by_label(name)
                .filter(|node| node.rect().top() > bar_bottom + 1.0)
                .map(|node| node.rect())
                .collect();
            assert!(
                !drawn.is_empty(),
                "{name:?} is not in the menu under {button:?}: the rest did not open it"
            );
            for rect in drawn {
                assert!(
                    rect.right() <= WIDTH,
                    "{name:?} is drawn outside a 1366-wide window: {rect:?}"
                );
            }
        }
    }
}
