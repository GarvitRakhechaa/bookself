# ADR-003: Money is an integer number of paise

- **Status:** accepted
- **Date:** 2026-12-26

## Context

Accounting code must never lose a paisa. The candidates:

1. `float` — fast, familiar, wrong (`0.1 + 0.2 == 0.30000000000000004`)
2. `Decimal` everywhere, in the database as `NUMERIC`
3. **`int` paise in memory and in SQLite (`INTEGER`), `Decimal` only at the UI edge**

## Decision

Option 3: every amount inside Bookself — models, services, SQL, JSON export — is an
`int` number of paise. Rupee text is parsed with `Decimal` and rounded half-up at the
paisa (`money.parse_amount`); formatting back to rupees happens only for display.

## Reasons

- SQLite has no decimal type; storing `Decimal` as TEXT breaks sorting/aggregation and
  invites lexicographic bugs.
- Integer arithmetic is exact, associative and portable — `SUM(amount)` in SQL is
  trustworthy, which is what a trial balance depends on.
- Comparison and equality are trivial: `Σdr == Σcr` is an integer comparison.
- GST splits can be exact: `cgst = tax // 2; sgst = tax - cgst` — the odd paisa lands
  in SGST and is never lost.

## Consequences

- Every function boundary must be explicit about units. Naming convention helps:
  parameters are `amount` (paise) or `rupees`/`*_text` (user input). Docstrings say
  "paise". The type is `int`, so the compiler cannot help — tests and review must.
- Display code is centralised in `money.format_amount()`, which also handles Indian
  digit grouping.
- Very large values are fine (Python ints are arbitrary precision), and 32-bit
  overflow concerns do not exist here.

## Revisit if

- Multi-currency with high-precision FX rates is added: keep the integer base amount
  plus an explicit rate/scale pair rather than switching to floats.
