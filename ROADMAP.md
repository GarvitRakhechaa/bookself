# Roadmap

This is a direction, not a promise. It moves with contributor energy — see
[GOVERNANCE.md](GOVERNANCE.md) for how priorities are decided.

## v0.1 — Python prototype (done, removed)

The accounting rules were first proven in a small Python CLI. It validated the domain
model, the GST split and the report math, and its tests defined the expected numbers
the Rust engine now asserts. The code was removed from the repo in v0.2 in favour of
the Rust rewrite; the CLI is not a product we ship.

## v0.2 — Rust engine (current, ✅ engine complete)

- [x] Double-entry vouchers with balance enforcement (atomic posting)
- [x] Standard chart of accounts (21 groups, 12 default ledgers, natures)
- [x] Sale/purchase with CGST/SGST/IGST auto-split, odd paisa never lost
- [x] Payment, receipt, contra, journal, arbitrary multi-line posting
- [x] Reports: trial balance, day book, ledger statement, P&L, balance sheet, GST, dashboard snapshot
- [x] Integer-paise money (`i64`), Indian digit grouping, 1 April financial year
- [x] Offline safety: `VACUUM INTO` backups, rotation, safe restore, `doctor` integrity checks
- [x] Platform data/config paths, no network dependencies (CI enforced)
- [x] ~65 tests across 5 integration suites + unit tests

## v0.2 — Desktop UI (in progress, Phase 2)

- [ ] `crates/bookself-app` — egui window, menu, keyboard-first navigation
- [ ] First-run company wizard; company switcher
- [ ] Voucher entry screens: sale, purchase, payment, receipt, contra, journal
      (live Dr/Cr balance indicator, GST fields, "notes" surfaced from the engine)
- [ ] Masters: ledgers, groups, opening balances
- [ ] Report viewer with print/CSV/JSON export
- [ ] Settings: data folder, backups, restore, "Check my books"
- [ ] Windows installer (`.msi`/`.exe`), macOS `.dmg`, Linux AppImage via CI

## v0.3 — usable by a real small business

- [ ] Tally XML/CSV import (masters + vouchers) — biggest adoption unlock
- [ ] Opening balance import from CSV
- [ ] Outstanding receivables/payables with ageing
- [ ] Year-end closing entry and carry-forward to a new FY
- [ ] Faster voucher entry: duplicate last voucher, templates, keyboard macros
- [ ] Hindi UI strings (i18n groundwork)

## v0.4 — GST completeness

- [ ] Reverse charge, exempt/nil-rated supplies, cess
- [ ] HSN/SAC on voucher lines
- [ ] GSTR-1 and GSTR-3B style exports
- [ ] Multi-state GSTIN for one company

## Later (exploring, not designed)

- [ ] Inventory/stock valuation (FIFO, weighted average)
- [ ] Attachments (scanned bills) stored beside the books file
- [ ] Encrypted books file (SQLCipher) for shared laptops
- [ ] Multi-currency with FX rates

## Explicit non-goals

These get a polite `wontfix`, per [GOVERNANCE.md](GOVERNANCE.md):

- ❌ Being a Tally clone in look-and-feel, or using Tally's name/logo in the product
- ❌ Any hosted/SaaS version run by this project — offline is the point
- ❌ Accounts, telemetry, cloud sync, "sign in to continue"
- ❌ Payroll / statutory PF-ESI-Professional Tax processing
- ❌ E-invoicing/e-way bill direct API integration (exports only)
- ❌ Closed-source premium tier or a CLA that lets us relicense contributions
- ❌ Requiring a database server, browser, or runtime installation on the user's PC
- ❌ Rewriting in yet another language before a profile demands it
