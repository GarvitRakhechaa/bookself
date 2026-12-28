//! The people who use the books: roles, PINs, and the name on every line of the log.
//!
//! What must hold:
//! 1. An owner may do everything; an accountant and an operator may post a voucher and keep
//!    the masters, and nothing that takes something away.
//! 2. A name is one person, and a PIN is four to six digits -- a refused PIN adds nobody.
//! 3. The right PIN signs in, a wrong one does not, and an unknown name answers the same way.
//! 4. The line the log writes carries the name of who was signed in, and a blank when nobody
//!    was. An older line keeps the name it was written with.
//! 5. The last owner standing cannot be demoted or retired.
//! 6. A retired person cannot sign in, and their lines stay in the log.
//! 7. A books file from before the people existed opens, gains them, and does not invent names
//!    for the lines it already holds.

mod common;

use bookself_core::company;
use bookself_core::editlog::{self, Action};
use bookself_core::ledger::{self, NewLedger};
use bookself_core::users::{self, Need, Role, User};
use bookself_core::CompanyOptions;
use bookself_core::{db, BookselfError};
use common::fixture;

/// Every need, so a test can walk the whole table rather than the ones it remembered.
const NEEDS: [Need; 8] = [
    Need::Post,
    Need::Masters,
    Need::Cancel,
    Need::Delete,
    Need::Settings,
    Need::Backup,
    Need::Import,
    Need::Users,
];

/// Add a ledger, which the engine records in the edit log.
fn a_ledger(f: &common::Fixture, name: &str) {
    ledger::create(
        &f.conn,
        f.company.id,
        &NewLedger::new(name, "Direct Expenses"),
    )
    .expect("ledger");
}

#[test]
fn an_owner_may_do_everything_and_nobody_else_may_take_away() {
    for need in NEEDS {
        assert!(Role::Owner.may(need), "the owner may {}", need.as_str());
    }
    for role in [Role::Accountant, Role::Operator] {
        assert!(role.may(Need::Post), "{role:?} keeps the vouchers");
        assert!(role.may(Need::Masters), "{role:?} keeps the masters");
        for need in [
            Need::Cancel,
            Need::Delete,
            Need::Settings,
            Need::Backup,
            Need::Import,
            Need::Users,
        ] {
            assert!(!role.may(need), "{role:?} may not {}", need.as_str());
        }
    }

    // A retired person may do nothing at all, whatever their role says.
    let retired = User {
        id: 1,
        name: "Sita".to_string(),
        role: Role::Owner,
        active: false,
        created_at: String::new(),
    };
    assert!(!retired.may(Need::Post), "a retired owner signs nothing");
    assert!(!retired.may(Need::Users));

    // The roles read back from their own names, and an unknown one is not a guess.
    for role in Role::ALL {
        assert_eq!(Role::parse(role.as_str()), Some(role));
    }
    assert_eq!(Role::parse("manager"), None);
}

#[test]
fn a_person_is_added_with_a_name_a_role_and_a_pin() {
    let f = fixture();
    assert!(users::is_empty(&f.conn).expect("empty"));

    let owner = users::create(&f.conn, "  Sita  ", Role::Owner, "4321").expect("owner");
    assert_eq!(owner.name, "Sita", "the name is trimmed");
    assert_eq!(owner.role, Role::Owner);
    assert!(owner.active);
    assert!(!owner.created_at.is_empty());

    assert!(!users::is_empty(&f.conn).expect("empty"));
    assert_eq!(users::count(&f.conn).expect("count"), 1);
    assert_eq!(users::list(&f.conn).expect("list").len(), 1);
    assert_eq!(users::active(&f.conn).expect("active").len(), 1);

    // The name is the handle, however it is capitalised.
    assert_eq!(
        users::find(&f.conn, "sita").expect("find").expect("her").id,
        owner.id
    );
    assert_eq!(users::get(&f.conn, owner.id).expect("get").name, "Sita");
    assert!(users::find(&f.conn, "Ram").expect("find").is_none());
    assert!(users::get(&f.conn, 999).is_err(), "no such person");
}

#[test]
fn two_people_cannot_share_a_name() {
    let f = fixture();
    users::create(&f.conn, "Sita", Role::Owner, "4321").expect("owner");

    let error = users::create(&f.conn, "sita", Role::Accountant, "1111").expect_err("shared name");
    assert!(error.to_string().contains("already uses"), "{error}");
    assert_eq!(users::count(&f.conn).expect("count"), 1, "nobody was added");

    // And a person needs a name at all.
    assert!(users::create(&f.conn, "   ", Role::Operator, "1111").is_err());
}

#[test]
fn a_pin_is_four_to_six_digits() {
    let f = fixture();
    for bad in ["", "123", "1234567", "abcd", "12a4", "  "] {
        let refused = users::create(&f.conn, "Sita", Role::Owner, bad);
        assert!(refused.is_err(), "{bad:?} is not a PIN");
        assert_eq!(
            users::count(&f.conn).expect("count"),
            0,
            "a refused PIN adds nobody"
        );
    }
    users::create(&f.conn, "Sita", Role::Owner, "1234").expect("four digits");
    users::create(&f.conn, "Ram", Role::Accountant, "123456").expect("six digits");
    assert_eq!(users::count(&f.conn).expect("count"), 2);
}

#[test]
fn the_right_pin_signs_in_and_the_wrong_one_does_not() {
    let f = fixture();
    let sita = users::create(&f.conn, "Sita", Role::Owner, "4321").expect("owner");

    assert_eq!(
        users::verify(&f.conn, "sita", "4321")
            .expect("verify")
            .expect("her")
            .id,
        sita.id
    );
    assert!(users::verify(&f.conn, "Sita", "1234")
        .expect("verify")
        .is_none());
    assert!(
        users::verify(&f.conn, "Ram", "4321")
            .expect("verify")
            .is_none(),
        "an unknown name is not a person with the wrong PIN"
    );
    assert!(
        users::current(&f.conn).expect("current").is_none(),
        "nobody is signed in yet"
    );

    let signed = users::sign_in(&f.conn, "Sita", "4321").expect("sign in");
    assert_eq!(signed.id, sita.id);
    assert_eq!(users::current_name(&f.conn).expect("name"), "Sita");
    assert_eq!(
        users::current(&f.conn).expect("current").expect("her").role,
        Role::Owner
    );

    users::sign_out(&f.conn).expect("sign out");
    assert!(users::current(&f.conn).expect("current").is_none());
    assert_eq!(users::current_name(&f.conn).expect("name"), "");

    let error = users::sign_in(&f.conn, "Sita", "0000").expect_err("wrong PIN");
    assert!(
        matches!(error, BookselfError::Validation(_)),
        "a wrong PIN is a plain refusal: {error}"
    );
}

#[test]
fn the_line_the_log_writes_carries_the_name() {
    let f = fixture();
    users::create(&f.conn, "Sita", Role::Owner, "4321").expect("owner");
    users::sign_in(&f.conn, "Sita", "4321").expect("sign in");

    a_ledger(&f, "Freight");
    let lines = editlog::list(&f.conn, f.company.id, None, None, 0).expect("log");
    let newest = lines.first().expect("a line");
    assert_eq!(newest.user, "Sita", "the log knows who was at the keyboard");
    assert_eq!(newest.action, Action::Created);

    // Nobody signed in: the line says so rather than borrowing the last name.
    users::sign_out(&f.conn).expect("sign out");
    a_ledger(&f, "Cartage");
    let lines = editlog::list(&f.conn, f.company.id, None, None, 0).expect("log");
    assert_eq!(lines[0].label, "Cartage");
    assert_eq!(lines[0].user, "");
    assert_eq!(lines[1].user, "Sita", "the older line keeps its name");
}

#[test]
fn the_last_owner_cannot_be_demoted_or_retired() {
    let f = fixture();
    let sita = users::create(&f.conn, "Sita", Role::Owner, "4321").expect("owner");

    let error = users::set_role(&f.conn, sita.id, Role::Accountant).expect_err("last owner");
    assert!(error.to_string().contains("last owner"), "{error}");
    let error = users::set_active(&f.conn, sita.id, false).expect_err("last owner");
    assert!(error.to_string().contains("last owner"), "{error}");

    let ram = users::create(&f.conn, "Ram", Role::Owner, "1111").expect("second owner");
    // Two owners: either may step down now.
    assert_eq!(
        users::set_role(&f.conn, ram.id, Role::Accountant)
            .expect("demote")
            .role,
        Role::Accountant
    );
    assert!(
        !users::set_active(&f.conn, ram.id, false)
            .expect("retire")
            .active
    );
    // And Sita is still the owner, still active.
    let sita = users::get(&f.conn, sita.id).expect("her");
    assert_eq!(sita.role, Role::Owner);
    assert!(sita.active);
}

#[test]
fn a_new_pin_replaces_the_old_one() {
    let f = fixture();
    let sita = users::create(&f.conn, "Sita", Role::Owner, "4321").expect("owner");

    users::set_pin(&f.conn, sita.id, "9876").expect("new PIN");
    assert!(
        users::verify(&f.conn, "Sita", "4321")
            .expect("verify")
            .is_none(),
        "the old PIN is dead"
    );
    assert!(users::verify(&f.conn, "Sita", "9876")
        .expect("verify")
        .is_some());
    assert!(
        users::set_pin(&f.conn, sita.id, "12").is_err(),
        "a short PIN is not a PIN"
    );
}

#[test]
fn a_retired_person_keeps_their_lines_and_cannot_sign_in() {
    let f = fixture();
    users::create(&f.conn, "Sita", Role::Owner, "4321").expect("owner");
    let ram = users::create(&f.conn, "Ram", Role::Accountant, "1111").expect("accountant");

    users::sign_in(&f.conn, "Ram", "1111").expect("sign in");
    a_ledger(&f, "Freight");
    users::sign_out(&f.conn).expect("sign out");

    users::set_active(&f.conn, ram.id, false).expect("retire");
    assert!(
        users::verify(&f.conn, "Ram", "1111")
            .expect("verify")
            .is_none(),
        "a retired person cannot sign in"
    );
    assert!(users::sign_in(&f.conn, "Ram", "1111").is_err());
    assert_eq!(users::active(&f.conn).expect("active").len(), 1);
    assert_eq!(
        users::list(&f.conn).expect("list").len(),
        2,
        "still on the list"
    );

    let lines = editlog::list(&f.conn, f.company.id, None, None, 0).expect("log");
    assert_eq!(
        lines[0].user, "Ram",
        "the line keeps the name of the person who wrote it"
    );
}

#[test]
fn a_books_file_from_before_the_people_opens_and_gains_them() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("books.db");
    let conn = db::init(&path).expect("books");
    // Wind the file back to look like a pre-m79 books file: no people, v12.
    conn.execute_batch("DROP TABLE app_user; PRAGMA user_version = 12;")
        .expect("wind back");
    drop(conn);

    let conn = db::init(&path).expect("reopen");
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("version");
    assert_eq!(version, db::SCHEMA_VERSION);
    let people: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'app_user'",
            [],
            |row| row.get(0),
        )
        .expect("sqlite_master");
    assert_eq!(people, 1, "the carried-forward file has its people table");
    assert!(
        users::is_empty(&conn).expect("empty"),
        "an old file has nobody in it"
    );
    users::create(&conn, "Sita", Role::Owner, "4321").expect("owner in the carried-forward file");

    // A line written before the file knew who was typing does not invent a name.
    let shop = company::create(&conn, "Old Shop", &CompanyOptions::default()).expect("company");
    conn.execute(
        "INSERT INTO edit_log (company_id, at, day, kind, action, label, detail)
         VALUES (?1, '2026-04-01T09:00:00Z', '2026-04-01', 'ledger', 'created', 'Cash', '')",
        [shop.id],
    )
    .expect("an old line");
    let lines = editlog::list(&conn, shop.id, None, None, 0).expect("log");
    assert_eq!(lines[0].user, "", "the old line reads as nobody's");
}
