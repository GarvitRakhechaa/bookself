# ADR-002: Pure standard library + SQLite (zero runtime dependencies)

- **Status:** partly superseded by [ADR-004](0004-rust-core-and-egui.md) (v0.2 moved the
  engine to Rust); the *spirit* — no framework, no runtime, no network — still holds and
  is enforced by CI
- **Date:** 2026-12-26

## Context

Candidates for the first version:

1. Python + SQLAlchemy + FastAPI + Click/Typer/Rich
2. **Python standard library only (`argparse`, `sqlite3`, `decimal`, `json`) + SQLite**
3. TypeScript/Node + Prisma
4. Go + embedded SQLite

## Decision

Option 2 for v0.x: **no runtime dependencies**.

## Reasons

- **Trust.** An accounting tool asks for people's books. Every dependency is another
  supply-chain surface and another licence to audit. `pip show bookself` showing zero
  dependencies is a feature we can advertise honestly.
- **Longevity.** Inside a finance workflow, projects must run for years. `sqlite3` and
  `argparse` will still work in 2035; FastAPI v0.2x will not look the same.
- **Contribution friction.** A contributor can clone and run tests with `pytest` alone —
  no framework to learn before fixing a typo. Most first-time OSS contributions die at
  "how do I even run this".
- **Deployment.** One file database, no server, works over SSH on a small VPS, runs on
  Windows without a compiler.
- We pay for it with more hand-written code (~2,500 lines) and a plainer CLI than Rich
  would produce. That is acceptable at this scale.

## Consequences / known costs

- Hand-written SQL and a hand-rolled table renderer; no ORM migrations framework.
  Schema changes are manual: bump `SCHEMA_VERSION`, ship a documented migration.
- No colour/styling beyond optional ANSI codes (`NO_COLOR` respected).
- If a web UI is added later, `FastAPI`/`Flask` becomes an **optional extra**
  (`pip install "bookself[web]"`), not a core dependency. The service layer is already
  the API boundary, so this stays cheap.

## Revisit if

- A web/API layer ships and needs async + OpenAPI generated for free, or
- the CLI grows to the point where argument parsing/rendering code outweighs the
  accounting code.
