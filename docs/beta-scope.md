# Beta scope — v0.3.0-beta.1

**Status:** locked (2026-12-26). Ye file beta tak scope ka single source of truth hai.
Isme naya feature add karne ke liye maintainer ka explicit decision chahiye.

## Beta ka definition

> Ek chhota business (dukaan / CA ka client) apni roz ki entries kar sake, mahine ke
> end me trial balance + P&L + GST summary nikaal sake, aur data kabhi na khoye.

## Locked decisions

| Decision | Choice | Reason |
|---|---|---|
| Galat voucher | **Cancel** (delete nahi) | Audit trail; reports se bahar, day book me visible |
| Report export | **CSV + JSON** | Har jagah khulta hai; PDF/print v0.4 |
| Language | **English UI + i18n-ready strings** | Hindi v0.4, par ab hi string table |

## In scope (P0)

1. First-run company wizard — name, GSTIN (optional), state code, FY start, sample company option
2. Multi-company + switcher
3. Ledger masters — create/edit, group + opening balance, party GST state, delete guard
4. Voucher entry — sale, purchase, payment, receipt, contra, journal; keyboard-first
   (Tab/Enter, `Alt+S`), live Dr/Cr difference, GST rate dropdown (0/5/12/18/28)
5. Voucher cancel with reason
6. Reports screen — trial balance, day book, ledger statement, P&L, balance sheet,
   GST summary, all with date range
7. Export — CSV + JSON per report
8. Backup UI — auto backup on start, manual backup, restore wizard (with pre-restore
   copy), "Check my books" (integrity doctor)
9. Settings — data folder, backup retention, About
10. Windows installer (.msi/.exe), per-user install, uninstall keeps data
11. Crash-proof UI + local log file (opt-in share)

## Out of scope (documented, not built)

Tally XML import · inventory/stock · GSTR-1/3B exports · invoice PDF templates ·
Hindi UI · multi-currency · attachments · encrypted DB · cloud/login/telemetry/auto-update.

## Engine work required before beta (gap list)

| # | Item | Files touched |
|---|---|---|
| 1 | ✅ done — `voucher::cancel(conn, id, reason)` + `cancelled_at`/`cancel_reason` columns | `schema.sql` (v3), `voucher.rs`, `models.rs`, `db.rs` (migration) |
| 2 | ✅ done — reports + day book respect cancelled vouchers | `reports.rs`, `voucher.rs` (`list`, `count`, `cancelled`) |
| 3 | ✅ done — `ledger::update`, `ledger::delete` (blocked when entries exist), `ledger::entry_count` | `ledger.rs`, `tests/masters.rs` |
| 4 | ✅ done — CSV + JSON export | `export.rs` (new), `money.rs` (`format_plain`), `error.rs`, `tests/export.rs` |
| 5 | ✅ done — `company::list` (for switcher) | `company.rs` |
| 6 | ✅ done — i18n string table (English), no label typed inline | `crates/bookself-app/src/i18n.rs`, `tests/i18n.rs` |

Schema change = `SCHEMA_VERSION` bump + migration path (`db.rs`), plus tests.

## Definition of done

- CI green on Linux/macOS/Windows; engine tests cover every new rule
- Field test: 1 shop owner + 1 CA enter 50 vouchers, month-end reports matched by hand
- Kill the app mid-entry → reopen → data intact; restore from backup works
- Installer runs on clean Windows 10 (no Rust, no Python)
- Docs: getting-started, backup guide, bug-report guide

## Milestones

| M | Deliverable |
|---|---|
| M1 | egui shell + company wizard + ledger masters |
| M2 | Voucher entry (6 types, live Dr/Cr, GST) + cancel |
| M3 | Reports + CSV/JSON export |
| M4 | Backup/restore/doctor UI + settings + installer |
| M5 | Polish, empty states, error text, shortcuts, docs → **freeze → tag `v0.3.0-beta.1`** |

After beta: bug fixes only (feature freeze) for 2–4 weeks → `v0.3.0` stable.
