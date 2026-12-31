//! The ten-lakh-voucher speed test.
//!
//! `#[ignore]`d on purpose: the gate stays fast and CI never grows an hour. Run it by hand, in
//! release, when the question is "can these books hold a real shop's year":
//!
//! ```text
//! cargo test -p bookself-core --release --test speed -- --ignored --nocapture
//! ```
//!
//! `BOOKSELF_SPEED_DB` picks the file (default `speed-10lakh.db` beside the crate) and
//! `BOOKSELF_SPEED_VOUCHERS` the size (default 1,000,000). Seeding happens once: run it again
//! on the same file and only the timings run, which is what you want after adding an index.
//!
//! Numbers to read the same way every time: release build, same machine, the file already on
//! disk (so the OS cache is warm), each operation run three times and both the average and the
//! best printed. The best is the one that says what the engine costs; the average is what the
//! shop feels on a busy afternoon.
//!
//! The ignored tests all point at that one file, and cargo runs tests in threads of a single
//! process, so they take turns instead of racing: one of them seeds, the others read what it
//! wrote. Without the turn-taking the second writer waits out its busy timeout on the first
//! one's seeding transaction and the run dies with `database is locked` -- a test of the file
//! lock, not of the reports.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bookself_core::items::{self, NewItem};
use bookself_core::ledger::{self, NewLedger};
use bookself_core::models::VoucherType;
use bookself_core::stock::NewLine;
use bookself_core::voucher::{self, JournalInput, PurchaseInput, SaleInput, TransferInput};
use bookself_core::{billwise, company, dates, db, reports, search, Company, CompanyOptions};
use rusqlite::Connection;

/// The year the generated books live in: one Indian financial year, first to last day.
const FY_START: &str = "2025-04-01";
const AS_ON: &str = "2026-03-31";

/// A shop shaped like a real one: a few hundred items, two thousand customers, two hundred
/// suppliers. More parties than items is the ordinary case, and it is the party side that the
/// ageing and bill-wise reports walk.
const ITEMS: usize = 500;
const PARTIES: usize = 2_000;
const SUPPLIERS: usize = 200;
const DEFAULT_VOUCHERS: usize = 1_000_000;

/// The one file all three ignored tests share, and the turn each of them waits for.
///
/// `cargo test` runs the tests of one binary in threads, so `--ignored` used to start the
/// engine seeding, the bulk seeding and the plan reader together on the same SQLite file.
/// Two of those write: the loser waited out `db::open`'s five-second busy timeout on the
/// winner's seeding transaction and panicked at the first report with `database is locked`.
/// A process-wide lock, held for the whole test, is the whole fix -- no `--test-threads=1`
/// to remember in the command line.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn take_turns() -> MutexGuard<'static, ()> {
    // A test that panicked while holding the turn must not stop the next one from running:
    // a poisoned lock here means the numbers are missing, and the other tests still print.
    ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn db_path() -> PathBuf {
    match std::env::var("BOOKSELF_SPEED_DB") {
        Ok(path) => PathBuf::from(path),
        Err(_) => PathBuf::from("speed-10lakh.db"),
    }
}

fn how_many() -> usize {
    match std::env::var("BOOKSELF_SPEED_VOUCHERS") {
        Ok(text) => text.trim().parse().unwrap_or(DEFAULT_VOUCHERS),
        Err(_) => DEFAULT_VOUCHERS,
    }
}

/// The day of the year a voucher falls on: 336 working days, the way a shop's calendar looks
/// once Sundays and the big festivals are gone.
fn day_of(index: usize) -> String {
    dates::add_days(FY_START, (index % 336) as i64).expect("a day inside the year")
}

fn item_name(index: usize) -> String {
    format!("Item {:03}", index % ITEMS)
}

fn party_name(index: usize) -> String {
    format!("Party {:04}", index % PARTIES)
}

fn supplier_name(index: usize) -> String {
    format!("Supplier {:03}", index % SUPPLIERS)
}

fn open(conn: &Connection) -> Company {
    match company::list(conn)
        .expect("list companies")
        .into_iter()
        .next()
    {
        Some(company) => company,
        None => company::create(
            conn,
            "Speed Traders",
            &CompanyOptions {
                fiscal_year_start: Some(FY_START.to_string()),
                gstin: Some("08ABCDE1234F1Z5".to_string()),
                state_code: Some("08".to_string()),
            },
        )
        .expect("create company"),
    }
}

fn voucher_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM voucher", [], |row| row.get(0))
        .expect("count vouchers")
}

/// The masters every seeder needs: the items, the parties, the suppliers, and the one expense
/// ledger the journals use.
fn masters(conn: &Connection, company: &Company) {
    for index in 0..ITEMS {
        let name = item_name(index);
        items::create(
            conn,
            company.id,
            &NewItem {
                unit: "kg",
                hsn: Some("1006"),
                gst_rate_bp: 1800,
                ..NewItem::new(&name)
            },
        )
        .expect("item");
    }
    for index in 0..PARTIES {
        let name = party_name(index);
        ledger::create(
            conn,
            company.id,
            &NewLedger {
                state_code: Some("08"),
                ..NewLedger::new(&name, "Sundry Debtors")
            },
        )
        .expect("debtor");
    }
    for index in 0..SUPPLIERS {
        let name = supplier_name(index);
        ledger::create(
            conn,
            company.id,
            &NewLedger {
                state_code: Some("08"),
                ..NewLedger::new(&name, "Sundry Creditors")
            },
        )
        .expect("creditor");
    }
    ledger::create(
        conn,
        company.id,
        &NewLedger::new("Rent", "Indirect Expenses"),
    )
    .expect("rent");
}

fn ledger_id(conn: &Connection, company_id: i64, name: &str) -> i64 {
    conn.query_row(
        "SELECT id FROM ledger WHERE company_id = ?1 AND name = ?2",
        rusqlite::params![company_id, name],
        |row| row.get(0),
    )
    .unwrap_or_else(|error| panic!("no ledger named {name}: {error}"))
}

/// One million vouchers written straight into the tables, in one transaction.
///
/// Posting through the engine values every item line by replaying that item's whole history
/// (`stock::position`), so seeding a million vouchers costs the square of the book: 91 a second
/// for the first fifty thousand, and twelve hours or more to reach the million. That is a fact
/// about **posting**, and this test is about **reporting** -- so the books are written directly
/// here, balanced to the paisa (a voucher's debits equal its credits), with real numbers, real
/// dates and real item lines. Every report below reads exactly what it would have read.
///
/// What this cannot measure is how long one voucher takes to post. That number belongs to
/// `speed_with_ten_lakh_vouchers`, the seeder that goes through the engine.
fn bulk_seed(conn: &Connection, company: &Company, total: usize) {
    println!(
        "bulk seeding: {ITEMS} items, {PARTIES} parties, {SUPPLIERS} suppliers, {total} vouchers"
    );
    masters(conn, company);

    let cash = ledger_id(conn, company.id, "Cash");
    let sales = ledger_id(conn, company.id, "Sales A/c");
    let purchase = ledger_id(conn, company.id, "Purchase A/c");
    let cgst_out = ledger_id(conn, company.id, "CGST Output");
    let sgst_out = ledger_id(conn, company.id, "SGST Output");
    let cgst_in = ledger_id(conn, company.id, "CGST Input");
    let sgst_in = ledger_id(conn, company.id, "SGST Input");
    let rent = ledger_id(conn, company.id, "Rent");
    let parties: Vec<i64> = (0..PARTIES)
        .map(|index| ledger_id(conn, company.id, &party_name(index)))
        .collect();
    let suppliers: Vec<i64> = (0..SUPPLIERS)
        .map(|index| ledger_id(conn, company.id, &supplier_name(index)))
        .collect();
    let item_ids: Vec<i64> = items::list(conn, company.id, false)
        .expect("the items")
        .iter()
        .map(|item| item.id)
        .collect();

    let started = Instant::now();
    let tx = conn.unchecked_transaction().expect("a transaction");
    {
        let mut voucher_stmt = tx
            .prepare(
                "INSERT INTO voucher (company_id, voucher_type, number, date, narration, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?4)",
            )
            .expect("voucher insert");
        let mut entry_stmt = tx
            .prepare(
                "INSERT INTO voucher_entry (voucher_id, ledger_id, side, amount, position)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .expect("entry insert");
        let mut line_stmt = tx
            .prepare(
                "INSERT INTO voucher_line (voucher_id, item_id, quantity, rate, amount)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .expect("line insert");

        for index in 0..total {
            let date = day_of(index);
            let (kind, narration) = match index % 20 {
                0..=10 => ("sale", "Goods sold"),
                11..=15 => ("purchase", "Goods purchased"),
                16..=17 => ("receipt", "Money received"),
                18 => ("payment", "Money paid"),
                _ => ("journal", "Rent for the month"),
            };
            let number = format!("{}-{}", kind.to_uppercase(), index + 1);
            voucher_stmt
                .execute(rusqlite::params![company.id, kind, number, date, narration])
                .expect("insert voucher");
            let voucher_id = tx.last_insert_rowid();

            let mut entry = |ledger: i64, side: &str, amount: i64, at: i64| {
                assert!(amount > 0, "a leg is never zero");
                entry_stmt
                    .execute(rusqlite::params![voucher_id, ledger, side, amount, at])
                    .expect("insert entry");
            };

            match kind {
                "sale" => {
                    let whole = (1 + (index % 9)) as i64;
                    let rate = 12_500 + (index % 400) as i64 * 25;
                    let taxable = whole * rate;
                    let gst = taxable * 18 / 100;
                    let cgst = gst / 2;
                    entry(parties[index % PARTIES], "debit", taxable + gst, 0);
                    entry(sales, "credit", taxable, 1);
                    entry(cgst_out, "credit", cgst, 2);
                    entry(sgst_out, "credit", gst - cgst, 3);
                    line_stmt
                        .execute(rusqlite::params![
                            voucher_id,
                            item_ids[index % ITEMS],
                            -(whole * 1_000),
                            rate,
                            taxable
                        ])
                        .expect("insert line");
                }
                "purchase" => {
                    let whole = (10 + (index % 40)) as i64;
                    let rate = 9_000 + (index % 300) as i64 * 20;
                    let taxable = whole * rate;
                    let gst = taxable * 18 / 100;
                    let cgst = gst / 2;
                    entry(purchase, "debit", taxable, 0);
                    entry(cgst_in, "debit", cgst, 1);
                    entry(sgst_in, "debit", gst - cgst, 2);
                    entry(suppliers[index % SUPPLIERS], "credit", taxable + gst, 3);
                    line_stmt
                        .execute(rusqlite::params![
                            voucher_id,
                            item_ids[index % ITEMS],
                            whole * 1_000,
                            rate,
                            taxable
                        ])
                        .expect("insert line");
                }
                "receipt" => {
                    let amount = 50_000 + (index % 900) as i64 * 100;
                    entry(cash, "debit", amount, 0);
                    entry(parties[index % PARTIES], "credit", amount, 1);
                }
                "payment" => {
                    let amount = 40_000 + (index % 700) as i64 * 100;
                    entry(suppliers[index % SUPPLIERS], "debit", amount, 0);
                    entry(cash, "credit", amount, 1);
                }
                _ => {
                    entry(rent, "debit", 15_000, 0);
                    entry(cash, "credit", 15_000, 1);
                }
            }

            if index > 0 && index % 100_000 == 0 {
                let seconds = started.elapsed().as_secs_f64();
                println!(
                    "  {index} written in {seconds:.0}s ({:.0} a second)",
                    index as f64 / seconds
                );
            }
        }
    }
    tx.commit().expect("commit");
    let seconds = started.elapsed().as_secs_f64();
    println!(
        "bulk seeded {total} vouchers in {seconds:.0}s ({:.0} a second)",
        total as f64 / seconds
    );

    // The seeder writes the legs itself, so the running balances the reports read (schema v18)
    // have to be built once here. Without this line the sheet below would be timing an empty
    // cache and the numbers would be a lie -- fast, and meaningless.
    let built = Instant::now();
    bookself_core::balances::rebuild_all(conn).expect("running balances");
    println!(
        "running balances built in {:.0}s\n",
        built.elapsed().as_secs_f64()
    );
}

/// One million vouchers written through the engine and not through SQL, so what is measured
/// afterwards is a file the engine itself built: real numbers, real entries, real item lines.
/// Posting values every item line by replaying that item's history, which is why this seeder
/// slows down as the book grows -- the number this test exists to show, and the reason
/// `speed_with_ten_lakh_vouchers_bulk` exists for the reports.
fn seed(conn: &Connection, company: &Company, total: usize) {
    println!("seeding: {ITEMS} items, {PARTIES} parties, {SUPPLIERS} suppliers, {total} vouchers");
    masters(conn, company);

    let started = Instant::now();
    for index in 0..total {
        let date = day_of(index);
        // A shop's mix: eleven bills out for every five bought, two receipts, a payment and the
        // odd journal. The itemised ones are three of every five punches, which is what makes
        // this test worth running at all.
        match index % 20 {
            0..=10 => {
                let whole = (1 + (index % 9)) as i64;
                let rate = 12_500 + (index % 400) as i64 * 25;
                let item = item_name(index);
                let line = NewLine {
                    item: item.as_str(),
                    quantity: whole * 1_000,
                    rate,
                };
                voucher::sale_with_items(
                    conn,
                    company,
                    &SaleInput {
                        party: &party_name(index),
                        taxable: whole * rate,
                        gst_rate_bp: 1800,
                        date: Some(date.as_str()),
                        narration: "Goods sold",
                        ..Default::default()
                    },
                    &[line],
                )
                .expect("sale");
            }
            11..=15 => {
                let whole = (10 + (index % 40)) as i64;
                let rate = 9_000 + (index % 300) as i64 * 20;
                let item = item_name(index);
                let line = NewLine {
                    item: item.as_str(),
                    quantity: whole * 1_000,
                    rate,
                };
                voucher::purchase_with_items(
                    conn,
                    company,
                    &PurchaseInput {
                        supplier: &supplier_name(index),
                        taxable: whole * rate,
                        gst_rate_bp: 1800,
                        date: Some(date.as_str()),
                        narration: "Goods purchased",
                        ..Default::default()
                    },
                    &[line],
                )
                .expect("purchase");
            }
            16..=17 => {
                voucher::receipt(
                    conn,
                    company,
                    &TransferInput {
                        from: &party_name(index),
                        to: "Cash",
                        amount: 50_000 + (index % 900) as i64 * 100,
                        date: Some(date.as_str()),
                        narration: "Money received",
                        number: None,
                    },
                )
                .expect("receipt");
            }
            18 => {
                voucher::payment(
                    conn,
                    company,
                    &TransferInput {
                        from: "Cash",
                        to: &supplier_name(index),
                        amount: 40_000 + (index % 700) as i64 * 100,
                        date: Some(date.as_str()),
                        narration: "Money paid",
                        number: None,
                    },
                )
                .expect("payment");
            }
            _ => {
                voucher::journal(
                    conn,
                    company,
                    &JournalInput {
                        debit: "Rent",
                        credit: "Cash",
                        amount: 15_000,
                        date: Some(date.as_str()),
                        narration: "Rent for the month",
                        number: None,
                    },
                )
                .expect("journal");
            }
        }

        if index > 0 && index % 50_000 == 0 {
            let seconds = started.elapsed().as_secs_f64();
            println!(
                "  {index} written in {seconds:.0}s ({:.0} a second)",
                index as f64 / seconds
            );
        }
    }

    let seconds = started.elapsed().as_secs_f64();
    println!(
        "seeded {total} vouchers in {seconds:.0}s ({:.0} a second)\n",
        total as f64 / seconds
    );
}

fn timed(label: &str, runs: usize, mut op: impl FnMut()) -> f64 {
    let mut best = f64::MAX;
    let mut total = 0.0;
    for _ in 0..runs {
        let started = Instant::now();
        op();
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        total += ms;
        if ms < best {
            best = ms;
        }
    }
    let average = total / runs as f64;
    println!("| {label} | {average:.0} | {best:.0} |");
    average
}

fn measure(conn: &Connection, company: &Company) {
    let id = company.id;
    let busy_day = day_of(25_000);
    let ledger_name = party_name(7);
    let item = item_name(42);

    println!("\n## What the screens and reports cost\n");
    println!("| Operation | average ms | best ms |");
    println!("|---|---|---|");

    timed("Post one sale bill (single)", 20, || {
        voucher::sale(
            conn,
            company,
            &SaleInput {
                party: &party_name(3),
                taxable: 100_000,
                gst_rate_bp: 1800,
                date: Some(AS_ON),
                narration: "Speed test",
                ..Default::default()
            },
        )
        .expect("sale");
    });

    timed("Trial balance, whole year", 3, || {
        reports::trial_balance(conn, id, Some(AS_ON)).expect("trial balance");
    });
    timed("Balance sheet", 3, || {
        reports::balance_sheet(conn, company, Some(AS_ON)).expect("balance sheet");
    });
    timed("Profit & loss, whole year", 3, || {
        reports::profit_and_loss(conn, company, Some(FY_START), Some(AS_ON)).expect("p&l");
    });
    timed("Day book, one busy day", 3, || {
        reports::day_book(conn, id, Some(busy_day.as_str())).expect("day book");
    });
    timed("Ledger statement, one party, whole year", 3, || {
        reports::ledger_statement(conn, id, ledger_name.as_str(), Some(FY_START), Some(AS_ON))
            .expect("ledger statement");
    });
    timed("Stock summary, every item", 3, || {
        reports::stock_summary(conn, id, true).expect("stock summary");
    });
    timed("Item ledger, one item, whole year", 3, || {
        reports::item_ledger(conn, id, item.as_str(), Some(FY_START), Some(AS_ON))
            .expect("item ledger");
    });
    timed("Ageing, receivable", 3, || {
        reports::ageing(conn, company, reports::AgeingSide::Receivable, Some(AS_ON))
            .expect("ageing");
    });
    timed("Bill-wise outstanding, both sides", 3, || {
        billwise::both(conn, company, Some(AS_ON)).expect("bill-wise");
    });
    timed("GST summary, whole year", 3, || {
        reports::gst_summary(conn, company, Some(FY_START), Some(AS_ON)).expect("gst summary");
    });
    timed("GSTR-1 for one month", 3, || {
        let period = bookself_core::gstr1::Period::new(2026, 3).expect("period");
        bookself_core::gstr1::build(conn, company, &period).expect("gstr-1");
    });
    timed("Sale register, whole year", 3, || {
        reports::register(conn, id, VoucherType::Sale, Some(FY_START), Some(AS_ON))
            .expect("register");
    });
    timed("Sale register by party, whole year", 3, || {
        reports::party_register(conn, id, VoucherType::Sale, Some(FY_START), Some(AS_ON))
            .expect("party register");
    });
    timed("Purchase register by party, whole year", 3, || {
        reports::party_register(conn, id, VoucherType::Purchase, Some(FY_START), Some(AS_ON))
            .expect("party register");
    });
    timed("Statistics, whole year", 3, || {
        reports::statistics(conn, id, Some(FY_START), Some(AS_ON)).expect("statistics");
    });
    timed("Search for an item by name", 3, || {
        search::find(conn, id, item.as_str(), 0).expect("search");
    });
    timed("Dashboard snapshot", 3, || {
        reports::snapshot(conn, company).expect("snapshot");
    });
}

/// Which seeder fills an empty file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Seeding {
    /// Every voucher posted through the engine, the way the app posts one. Honest posting
    /// numbers, and slow: the cost of a post grows with the history of the item on it.
    Engine,
    /// Every voucher written straight into the tables, balanced, in one transaction. Reporting
    /// numbers on a million vouchers in minutes.
    Bulk,
}

fn run(seeding: Seeding) {
    let path = db_path();
    let _turn = take_turns();
    let conn = db::init(&path).expect("open the books");
    // Seeding a million vouchers is one long write; five seconds is a fine timeout for the
    // app and not nearly enough for the test next door. Waiting is correct here -- the other
    // test is not stuck, it is working.
    conn.busy_timeout(Duration::from_secs(600))
        .expect("busy timeout");
    // Seeding and posting numbers are taken with this pragma, the way a desktop shop runs: a
    // commit no longer fsyncs on every voucher. The reports do not care either way.
    conn.pragma_update(None, "synchronous", "NORMAL")
        .expect("pragma");
    let company = open(&conn);
    let total = how_many();

    let already = voucher_count(&conn);
    if already > 0 {
        println!("{already} vouchers already in {}", path.display());
        println!(
            "seeding skipped: delete the file (or point BOOKSELF_SPEED_DB elsewhere) to rebuild\n"
        );
    } else {
        match seeding {
            Seeding::Engine => seed(&conn, &company, total),
            Seeding::Bulk => bulk_seed(&conn, &company, total),
        }
    }

    let started = Instant::now();
    measure(&conn, &company);
    println!(
        "\nthe whole sheet took {:.1}s to time\n",
        started.elapsed().as_secs_f64()
    );

    let vouchers = voucher_count(&conn);
    let lines: i64 = conn
        .query_row("SELECT COUNT(*) FROM voucher_line", [], |row| row.get(0))
        .expect("count lines");
    let entries: i64 = conn
        .query_row("SELECT COUNT(*) FROM voucher_entry", [], |row| row.get(0))
        .expect("count entries");
    let bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    println!("books: {vouchers} vouchers, {lines} item lines, {entries} ledger legs");
    println!(
        "file: {} -- {:.1} MB on the disk",
        path.display(),
        bytes as f64 / (1024.0 * 1024.0)
    );
}

#[test]
#[ignore = "a million vouchers posted through the engine: slow on purpose, run it overnight"]
fn speed_with_ten_lakh_vouchers() {
    run(Seeding::Engine);
}

#[test]
#[ignore = "a million vouchers written straight into the tables: reporting numbers in minutes"]
fn speed_with_ten_lakh_vouchers_bulk() {
    run(Seeding::Bulk);
}

/// What SQLite actually does with the per-party queries, on the books in `BOOKSELF_SPEED_DB`.
///
/// These plans have already moved once on the same file, so they are worth reading instead of
/// assuming. A plan that starts `SEARCH v USING ... idx_voucher_live` is reading the company's
/// whole book for one party -- the shape that turns a report into hours. One that starts
/// `SEARCH e USING INDEX idx_entry_ledger` is reading that party's own handful of rows, which is
/// what every one of these wants.
#[test]
#[ignore = "prints the plans of the hot queries; it asserts nothing"]
fn what_the_plans_are() {
    let path = db_path();
    let _turn = take_turns();
    let conn = db::init(&path).expect("open the books");
    conn.busy_timeout(Duration::from_secs(600))
        .expect("busy timeout");
    let company: i64 = conn
        .query_row("SELECT id FROM company LIMIT 1", [], |row| row.get(0))
        .expect("a company in the file");
    let party: i64 = conn
        .query_row(
            "SELECT l.id FROM ledger l JOIN account_group g ON g.id = l.group_id
             WHERE l.company_id = ?1 AND g.name = 'Sundry Debtors' LIMIT 1",
            [company],
            |row| row.get(0),
        )
        .expect("a debtor in the file");

    let plans = [
        (
            "ageing / bill-wise, one party",
            format!(
                "SELECT v.date, e.side, e.amount
                 FROM voucher_entry e CROSS JOIN voucher v ON v.id = e.voucher_id
                 WHERE e.ledger_id = {party} AND v.company_id = {company}
                   AND v.cancelled_at IS NULL AND v.date <= '2026-03-31'
                 ORDER BY v.date, v.id, e.id"
            ),
        ),
        (
            "bill-wise, one party, grouped",
            format!(
                "SELECT v.id, v.number, v.voucher_type, v.date, e.side, SUM(e.amount)
                 FROM voucher_entry e CROSS JOIN voucher v ON v.id = e.voucher_id
                 WHERE e.ledger_id = {party} AND v.company_id = {company}
                   AND v.cancelled_at IS NULL AND v.date <= '2026-03-31'
                 GROUP BY v.id, e.side
                 ORDER BY v.date, v.id"
            ),
        ),
        (
            "party-wise register, every sale with its debtor leg",
            format!(
                "SELECT v.id, v.total_paise, v.cancelled_at, l.name
                 FROM voucher v
                 JOIN voucher_entry e ON e.voucher_id = v.id
                 JOIN ledger l ON l.id = e.ledger_id
                 JOIN account_group g ON g.id = l.group_id
                 WHERE v.company_id = {company} AND v.voucher_type = 'sale'
                   AND g.name = 'Sundry Debtors'
                 ORDER BY v.date, v.id, e.position, e.id"
            ),
        ),
        (
            "every voucher with its total (what search used to read)",
            format!(
                "SELECT v.id, COALESCE(SUM(CASE WHEN e.side = 'debit' THEN e.amount ELSE 0 END), 0)
                 FROM voucher v LEFT JOIN voucher_entry e ON e.voucher_id = v.id
                 WHERE v.company_id = {company}
                 GROUP BY v.id
                 ORDER BY v.date, v.id"
            ),
        ),
    ];

    for (label, sql) in plans {
        println!("\n== {label}");
        let mut plan = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .expect("a plan");
        let lines = plan
            .query_map([], |row| row.get::<_, String>(3))
            .expect("plan rows");
        for line in lines {
            println!("   {}", line.expect("a plan line"));
        }

        let started = Instant::now();
        let mut stmt = conn.prepare(&sql).expect("the query");
        let mut rows = stmt.query([]).expect("run the query");
        let mut count = 0usize;
        while rows.next().expect("a row").is_some() {
            count += 1;
        }
        println!(
            "   one run: {:.1} ms, {count} rows",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}
