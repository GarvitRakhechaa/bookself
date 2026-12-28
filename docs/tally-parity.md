# Tally parity plan

What TallyPrime shows in its Gateway, what Bookself already does, and what each missing
item actually costs. Written for deciding what to build next, not for marketing -- and
**re-read against the code on 2026-12-28, at 0.11.0**, because a table that flatters the app
is worse than no table.

Status key: **have** (works today) · **cheap** (a view over data we already have) ·
**medium** (a new engine function with tests) · **big** (a new subsystem) ·
**out of scope** (deliberately not in the beta, needs a decision).

## What is verified, and what this table is not

Two different claims live in the table below, and they are worth keeping apart:

* **"have"** means the thing exists in the code, and the figures it prints are pinned by tests
  that do the arithmetic by hand (`tests/reports.rs` and its neighbours: 411 engine tests).
  That is a claim that **this app agrees with itself**, and it is checked on every push, on
  every platform.
* **parity** -- that a running TallyPrime, given the same twenty vouchers, prints the same
  figures -- has **not been checked by anybody**. Nobody who worked on this has claimed
  otherwise, and this paragraph exists so that the next person cannot assume it.

The gap is not closed by reading Tally's documentation harder; it is closed by a **parity
run**: one dataset entered twice, in both programs, then five reports compared figure by
figure. That run needs somebody who uses Tally, which is a different person from the one who
writes the code, and `docs/parity-run.md` is written for them: the twenty vouchers, the five
reports, and the sheet to write the differences on.

Until that has happened, read every "have" in this file as *"built, and consistent with the
engine's own rules"* -- never as *"identical to Tally"*.

## The screens in the Gateway

| Tally item | What it is | Bookself today | Cost |
|---|---|---|---|
| **Balance Sheet** | Assets vs liabilities | Reports tab | **have** |
| **Profit & Loss A/c** | Income vs expense | Reports tab | **have** |
| **Trial Balance** | Every ledger, Dr/Cr, must tally | Books tab | **have** |
| **Day Book** | All vouchers for a day | Reports tab | **have** |
| **Dashboard** | Counters, cash/bank, profit | the first tab, with the doctor's exceptions beside it | **have** |
| **GST Summary** | Output vs input, net payable | Reports tab | **have** |
| **Ratio Analysis** | Gross margin, net margin, current/quick ratio, debtor and creditor days | a report of its own | **have** |
| **Cash Flow** | Operating, investing and financing sections, opening and closing cash and bank | a report of its own, classified by group | **have** |
| **Funds Flow** | Sources and uses of working capital | a report of its own: long-term accounts, plus the period's profit | **have** |
| **Statutory Reports** | GSTR-1, GSTR-3B, HSN summary | GSTR-1 JSON (all seven tables, Table 12 included), the 3B worksheet, with a self-check | **have** — Table 12 covers only itemised bills, and says so |
| **Exception Reports** | Negative cash, unbalanced vouchers, missing GSTIN | `integrity::doctor` runs 5 checks, and the dashboard shows their failures beside the figures they belong to | **have** |
| **Analysis & Verification** | Same, with detail | the dashboard's exception cards, with the voucher each one points at | **have** |

## Account Books (the sub-menu in your screenshot)

| Tally item | What it is | Bookself today | Cost |
|---|---|---|---|
| **Cash/Bank Book(s)** | A day book restricted to cash and bank ledgers | the ledger statement's "Cash and bank only" box | **have** |
| **Ledger** | Statement for one ledger with running balance | Reports tab (ledger statement) | **have** |
| **Group Summary** | Total per account group | a box on the Books screen, over the trial balance's own rows | **have** |
| **Group Vouchers** | Every voucher touching a group | the **Group vouchers** report: the group and every group under it, one line a voucher, a cancelled one struck through and out of the total | **have** (0.11.0) |
| **Sales / Purchase / Payment / Receipt / Contra / Journal Register** | The voucher list, filtered by type | the register picker on the voucher list, all eight types | **have** |
| **Debit Note / Credit Note Register** | Same for notes | forms and registers both work: the notes tab posts, the register picker lists them | **have** |
| **Bank Reconciliation** | A bank statement lined up against one ledger: what matched, what the bank has, what the books have | the Bank tab: read the CSV, pick the account, reconcile; nothing is posted | **have** |
| **Voucher Clarification** | Tally's "why is this voucher like this" notes | the cancel reason on every cancelled voucher, plus the doctor's detail | **have** (no separate screen) |

## Voucher types in Tally vs Bookself

| Tally voucher type | Bookself | Note |
|---|---|---|
| Sales, Purchase, Payment, Receipt, Contra, Journal | **have** | full forms, GST split, live preview |
| Credit Note, Debit Note | **have** | their own forms, their own number series, their own registers, and the sale/purchase rules run backwards |
| Sales Order, Purchase Order, Delivery Challan | **have** (0.9.0) | a document carries goods and a party and **no money**: its own number series (`SO-`,`PO-`,`DC-`), a challan takes the goods off the shelf, one button turns it into the bill, and it prints on the same three papers a bill does |
| Receipt Note, Rejections In/Out, Stock Journal, Physical Stock, Material In/Out, Job Work In/Out | none | **medium** — the purchase side of the document story, and the stock journal; `docs/order-scope.md` decided not to take them in the first cut |
| Memorandum | **out of scope** | non-accounting memo entries |
| Reversing Journal | none | the **reversing journal**: the entry and its own opposite, the reversal dated the day it is taken back, numbered in its own `RJ-` series, and neither half cancellable on its own | **have** (0.11.0) |
| GST Purchase / GST Sales | **have** | that is what Sale and Purchase do with a GST rate |

## Import / Export (your last screenshots)

| Tally item | Bookself today | Cost |
|---|---|---|
| Export → Reports (Current) | CSV + JSON per report | **have** |
| Export → Masters | a `bookself.masters` JSON document: chart, ledgers, the **stock master**, GSTIN and state codes | **have** |
| Export → Transactions | a `bookself.vouchers` JSON document: every voucher with its ledger legs and item lines **by name**, its discount and round-off, and its cancellation if it has one | **have** |
| Import → Masters | the same document back in, through the engine's rules: empty books only, the same shop, the chart from this build, and the items created by `items::create` so no rate is invented | **have** |
| Import → Transactions | the same document back in, into **empty books of the same shop**, replayed leg for leg through `voucher::replay`; a cancelled voucher arrives cancelled, documents are reported and left behind | **have** |
| Import → GST Returns | none | **out of scope** |
| Import → Bank Statement (CSV) | the Bank tab: the CSV is read through its preamble, matched on amount inside a three-day window, and shown as matched / only in the statement / only in the books. **Nothing is posted** | **have** |
| Import → Bank Statement (PDF) | none | **big** — a PDF is a layout, not data; it needs a rules screen and a decision about guessing |
| Docs by Ira (AI invoice entry) | none | **big** — needs an OCR/LLM service, a cost, and a privacy decision |

## Where this table actually stands

Everything above was written before the work started, and it is kept as written so the plan
can be read against the result. The result, as of **0.9.0**:

- **Stages A, B, C, D and E are done**, and so are the big items of Stage F: Hindi,
  GSTR-1/3B and inventory with orders and delivery challans (`docs/order-scope.md`).
- **Stage E is done**: the masters travel as a document -- chart, ledgers and the stock
  master -- and so do the transactions (`bookself.vouchers`), back in through `voucher::replay`
  into empty books of the same shop (`docs/vouchers-file-scope.md`).
- **One Stage F item is still open and stays open until you decide**: AI invoice import
  costs money per page and asks where a shop's bills may be sent (`docs/progress.md`).
- **Both cheap rows are built.** Group vouchers landed in m80 as the `group_vouchers`
  **report** -- the group and every group under it -- because a "list of things" is a report in
  this build and not a screen; the reversing journal landed in m81 as two vouchers with a link
  between them. Everything else in the tables above is built.

## What I would build, in this order

**Stage A — the shape of Tally, cheaply (2 patches, no new accounting rules)**
1. **Registers**: a type filter on the Vouchers tab (Contra, Payment, Receipt, Sale,
   Purchase, Journal, and the notes once they exist), plus the total per register.
2. **Cash/Bank Book**: a picker over cash and bank ledgers that opens the ledger
   statement for the day, with an opening and a closing figure.
3. **Group Summary**: group totals with a drill-down to the ledgers inside.

**Stage B — dashboard and exceptions (2 patches)**
4. **Dashboard**: cards for today's sales, cash in hand, bank balance, GST payable —
   all four are `reports::snapshot` figures that already exist.
5. **Exception Reports**: the doctor's checks on screen, with the voucher each one
   points at.

**Stage C — the notes actually work (2 patches)**
6. `voucher::credit_note` / `voucher::debit_note` with tests (they reuse the sale and
   purchase rules, reversed), then the entry forms and their registers.

**Stage D — more reports (3 patches)**
7. Ratio Analysis — done. 8. Cash Flow — done. 9. Funds Flow — done. Each was an engine
   function, its tests, and a section in the Reports tab.

**Stage E — moving data in and out (2 patches)**
10. Masters as JSON, out and in: **done** (`bookself.masters`, exported from the Ledgers
    screen and imported back with the engine's rules), and the document now carries the
    **stock master** as well, because a voucher line names an item. Transactions as JSON are
    the remaining half, and it is built: `bookself.vouchers` carries the transactions and
    replays them leg for leg (`docs/vouchers-file-scope.md`).

**Stage F — only with a decision**
11. Hindi UI — done in 0.4: 244 strings in Devanagari, with the font borrowed from the
    machine instead of bundled.
12. GSTR-1/3B — done: `gstr1.rs` and `gstr3b.rs` in the engine, the returns screen in the
    window, decisions recorded in `docs/gstr1-scope.md`.
13. Inventory and orders (4–6 patches) — a subsystem, not a screen.
14. AI invoice import (4+ patches) — external service, cost, privacy. (Bank statements
    now reconcile against a ledger; it is the import that needs the decision.)

## What "MVP" means here

The beta scope (`docs/beta-scope.md`) lists eleven P0 items. All eleven are built:
company setup, multi-company, ledger masters, six voucher types with GST and live
preview, cancel with reason, nine reports, CSV/JSON export, backup/restore/doctor,
settings, a per-user Windows installer, a crash log, bank reconciliation against a ledger,
a Hindi window and inventory and a bill on three papers (A4, a 58 mm roll and a text copy) —
387 tests, tagged `v0.9.0`.

That is a usable MVP for a small trader who keeps books on one machine. Stages A–C add
the parts of Tally a shopkeeper notices first; D–E make it a serious tool; F is a
product decision, not a build decision.
