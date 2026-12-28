# Forex — a bill in dollars, and the rupees it becomes

A shop that exports (or imports) bills in dollars and keeps its books in rupees. Before this
patch Bookself assumed one currency everywhere: `company.base_currency` existed from the first
schema and nothing read it.

The whole feature is one idea: **a foreign voucher carries two amounts** -- the foreign one (what
the customer sees, what the paper prints) and the base one (what the ledger legs post). The rate
between them is typed by the shopkeeper on the voucher, from the bank's reference rate for that
date. Nothing fetches a rate: this app is offline-first, and a rate that appeared by magic is a
rate nobody can defend to an auditor.

## The four rules

**F1 — One rate per voucher, and every leg converts at it.** Not leg by leg at different rates.
Each leg is rounded to the paisa half-up; where the two sides then differ by a paisa or two, the
difference goes to the **Round Off** ledger, exactly the way an odd paisa is already handled on a
rupee bill. Nothing else may absorb it -- not the customer's balance, not "the nearest rupee".

**F2 — The books are always in the base currency.** No report changes meaning. Trial balance,
P&L, balance sheet, ratios, cash and funds flow, day book, the returns: all of them keep reading
paise and keep adding up, because that is what was posted. `voucher_entry.amount` is rupees on
every voucher in the file, foreign or not.

**F3 — The paper carries both.** An export invoice prints the goods in the bill's currency, the
rate, and the rupee equivalent, because the customer pays dollars and the shop files rupees.
*(Shipped in m64: one line under the total on the A4 sheet, the 58 mm roll and the text copy --
`Billed in USD 118.00 at 83.25 = Rs 9,823.50`.)*

**F4 — A settlement difference is its own account, not a rounding error.** When the customer pays
USD 1,000 three weeks later at a different rate, the bank credits a different rupee figure. The
gap goes to **Exchange Difference**, under Indirect Expenses, credited when it is a gain (a
negative expense reads correctly in a trial balance). One ledger, both directions, so a shop can
see the total the currency cost it.

## Schema (v9, one migration, no rebuild)

```
currency   (code, decimals, symbol, is_base)   -- seeded; INR is the one base row
voucher    + currency      TEXT                -- NULL = rupees, which is every old row
           + fx_rate_micro INTEGER NOT NULL DEFAULT 0
           + fx_total      INTEGER NOT NULL DEFAULT 0
```

- `fx_rate_micro` is **rupees per one whole unit, in millionths**: `83.1234` is `83_123_400`.
  Integer, never a float, the same rule the rest of the file follows.
- `decimals` on the currency is not decoration: it is what turns a bill's amount into "paise of
  that currency" (`2` for dollars and cents, `0` for yen). Conversion divides by `10^(4 +
  decimals)`; a currency stored with more than four decimals is refused rather than converted.
- `fx_total` is the bill's own total, in its own hundredths. What the paper prints, and what a
  settlement is compared against.
- `currency` is `NULL` on every existing voucher, which reads as "rupees". Nothing is backfilled
  and an old books file opens and keeps working.
- Migration: three `add_column_if_missing` calls plus `fx::seed` (idempotent `INSERT OR IGNORE`,
  so a shop that renamed a symbol keeps its edit). No table rebuild -- the v7 rebuild is still
  the only one in the app.

## Engine

| Piece | What it does |
|---|---|
| `fx::code(Option<&str>)` | `None` for a rupee bill, `Some("USD")` for a foreign one. `INR` is refused: the books' own currency is not a foreign currency, and a rupee bill wearing a rate is how a wrong number gets posted. Three letters or refused. |
| `fx::parse_rate` / `fx::rate_text` | What the shop types (`83.25`) and what it was stored as (`83_250_000`). Up to six decimals of a rupee, zero refused, more than six refused rather than silently cut. |
| `fx::plan(conn, code, rate_micro)` | The currency looked up **once** per voucher: the code, the rate, the divisor. A currency with no rate is refused here (D3), and so is a code this shop does not bill in. |
| `fx::Plan::convert(amount)` | Half-up, integer in, integer out, overflow refused. |
| `voucher::sale_in_currency` (and `purchase_`, `credit_note_`, `debit_note_`) | Post a foreign bill. The legs are built exactly as a rupee bill's are, then converted at the one rate; the paisa left over goes to Round Off (`voucher::convert_legs`). |
| `voucher::Fx` on `insert` / `insert_rows` / `replay` | The three foreign columns are written on the one write path, so a foreign bill reaches the database the same way every other voucher does. |
| `fx::settle(conn, company, ...)` | F4. One journal: Exchange Difference against the party, for the difference between what the bill was worth and what the bank paid. Paid exactly, nothing is written. |
| `voucher::quote_at_rate(conn, quote, code, rate)` | m65. The preview of a foreign bill: the quote converted by the same rule as the legs, the round-off paisa folded in the same way. The window therefore shows the rupees the post will write, not the foreign figures the shop typed. `tests/forex.rs` holds the two against each other. |
| `voucher::value_lines_in_rupees` / `adjust_in_rupees` | m63b. The two places a foreign bill's own figures become rupees on the way in: the item lines (with the leftover paisa on the largest line) and the stored discount and round-off. |

**A foreign bill carries its item lines (m63b).** The shelf is valued in rupees
(`docs/inventory-scope.md`), so a line keeps **both** figures: `rate`/`amount` in the money the
bill states -- the invoice detail, kept exactly as typed, and what the vouchers file carries --
and `base_rate`/`base_amount` in rupees, written once on the way in by
`voucher::value_lines_in_rupees`, at the bill's one rate. Converting each line on its own can
leave a paisa over; that paisa goes on the largest line, so the lines add up to the rupee value
of the goods to the paisa and the stock book cannot drift from the bill. Every rupee reader --
the item ledger, the shelf, the printed item table -- asks for the base figures and falls back to
the bill's own when they are zero, which is every line posted before schema v10. The discount and
the round-off are stored in rupees too (`voucher::adjust_in_rupees`), because `discount_paise` is
read by the printed bill and by table 12 of the return, and both are rupee documents.

Two smaller notes:

- `discount_paise` and `round_off_paise` stay in **the bill's currency**, like `fx_total`, because
  they are what the paper prints. The Round Off **leg** is rupees, like every leg. A foreign bill
  therefore has a round-off column in its own currency and a round-off leg in rupees, and m64
  prints the column.
- `voucher::quote_sale` / `quote_purchase` still take no currency, on purpose: the form quotes the
  bill in its own money and `voucher::quote_at_rate` converts the quote, so there is one path that
  every caller shares and the four quote signatures did not change (which would have touched 128
  call sites for nothing).

## The vouchers file

`bookself.vouchers` carries `currency`, `fx_rate_micro` and `fx_total` per voucher, all with
`#[serde(default)]`, so a file written before v9 still imports (as a file of rupee vouchers) and
the version number does not move. The legs in the file are rupees, and they are **not** converted
again on the way in -- a migration that re-converts is a migration that changes what the shop
earned.

## Reports and papers

| Thing | Change |
|---|---|
| Trial balance, P&L, balance sheet, ratios, cash and funds flow | **none** -- they read base paise (F2) |
| Day book | one extra column, `USD @ 83.25`, in the window and in the CSV (m64). The *amount* beside it is the rupees that leg posted -- a day-book row is a ledger leg, not a bill |
| Ledger statement | the same column, in the window and in the CSV (m66) |
| Bill (A4, roll, text) | foreign amount + rate + rupee equivalent (F3, **m64**) |
| GSTR-1 / GSTR-3B | **rupees at the invoice's rate**, and nothing to change: the legs were always rupees. m64 added the test that pins it -- 100 dollars of goods and 18 of tax at 83.25 file as 8,325.00 and 1,498.50 |
| Recurring vouchers | engine-level: a template has no currency yet; the same rules will apply when it does |
| Exchange Difference | its own ledger, so its own line in the trial balance and the P&L, with no new report -- and the dashboard's **forex gain / loss** card, which is that line's balance and appears only once the shop has settled a bill written in another currency (m66) |

## The three decisions this rests on

**D1 — The base currency stays INR.** The app is Indian, the returns are in rupees, and a base
currency picker is a way to be wrong on every report at once. `company.base_currency` keeps its
default and nothing offers to change it.

**D2 — Exchange difference gets its own ledger** (F4) rather than being folded into the sale or
quietly dropped. One ledger, one function, four tests; without it every foreign receipt is a
round-off somebody has to explain.

**D3 — The rate is typed, never fetched.** No network call, no cached rate table that goes stale,
no silent default of 1. A currency without a rate is **refused**.

**D4 — Ledgers stay in the base currency.** A per-ledger currency (Tally allows it) doubles the
reports and the reconciliation and buys a shop with a handful of export invoices nothing. The
currency lives on the voucher, which is where the rate lives too.

## Patches

| Patch | What | State |
|---|---|---|
| **m63** | schema v9, the seeded `currency` table, `fx::*`, the four `*_in_currency` posters, Round Off residual, `fx::settle` + Exchange Difference, the vouchers file's three fields. **Engine only**; no report number moves. 20 tests. | this patch |
| **m64** | The readers: the paper with both figures (A4, roll, text), the day book column, the GSTR-1 pin. 5 tests. | this patch |
| **m65** | The window: currency + rate on the entry form, the preview converted at that rate, and the books' currency on **My shop**. 3 tests. | done |
| **m66** | The readers: the ledger statement's currency column (window + CSV), the dashboard's forex gain/loss card, and **All amounts in INR** on the reports screen and the entry preview. 2 tests. | this patch |
| **m63b** | Item lines on a foreign bill: schema **v10**, `voucher_line.base_rate` / `base_amount`, `voucher::value_lines_in_rupees` and `adjust_in_rupees`, four `*_with_items_in_currency` doors, and every rupee reader asking for the base figures. The named refusal is gone. | this patch |
