# Contributing to Bookself

Thanks for being here. Bookself is a bookkeeping engine, so the bar for correctness is
high — but the setup is deliberately easy: **Rust 1.89+ and `git`**, nothing else.

- [Code of Conduct](#code-of-conduct)
- [Ways to contribute](#ways-to-contribute)
- [Development setup](#development-setup)
- [Project layout](#project-layout)
- [Workflow](#workflow)
- [Commit messages](#commit-messages)
- [Testing rules](#testing-rules)
- [Where to start](#where-to-start)
- [What we don't accept](#what-we-dont-accept)

## Code of Conduct

By participating you agree to our [Code of Conduct](CODE_OF_CONDUCT.md). Report
unacceptable behaviour to **garvitrakhecha786@gmail.com**.

## Ways to contribute

Not just code:

- 🐛 **Report bugs** with the exact steps and what you expected
- 🧮 **Accounting domain knowledge** — if a report is wrong for a CA, that is a bug we
  cannot see ourselves. Open an issue with the correct treatment.
- 📝 **Docs** — a clearer sentence in `docs/` is a real contribution
- 🧪 **Tests** — extra cases for GST splits, FY boundaries, odd paise, backups
- 💬 **Answer questions** in Discussions

## Development setup

```bash
git clone https://github.com/GarvitRakhechaa/bookself.git
cd bookself

# Windows: checks Rust + MSVC + components and tells you what is missing
powershell -ExecutionPolicy Bypass -File .\scripts\setup-windows.ps1

# macOS / Linux
./scripts/setup.sh
```

Then:

```bash
cargo test          # engine tests, ~2 seconds after the first build
cargo run -p bookself-app --features gui --bin bookself   # desktop app
```

**Windows needs the MSVC C++ build tools** (the linker). The setup script detects this
and links you to the installer; it is a one-time 2–4 GB download.

### Useful commands

| Command | What it does |
|---|---|
| `cargo test` | All tests (unit + integration) |
| `cargo test --doc` | Documentation examples |
| `cargo clippy --all-targets -- -D warnings` | Lints, warnings are errors |
| `cargo fmt` | Format |
| `./scripts/test.sh` / `.\scripts\test.ps1` | What CI runs: fmt + clippy + tests |

## Project layout

```
crates/bookself-core/     the engine — no UI, no network, no async
  src/money.rs            i64 paise + Indian formatting
  src/voucher.rs          the ONLY write path for entries; every rule lives here
  src/reports.rs          reports, all derived from one ledger-balance query
  src/backup.rs           VACUUM INTO backups, rotation, safe restore
  src/integrity.rs        doctor checks
  tests/                  integration suites
crates/bookself-app/      desktop UI (egui)
docs/                     guides + ADRs (architecture decisions)
```

Read [docs/architecture.md](docs/architecture.md) before a non-trivial change, and
[docs/domain-model.md](docs/domain-model.md) before touching accounting logic.

## Workflow

1. **Open an issue first** for anything bigger than a typo — especially new reports,
   schema changes, or changes to validation rules.
2. Branch from `main`: `feat/report-outstanding`, `fix/gst-odd-paisa`, `docs/windows-setup`.
3. Add tests (see the rules below).
4. `./scripts/test.sh` must pass locally.
5. Open a PR against `main`, fill in the template, keep it under ~400 changed lines.
6. CI must be green; a maintainer reviews within ~72 hours.

## Commit messages

[Conventional Commits](https://www.conventionalcommits.org/), DCO signed off:

```bash
git commit -s -m "feat(reports): add outstanding receivables ageing"
```

Types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`, `ci`, `chore`.

Breaking changes: add `!` and a `BREAKING CHANGE:` footer. For schema changes bump
`SCHEMA_VERSION` in `db.rs`, add a `CHANGELOG.md` entry, and describe the migration in
the PR. There is no migration tool yet — half-migrations are the one thing we cannot merge.

## Testing rules

- **Every accounting rule needs a test.** The validation in `voucher::insert` is covered
  case by case; keep it that way.
- **Bug fixes need a failing test first.** If you cannot reproduce it in a test, the
  issue needs a smaller example.
- **Never test against a real books file.** Use the `fixture()` helper in
  `tests/common/mod.rs` — every test gets its own temporary database.
- **Assert on money in paise.** `assert_eq!(voucher.total(), 118_000)`, never a float.
- **Reports get cross-checked.** A new report must agree with `trial_balance()` or with
  a hand-computed figure (see `tests/reports.rs`).

## Where to start

Good first issues are labelled
[`good first issue`](https://github.com/GarvitRakhechaa/bookself/labels/good%20first%20issue).
Reliable entry points:

| Idea | Where |
|---|---|
| Add a report (e.g. outstanding receivables) | `reports.rs` + `tests/reports.rs` |
| More GST cases (odd paisa, zero rate, exempt) | `tests/gst.rs` |
| Better error messages | `error.rs`, `voucher.rs` |
| Windows docs / backup UX | `docs/`, `backup.rs` |

## What we don't accept

- A new dependency without justification. The engine has exactly three, and CI fails if
  the engine crate gains a UI or network dependency ([ADR-004](docs/adr/0004-rust-core-and-egui.md)).
- Changes that make an unbalanced voucher postable, or that introduce float money.
- A "Tally clone" scope creep: payroll, e-invoicing APIs, hosting-as-a-service.
  See [ROADMAP.md](ROADMAP.md#explicit-non-goals).
- Formatting-only PRs, generated files, mass renames.
- Anything that requires a CLA. We use DCO.

## Questions

- 💬 [Discussions](https://github.com/GarvitRakhechaa/bookself/discussions) — usage, design
- 🏷️ [good first issue](https://github.com/GarvitRakhechaa/bookself/labels/good%20first%20issue)
- Maintainer: @GarvitRakhechaa

Thank you. Even a typo fix makes the next person's first hour better. 💚
