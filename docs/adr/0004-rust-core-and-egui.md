# ADR-004: Rust for the engine, egui for the first desktop UI

- **Status:** accepted (supersedes parts of ADR-002)
- **Date:** 2026-12-26

## Context

v0.1 shipped as a Python CLI (`argparse` + `sqlite3`, zero dependencies). It worked
and was tested, but the product we actually want is a **desktop application that
works offline on a shop-floor Windows PC**: one installer, no Python prerequisite,
double-click to start, books on the local disk, no cloud.

Options for the rewrite:

| Option | Reality |
|---|---|
| Python + Tkinter | No install barrier removed (still needs Python, or a PyInstaller bundle of a dynamically typed engine); runtime bugs in money math are expensive |
| Python + Tauri/Electron shell | Two runtimes, IPC complexity, still bundles Python |
| **Rust + egui** | One static binary (~8-15 MB), no runtime, no OS webview, `cargo run` to develop |
| Rust + Tauri | Best-looking UI (HTML/CSS) but pulls in a webview and a web frontend; can come later on top of the same engine |
| Go + Fyne | Good, but we want strong types on money/report invariants and a single ecosystem for the UI |

## Decision

1. **The accounting engine is rewritten in Rust** (`crates/bookself-core`) as a
   library with no UI, no network and no async runtime.
2. **The first desktop UI is egui/eframe** (`crates/bookself-app`, Phase 2) — pure
   Rust, no webview, no Node, one binary.
3. **The engine has no knowledge of the UI.** Any future front end (Tauri, a CLI, a
   mobile shell) is a client of `bookself-core`. This is what makes the egui-first
   choice cheap to revisit.

## Reasons

- **Type-safe money.** `i64` paise with a small typed surface makes the "no floats"
  rule enforceable by review and by tests, not just convention.
- **Distribution.** A finance tool that needs a Python installation is a finance tool
  a CA cannot install for a client. `cargo build --release` → copy → run.
- **Offline by construction.** No async runtime, no HTTP client in the dependency
  tree (CI checks this), so "works without internet" is a property, not a promise.
- **Longevity.** `rusqlite` with a bundled SQLite and egui are both stable, small and
  widely used; a 10-year-old shop PC can run the result.

## Consequences

- More code for the same features than Python (~2x lines), and slower iteration.
- We keep exactly one heavyweight dependency (bundled SQLite), plus `serde` and
  `thiserror`. ADR-002's "zero dependencies" spirit survives as "**no framework, no
  runtime, no network**", enforced by the CI dependency check.
- The Python implementation is removed from the repo but preserved in the maintainer's
  reference folder while the port is verified test-by-test. Its test suite defined the
  expected numbers that the Rust tests assert.
- egui's look is utilitarian. If the UI needs to become glossy, the engine does not
  change — only the shell does (Tauri on top of the same crate).

## Revisit if

- egui cannot deliver a usable data-entry experience for vouchers (keyboard-driven
  tables, GST fields), in which case Tauri becomes the shell of record.
- A web or mobile client becomes a product requirement.
