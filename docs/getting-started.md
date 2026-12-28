# Getting started

Two audiences, one page:

- [Using Bookself](#using-bookself) — installing it and putting your first voucher in.
- [Developing Bookself](#developing-bookself) — from a fresh clone to green tests.

## Using Bookself

### Install (Windows)

Download `Bookself-<version>-setup.exe` from [Releases](https://github.com/GarvitRakhechaa/bookself/releases)
and double-click it.

- **No administrator rights.** It installs for the current user, under
  `%LOCALAPPDATA%\Programs\Bookself`.
- Windows SmartScreen may say "Windows protected your PC" because the beta is unsigned:
  **More info → Run anyway**. That banner is expected, not a sign of damage.
- Uninstalling removes the program and **leaves your books alone**.

Portable instead? Copy `bookself.exe` anywhere and run it. The books still default to
`%APPDATA%\Bookself`; point them elsewhere with `%BOOKSELF_DB%`.

Full packaging details: [installer.md](installer.md).

### First run

The first window asks for four things and then gets out of the way:

| Field | Notes |
|---|---|
| Company name | Anything you like; rename later from the books file, not the UI |
| GSTIN | Optional. Leave it blank if you are not registered |
| State code | Two digits, e.g. `08` for Rajasthan. Decides CGST/SGST vs IGST |
| Financial year start | `2026-04-01` by default |

A standard chart of accounts comes with the company — cash, bank, sundry debtors,
sundry creditors, GST output/input and the usual expense groups — so there is nothing to
set up before posting.

### The screens

| Tab | What it is for |
|---|---|
| **Dashboard** | Today's sales, cash and bank, receivables, payables, the voucher and ledger counts, whether the trial balance tallies, and the doctor's exceptions. Nothing here writes |
| **Trial balance** (Books) | Every ledger with its Dr/Cr balance, the total row that must tally, and a **Group summary** box that rolls the same rows up to their account groups |
| **Ledgers** | Create, edit and delete a ledger: group, opening balance, GSTIN, state code. A ledger with entries cannot be deleted, and the screen says why. **Export masters (JSON)** writes the whole chart of accounts to `exports\masters-<date>.json`, and **Import masters (JSON)** brings one back into a company with no vouchers yet, refusing anything that disagrees with the books |
| **Sale / Credit note / Purchase / Debit note / Receipt / Payment / Contra / Journal** | One form per voucher type, with a live preview of the double entry before anything is written. A credit note is a sale reversed and a debit note is a purchase reversed, so the preview shows the sides the engine will post |
| **Vouchers** | Everything already posted: a register picker (sale, purchase, payment, receipt, contra, journal, notes), date range, "show cancelled", a search box, the live total, and a cancel box that demands a reason |
| **Reports** | Trial balance, day book, ledger statement, P&L, balance sheet, GST summary, ratios, cash flow and funds flow — each with a date range and **CSV / JSON** export. The ledger statement has a **Cash and bank only** box, which is the cash / bank book; the ratios show the two figures behind every number; the cash flow splits the money into operating, investing and financing and reconciles the opening balance to the closing one; the funds flow shows the sources and uses of working capital |
| **Backup** | Back up now, read the list of backups with sizes, restore (with an automatic safety copy), and "Check my books" |
| **Settings** | The books file, every folder around it with an Open button, the app version, the language (English or Hindi), and the crash logs |

Every number on screen comes from `bookself-core`. The window never computes money.

### Keyboard

| Keys | Does |
|---|---|
| `F1` | Show or hide the shortcut list |
| `Esc` | Close that list |
| `Ctrl+1` … `Ctrl+8` | Jump to Dashboard, Books, Vouchers, Reports, Backup, Settings, Bank, Returns |
| `Ctrl+N` | Start a new voucher |
| `Alt+S` | Post the voucher you are filling in |

`Tab` and `Shift+Tab` move between fields; `Enter` confirms a list.

### Where your books live

| Thing | Windows path |
|---|---|
| Books | `%APPDATA%\Bookself\books.db` |
| Backups | `%APPDATA%\Bookself\backups\` |
| Exports (CSV/JSON) | `%APPDATA%\Bookself\exports\` |
| Crash logs | `%APPDATA%\Bookself\logs\` |

macOS: `~/Library/Application Support/Bookself/`. Linux: `~/.local/share/bookself/`.

A backup is taken every time the app starts (10 kept by default, both settings on the
**Backup** tab), and "Check my books" runs the integrity doctor — voucher balance, entry
counts, orphaned lines — and prints what it found.

Overrides: `BOOKSELF_DB` (the file) and `BOOKSELF_DATA_DIR` (the folder). See
[offline-first.md](offline-first.md) for the full model.

## Developing Bookself

### Prerequisites

| Platform | You need | Notes |
|---|---|---|
| Windows | **Rust 1.89+** and **MSVC C++ build tools** | The MSVC tools are the linker: "Desktop development with C++" in the Visual Studio Build Tools installer. One-time, roughly 2–4 GB. |
| macOS | Rust 1.89+ | `xcode-select --install` if the linker is missing |
| Linux | Rust 1.89+ and a few dev packages | `sudo apt install build-essential pkg-config libxkbcommon-dev` (the last two are for the egui window) |

Install Rust with [rustup](https://rustup.rs/). On Windows, `winget install Rustlang.Rustup`
works too. The Windows installer additionally needs **Inno Setup 6.3+** —
see [installer.md](installer.md).

### Setup

```powershell
# Windows - checks Rust, MSVC, rustfmt and clippy, and says exactly what is missing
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

### Run the app

```powershell
cargo run -p bookself-app --features gui --bin bookself
```

The `gui` feature is what pulls in egui, so the engine builds and tests stay fast without
it. Two other binaries exist: `bookself-preview` prints reports to a terminal from
throwaway demo books in `%TEMP%`.

### Run the tests

```bash
cargo test                       # 551 tests: engine + app strings, no window
cargo test --workspace --all-features   # 590 tests: adds the window's tests
```

The thirty-nine extra tests need the `gui` feature, because they live in the code the window
brings in: the crash log, the voucher form, the returns screen, the My shop form, the bill
printer and the people window. To run
exactly what CI runs:

```bash
./scripts/test.sh            # macOS / Linux
.\scripts\test.ps1          # Windows
```

Expected: everything green — money, voucher rules, GST, reports, export, backups,
cancellation, masters, summaries, report building, i18n and the crash log.

### Try the engine without any UI

Tests are the friendliest way to exercise the engine. A one-off program:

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
    println!("tallies: {} - debit {}", tb.balanced(), money::format_amount(tb.total_debit));
    println!("profit:  {}", money::format_amount(reports::profit_and_loss(&conn, &acme, None, None)?.profit()));
    Ok(())
}
```

Those are the same calls the window makes: it collects input and draws what comes back.

### Build the installer

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-installer.ps1
# dist\Bookself-<version>-setup.exe
```

### Everyday commands

| Command | What it does |
|---|---|
| `cargo test` | All engine tests (551) |
| `cargo test --workspace --all-features` | Everything, including the window's tests (590) |
| `cargo test money` | Only the money suite (substring match) |
| `cargo test -- --nocapture` | Show `println!` output |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | Lints as errors, exactly as CI |
| `cargo fmt --all` | Format everything |
| `cargo doc --open` | Browsable API docs for the engine |
| `cargo run -p bookself-app --features gui --bin bookself` | The desktop app |
| `cargo run -p bookself-app --bin bookself-preview` | Reports in the terminal |
| `.\scripts\build-installer.ps1` | Windows installer into `dist\` |

### Troubleshooting

| Symptom | Fix |
|---|---|
| `link.exe not found` on Windows | MSVC build tools missing — install "Desktop development with C++", then reopen the terminal |
| `error: linker 'cc' not found` on Linux | `sudo apt install build-essential` |
| Build fails on the bundled SQLite | `cargo clean` and rebuild; on Linux ensure `pkg-config` and a C compiler exist |
| `cargo` not recognised after install | Close and reopen the terminal so PATH refreshes |
| Window does not open on Linux | Needs `libxkbcommon-dev` and a display; on WSL use WSLg or run natively |
| `could not determine which binary` | Add `--bin bookself --features gui` — the crate has two binaries |
| Window closes on its own | A crash log lands in `%APPDATA%\Bookself\logs\crash-*.log`; attach it to the issue |
| The installer build cannot parse the scripts | Save `scripts\*.ps1` as plain ASCII (see [installer.md](installer.md)) |
| Want a clean slate | `cargo clean` (does not touch your books file in `%APPDATA%`) |

Still stuck? Open a discussion with the full error text and your OS + `rustc --version`.
