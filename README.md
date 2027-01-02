[![CI](https://github.com/GarvitRakhechaa/bookself/actions/workflows/ci.yml/badge.svg)](https://github.com/GarvitRakhechaa/bookself/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.89%2B-orange.svg)](rust-toolchain.toml)

<p align="center"><img src="assets/bookself-icon.png" width="132" alt="Bookself logo"></p>

# Bookself 🧾

**Open source, offline-first accounting for Indian businesses — a desktop app, not a cloud service.**

Double-entry bookkeeping, GST-aware vouchers and real financial reports, running on
your own PC. Your books live in a single SQLite file you own and can copy, back up,
or keep on a pen drive. No login, no subscription, no internet connection required.

> Pronounced **"book-shelf"** (the spelling keeps the package name unique).
> Bookself is an independent project. It is **not affiliated with, endorsed by, or
> derived from Tally Solutions Pvt. Ltd.** "Tally", "TallyPrime" and "Tally.ERP 9"
> are trademarks of their respective owners.

## Status

| Part | State |
|---|---|
| **Accounting engine** (`crates/bookself-core`) | ✅ **Ready** — vouchers, GST, reports, backups, integrity checks, full test suite |
| **Desktop UI** (`crates/bookself-app`, egui) | ✅ **Built** — company setup, voucher entry, voucher list with cancel, reports with CSV/JSON export, ledger masters, items and stock, item lines on a bill, a bill printed from the books (A4, a 58 mm roll or a plain-text copy), purchase orders, sales orders and delivery challans with the same three papers and one button from a document to its bill, backup/restore/doctor, bank statement reconciliation, settings, crash logs, and the same window in Hindi |
| Updates | ✅ **Built** — one check a day, one button, and a download that is checked against the release's own SHA-256 before anything is replaced; see [docs/update.md](docs/update.md) |
| Installer (`.exe`, per-user) | ✅ **Ready** — `scripts/build-installer.ps1`, see [docs/installer.md](docs/installer.md) |

This is an early alpha. The engine is where correctness matters, so it was built and
verified first; the window comes next. See [ROADMAP.md](ROADMAP.md).

## Why another accounting tool?

- **Tally-class workflows are expensive and closed.** Small Indian businesses and CA
  firms deserve an auditable, scriptable option.
- **Existing open source accounting is Western-first** — no CGST/SGST/IGST split, no
  Indian financial year, no lakh/crore formatting.
- **Spreadsheets break.** A tool that refuses to post an unbalanced voucher is worth
  more than one that lets you.

## The three invariants

Everything in the codebase exists to protect these:

1. **Every voucher balances.** `sum(debits) == sum(credits)` is checked before anything
   is written; a failed post leaves no half-written voucher.
2. **Money is never a float.** Every amount is an `i64` number of paise, end to end.
   Display uses Indian grouping: `₹12,34,567.89`.
3. **A company can only post inside its financial year** (1 April → 31 March by default).

## Offline-first, by construction

| | |
|---|---|
| **Where the data lives** | `%APPDATA%\Bookself\books.db` (Windows), `~/Library/Application Support/Bookself/` (macOS), `~/.local/share/bookself/` (Linux) |
| **Network calls** | one, and only one: the daily update check, described below. No telemetry, no accounts, no sync. The engine crate has no HTTP client in its dependency tree, and CI checks that |
| **Backups** | timestamped copies via SQLite `VACUUM INTO`, newest 10 kept, one click restore with a pre-restore safety copy |
| **Your exit** | the `.db` file is standard SQLite; `export` produces plain JSON. Nothing is locked in |

Read [docs/offline-first.md](docs/offline-first.md) for the full data-ownership model.

## The one time Bookself talks to the internet

Bookself has no accounts, no telemetry and no sync. It has **one** request: once a day the window
asks GitHub for a four-byte file that says what the newest release is, and if the answer is newer
than the build in front of you the top bar grows a button. Press it and the window downloads the
new program, checks it against the `SHA256SUMS` that release published, renames the running
program aside, puts the new one in its place and starts it. If the answer never comes — no
internet, a network that blocks GitHub, or a shop that turned the check off — the window says
nothing and goes back to being a ledger.

Nothing about your books is ever sent. The check is on by default and is one checkbox on the
Settings screen; [docs/update.md](docs/update.md) has the whole story, including why an unsigned
program trips SmartScreen, why a checksum from the same release is not a signature, and why a shop
already on 0.12.0 has to install 0.13.0 by hand once.

## Build and test (developers)

Prerequisites: **Rust 1.89+**. On Windows you also need the **MSVC C++ build tools**
(the linker) — the setup script checks everything for you.

```powershell
# Windows — checks Rust, MSVC and Rust components, tells you what is missing
powershell -ExecutionPolicy Bypass -File .\scripts\setup-windows.ps1

cargo test                     # engine tests — fast, no UI needed
.\scripts\test.ps1             # fmt + clippy + tests, exactly what CI runs
```

```bash
# macOS / Linux
./scripts/setup.sh 2>/dev/null || true   # optional
cargo test
./scripts/test.sh
```

### Run the app

```powershell
cargo run -p bookself-app --features gui --bin bookself
```

The `gui` feature carries egui; without it the engine builds and its tests run in
seconds. New to Bookself? [docs/getting-started.md](docs/getting-started.md) walks
through the screens, where the data lives, and the keyboard shortcuts.

## What the engine does today

| | |
|---|---|
| **Companies** | GSTIN, 2-digit state code, financial-year start; 21 standard groups and 12 default ledgers seeded |
| **Ledgers** | create/list, signed opening balances, party GST state, standard chart of accounts |
| **Vouchers** | sale, purchase, payment, receipt, contra, journal, plus arbitrary multi-line posting |
| **GST** | `gst_rate_bp` (1800 = 18%) auto-splits CGST + SGST intra-state, IGST inter-state; odd paisa goes to SGST, never lost |
| **Reports** | trial balance, day book, ledger statement, P&L, balance sheet, GST summary, ratios, cash flow, funds flow, dashboard snapshot |
| **Safety** | `doctor` integrity checks (file, references, orphans, voucher balance, numbering), backup/restore/rotate |

Amounts are passed as paise, and `money::parse_amount("1,23,456.78")` converts user
input exactly. A taste of the API:

```rust
use bookself_core::{company, db, money, reports, voucher, CompanyOptions};

let conn = db::init(std::path::Path::new("/tmp/books.db"))?;
let acme = company::create(&conn, "Acme Traders", &CompanyOptions {
    state_code: Some("08".into()),
    ..Default::default()
})?;

voucher::sale(&conn, &acme, &voucher::SaleInput {
    party: "Ram Traders",
    taxable: money::parse_amount("10000")?,
    gst_rate_bp: 1800,          // 18% -> CGST 9% + SGST 9%
    ..Default::default()
})?;

let tb = reports::trial_balance(&conn, acme.id, None)?;
assert!(tb.balanced());
```

## Project layout

```
crates/bookself-core/     the accounting engine — no UI, no network
  src/money.rs            i64 paise + Indian formatting
  src/voucher.rs          the only write path; all double-entry rules
  src/reports.rs          every report, derived from one balance query
  src/backup.rs           VACUUM INTO backups, rotation, safe restore
  src/integrity.rs        doctor checks
  src/bank_statement.rs   a bank's CSV, matched against one ledger (reads only)
  src/items.rs            the item master: units, HSN codes, GST slabs
  src/stock.rs            the shelf, replayed from the item lines (reads only)
  src/hsn.rs              GSTR-1 Table 12, built from those lines
  src/bill.rs             one voucher read as the bill the customer takes
  src/bill_html.rs        that bill as the A4 sheet the browser prints
  src/schema.sql          7 tables + app_meta
  tests/                  22 integration suites, one per area
crates/bookself-app/      desktop UI (egui)
docs/                     guides + ADRs
```

Design decisions are recorded in [`docs/adr/`](docs/adr/): the
[Rust + egui choice](docs/adr/0004-rust-core-and-egui.md), and why the engine took
the shape it did in [architecture](docs/architecture.md).

Cutting a release is a checklist, not a memory test: [docs/releasing.md](docs/releasing.md)
has the gate (tag, `Cargo.toml` and `CHANGELOG.md` agreeing), the one command that publishes
it, and what to do when the workflow goes red.

## Contributing

Contributions of every size are welcome — bug reports, docs, tests, code. Read
[CONTRIBUTING.md](CONTRIBUTING.md) first (5-minute setup with `cargo`), and please
follow our [Code of Conduct](CODE_OF_CONDUCT.md).

Accounting domain knowledge counts as a contribution: if a report is wrong for a CA,
that is a bug we cannot see ourselves — open an issue.

## Security

Report vulnerabilities privately — see [SECURITY.md](SECURITY.md). Never open a public
issue for a security problem.

## License

[Apache-2.0](LICENSE) © 2026 Bookself contributors. Free to use, modify and distribute,
including commercially. See [ADR-001](docs/adr/0001-license-apache-2.md).
