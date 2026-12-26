# Getting started (developers)

Bookself is in two phases. **Phase 1 — the accounting engine — is ready and tested.**
Phase 2 adds the desktop window. This page gets you from a fresh clone to green tests in
a few minutes.

- [1. Prerequisites](#1-prerequisites)
- [2. Setup](#2-setup)
- [3. Run the tests](#3-run-the-tests)
- [4. Try the engine without any UI](#4-try-the-engine-without-any-ui)
- [5. Where your data will live](#5-where-your-data-will-live)
- [6. Everyday commands](#6-everyday-commands)
- [7. Troubleshooting](#7-troubleshooting)

## 1. Prerequisites

| Platform | You need | Notes |
|---|---|---|
| Windows | **Rust 1.89+** and **MSVC C++ build tools** | The MSVC tools are the linker: "Desktop development with C++" in the Visual Studio Build Tools installer. One-time, roughly 2–4 GB. |
| macOS | Rust 1.89+ | `xcode-select --install` if the linker is missing |
| Linux | Rust 1.89+ and a few dev packages | `sudo apt install build-essential pkg-config libxkbcommon-dev` (the last two matter for the egui window in Phase 2) |

Install Rust with [rustup](https://rustup.rs/). On Windows, `winget install Rustlang.Rustup`
works too.

## 2. Setup

```powershell
# Windows — checks Rust, MSVC, rustfmt and clippy, and says exactly what is missing
powershell -ExecutionPolicy Bypass -File .\scripts\setup-windows.ps1

# optionally let it install Rust for you
powershell -ExecutionPolicy Bypass -File .\scripts\setup-windows.ps1 -Install
```

```bash
# macOS / Linux
./scripts/setup.sh
```

The first build compiles SQLite from source (bundled `rusqlite`), which takes a minute or
two. After that, builds are seconds.

## 3. Run the tests

```bash
cargo test
```

Expected: all suites green (money, voucher rules, reports, GST, backups). To run exactly
what CI runs:

```bash
./scripts/test.sh            # macOS / Linux
.\scripts\test.ps1          # Windows
```

## 4. Try the engine without any UI

Tests are the friendliest way to exercise the engine today. A one-off program:

```bash
cargo new --bin /tmp/try-bookself
cd /tmp/try-bookself
# Cargo.toml: bookself-core = { path = "<repo>/crates/bookself-core" }
```

```rust
use bookself_core::{company, db, money, reports, voucher, CompanyOptions};

fn main() -> bookself_core::Result<()> {
    let conn = db::init(std::path::Path::new("/tmp/demo.db"))?;
    let acme = company::create(&conn, "Acme Traders", &CompanyOptions {
        state_code: Some("08".into()),
        ..Default::default()
    })?;

    voucher::journal(&conn, &acme, &voucher::JournalInput {
        debit: "Cash", credit: "Capital",
        amount: money::parse_amount("500000")?,
        ..Default::default()
    })?;

    voucher::sale(&conn, &acme, &voucher::SaleInput {
        party: "Ram Traders",
        taxable: money::parse_amount("10000")?,
        gst_rate_bp: 1800,
        ..Default::default()
    })?;

    let tb = reports::trial_balance(&conn, acme.id, None)?;
    println!("tallies: {} · debit {}", tb.balanced(), money::format_amount(tb.total_debit));
    println!("profit:  {}", money::format_amount(reports::profit_and_loss(&conn, &acme, None, None)?.profit()));
    Ok(())
}
```

The same functions will be called by the desktop app over IPC in Phase 2.

## 5. Where your data will live

Not in the repo, and not next to the binary:

| Platform | Path |
|---|---|
| Windows | `%APPDATA%\Bookself\books.db` |
| macOS | `~/Library/Application Support/Bookself/books.db` |
| Linux | `~/.local/share/bookself/books.db` |

Backups go in the `backups/` folder beside it. Override with `BOOKSELF_DATA_DIR`.
See [offline-first.md](offline-first.md) for the full model.

## 6. Everyday commands

| Command | What it does |
|---|---|
| `cargo test` | All tests |
| `cargo test money` | Only the money suite (substring match) |
| `cargo test -- --nocapture` | Show `println!` output |
| `cargo clippy --all-targets -- -D warnings` | Lints as errors |
| `cargo fmt` | Format everything |
| `cargo doc --open` | Browsable API docs for the engine |
| `cargo run -p bookself-app` | Desktop app (available in Phase 2) |

## 7. Troubleshooting

| Symptom | Fix |
|---|---|
| `link.exe not found` on Windows | MSVC build tools missing — install "Desktop development with C++", then reopen the terminal |
| `error: linker 'cc' not found` on Linux | `sudo apt install build-essential` |
| Build fails on the bundled SQLite | `cargo clean` and rebuild; on Linux ensure `pkg-config` and a C compiler exist |
| `cargo` not recognised after install | Close and reopen the terminal so PATH refreshes |
| Tests pass but the app window does not open (Phase 2) | Linux needs `libxkbcommon-dev` and a display; on WSL use WSLg or run natively |
| Want a clean slate | `cargo clean` (does not touch your books file in `%APPDATA%`) |

Still stuck? Open a discussion with the full error text and your OS + `rustc --version`.
