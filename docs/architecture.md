# Architecture

Bookself is a **Rust workspace** with a strict split: a UI-free accounting engine, and
(for Phase 2) a desktop shell that is only a client of that engine.

```
bookself/
├── Cargo.toml               workspace (version, deps, release profile)
├── rust-toolchain.toml      pinned toolchain
├── crates/
│   ├── bookself-core/       accounting engine — no UI, no network, no async
│   │   ├── src/money.rs     i64 paise, parsing, Indian formatting
│   │   ├── src/dates.rs     ISO dates, civil-day math, Indian FY
│   │   ├── src/db.rs        rusqlite connection, pragmas, schema init, app_meta
│   │   ├── src/schema.sql   6 tables + app_meta
│   │   ├── src/chart.rs     standard groups/ledgers + natures
│   │   ├── src/models.rs    serde structs shared over IPC
│   │   ├── src/company.rs   companies + chart seeding
│   │   ├── src/ledger.rs    ledger master data
│   │   ├── src/voucher.rs   THE write path: validation, GST, numbering
│   │   ├── src/reports.rs   trial balance, P&L, balance sheet, GST, snapshot
│   │   ├── src/backup.rs    VACUUM INTO backups, rotation, safe restore
│   │   ├── src/integrity.rs doctor checks (read-only)
│   │   └── src/appdirs.rs   platform data/config paths
│   └── bookself-app/        desktop UI (egui) — Phase 2
└── docs/                    guides + ADRs
```

## Dependency policy

`bookself-core` has exactly three dependencies:

| Crate | Why | Cost |
|---|---|---|
| `rusqlite` (bundled) | The database. Bundled SQLite means no system library to install. | Compiles SQLite once (~1 min) |
| `serde` | The structs cross the IPC boundary to the UI. | Small |
| `thiserror` | Error enum with readable messages. | Tiny |

No async runtime, no HTTP client, no web framework. CI enforces this: a job fails if
`bookself-core/Cargo.toml` grows beyond that allow-list, and `deny.toml` blocks unknown
registries and copyleft licences.

See [ADR-004](adr/0004-rust-core-and-egui.md) for why Rust and egui, and
[ADR-002](adr/0002-pure-stdlib-sqlite.md) for the "no framework" philosophy this
inherits.

## The write path

`voucher::insert()` is the only place rows are written to `voucher` / `voucher_entry`:

1. Resolve the date (default today) and validate it is ISO.
2. Check it falls inside the company's financial year.
3. Require at least two lines; reject zero/negative amounts; reject the same ledger twice
   on one side.
4. Require `sum(debits) == sum(credits)` using `i128` accumulation so huge values cannot
   overflow mid-check.
5. Assign the next number (`SAL-0001`) inside a transaction, insert the voucher, insert
   the lines, commit.

Any failure returns before the transaction starts, so a rejected voucher leaves no
trace. The builders (`sale`, `purchase`, `payment`, `receipt`, `contra`, `journal`) only
construct lines and call this function — they never write sql themselves.

## The read path

`reports::ledger_balances()` is the single query that matters: for every ledger it
combines the signed opening balance with aggregated debits/credits for the period. Every
report is a projection over that list, grouped by `nature`:

| Report | Projection |
|---|---|
| Trial balance | ledgers whose `net() != 0`, split into Dr/Cr columns |
| P&L | `income` (credit movement) and `expense` (debit movement) in the period |
| Balance sheet | `asset` net vs `liability`/`equity` net, plus period profit |
| GST | ledgers in `Duties & Taxes` whose names contain "output"/"input" |
| Ledger statement | one ledger's entries with a running balance |
| Snapshot | dashboard counters (cash+bank, receivables, payables) |

Because all reports share one source of truth, they can be checked against each other —
and they are, in `tests/reports.rs`.

## Errors

Every failure is a `BookselfError` with a message written for a shopkeeper, not a
developer: "voucher does not balance: debits ₹1,000.00 != credits ₹900.00 (difference
₹100.00)". The UI shows `Display`; nothing about SQLite internals reaches the user.

The engine also returns **notes** (e.g. "created new ledger …", "assuming an intra-state
supply") inside `Posted { voucher, notes }` — non-fatal information the UI should show.

## Data safety

- `VACUUM INTO` for backups (consistent even while the app runs), keep newest 10.
- Restore keeps a `books-before-restore-*.db` copy and removes stale `-wal`/`-shm`
  sidecars, which is the classic way a naive restore corrupts a WAL database.
- `integrity::doctor()` checks the file, foreign keys, orphans, voucher balance, line
  counts, trial balance and number uniqueness. It is read-only and safe to run always.

## Testing

| Suite | Protects |
|---|---|
| `tests/money.rs` | Paise parsing/rounding, Indian grouping, float-drift |
| `tests/voucher_rules.rs` | Every validation rule, GST split, numbering, atomicity |
| `tests/reports.rs` | Reports agree with each other and with hand-computed figures |
| `tests/gst.rs` | Rates, odd paisa, intra/inter-state, missing state codes |
| `tests/backup_integrity.rs` | Backup/restore/rotate, doctor pass and fail |

Unit tests live next to the code (`#[cfg(test)]`) for money formatting, date math and
size formatting. The fixture in `tests/common/mod.rs` gives every test a fresh database
in a temporary directory — never your real books.

## UI layer (Phase 2)

The desktop shell will use egui and hold no accounting logic:

```
egui window  ──►  bookself-core  ──►  SQLite (books.db)
     │
     └── only formats numbers, collects input, shows notes/errors
```

That boundary is why the engine was built first, and why switching the shell later
(Tauri, a CLI, a mobile front end) costs nothing in the engine.
