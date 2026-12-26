//! Offline-first safety net: backups, restore and the doctor checks.

mod common;

use bookself_core::{backup, db, integrity, reports};
use common::{fixture, seed_demo};

#[test]
fn backup_creates_a_restorable_file() {
    let f = fixture();
    seed_demo(&f);

    let dir = f.dir.path().join("backups");
    let path = backup::create(&f.conn, &dir).unwrap();
    assert!(path.exists());
    assert!(path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("books-"));

    // The backup is a valid database with the same data.
    let restored = db::init(&path).unwrap();
    let tb = reports::trial_balance(&restored, f.company.id, None).unwrap();
    assert!(tb.balanced());
    let count: i64 = restored
        .query_row("SELECT COUNT(*) FROM voucher", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 7);
}

#[test]
fn backups_record_their_metadata() {
    let f = fixture();
    let dir = f.dir.path().join("backups");
    let path = backup::create(&f.conn, &dir).unwrap();

    assert!(db::meta_get(&f.conn, "last_backup_at").unwrap().is_some());
    let stored = db::meta_get(&f.conn, "last_backup_path")
        .unwrap()
        .expect("path stored");
    assert_eq!(stored, path.to_string_lossy());
}

#[test]
fn rotation_keeps_only_the_newest_n() {
    let f = fixture();
    let dir = f.dir.path().join("backups");

    let mut paths = Vec::new();
    for _ in 0..5 {
        paths.push(backup::create(&f.conn, &dir).unwrap());
        // Distinct file names even within the same second.
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(backup::list(&dir).unwrap().len(), 5);

    let removed = backup::rotate(&dir, 2).unwrap();
    assert_eq!(removed, 3);
    let remaining = backup::list(&dir).unwrap();
    assert_eq!(remaining.len(), 2);
    assert!(remaining.contains(paths.last().unwrap()));
}

#[test]
fn restore_replaces_the_database_and_keeps_a_safety_copy() {
    let f = fixture();
    seed_demo(&f);
    let dir = f.dir.path().join("backups");
    let db_path = f.dir.path().join("test.db");
    let company_id = f.company.id;
    let backup_path = backup::create(&f.conn, &dir).unwrap();

    // Change the books after the backup: add an eighth voucher.
    bookself_core::voucher::journal(
        &f.conn,
        &f.company,
        &bookself_core::voucher::JournalInput {
            debit: "Cash",
            credit: "Capital",
            amount: 1_000,
            date: Some(common::LATER),
            ..Default::default()
        },
    )
    .unwrap();
    let before: i64 = f
        .conn
        .query_row("SELECT COUNT(*) FROM voucher", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before, 8);

    // The desktop app closes the database before restoring: on Windows the books
    // file is locked while it is open, so restore is a "closed file" operation.
    drop(f.conn);

    let safety = backup::restore(&backup_path, &db_path).unwrap();
    assert!(safety.exists(), "a pre-restore copy must be kept");

    let reopened = db::init(&db_path).unwrap();
    let after: i64 = reopened
        .query_row("SELECT COUNT(*) FROM voucher", [], |r| r.get(0))
        .unwrap();
    assert_eq!(after, 7, "restore rolled back to the backup state");
    assert!(reports::trial_balance(&reopened, company_id, None)
        .unwrap()
        .balanced());
}

#[test]
fn restore_rejects_a_file_that_is_not_a_backup() {
    let f = fixture();
    let junk = f.dir.path().join("random.db");
    std::fs::write(&junk, b"not a database").unwrap();

    let db_path = f.dir.path().join("test.db");
    let err = backup::restore(&junk, &db_path).unwrap_err();
    assert!(
        err.to_string().contains("not a Bookself backup")
            || err.to_string().contains("file is not a database"),
        "got {err}"
    );
}

#[test]
fn doctor_passes_on_a_clean_file() {
    let f = fixture();
    seed_demo(&f);
    let report = integrity::doctor(&f.conn, Some(f.company.id)).unwrap();

    assert!(
        report.ok(),
        "failures: {:#?}",
        report.failures().collect::<Vec<_>>()
    );
    assert!(report.checks.len() >= 7);
    assert!(report.summary().contains("passed"));
}

#[test]
fn doctor_catches_a_tampered_voucher() {
    let f = fixture();
    seed_demo(&f);

    // Simulate corruption: change one entry amount so the voucher no longer balances.
    f.conn
        .execute(
            "UPDATE voucher_entry SET amount = amount + 1
             WHERE id = (SELECT MIN(id) FROM voucher_entry)",
            [],
        )
        .unwrap();

    let report = integrity::doctor(&f.conn, Some(f.company.id)).unwrap();
    assert!(!report.ok());
    let failing: Vec<&str> = report.failures().map(|c| c.name.as_str()).collect();
    assert!(
        failing.contains(&"Vouchers balance"),
        "failed checks: {failing:?}"
    );
}

#[test]
fn app_dirs_honour_the_override() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("BOOKSELF_DATA_DIR", dir.path());
    let data = bookself_core::appdirs::data_dir();
    assert_eq!(data, dir.path());
    assert!(bookself_core::appdirs::backup_dir().ends_with("backups"));
    std::env::remove_var("BOOKSELF_DATA_DIR");
}
