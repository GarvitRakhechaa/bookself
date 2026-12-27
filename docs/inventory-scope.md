# Inventory — what was decided, and what is built

Stage F3. The scope was signed off before any code, the way the returns were. This is the
record of the five decisions, and of how far along the stage is.

---

## 1. The design rule the whole stage rests on

**Stock is a parallel book, not a set of ledger entries.** Selling ten boxes will not post a
cost of goods sold journal; it moves a quantity in a *stock* book, the way Tally keeps stock
accounts beside the accounting books. Three reasons:

1. The double-entry engine stays what it is -- one write path, one balance rule -- and
   inventory adds quantities it never has to trust for a balance.
2. A shop that does not want inventory keeps using the books untouched: an item is optional,
   and a voucher with no lines is still a valid voucher.
3. A stock value is an estimate an accountant may want to overrule. Posting it silently into
   the ledgers would be the machine writing into the books, which this app does not do.

## 2. The five decisions, as agreed

| # | Decision | What the code does |
|---|---|---|
| 1 | **Weighted average** valuation | one average cost per item, moved on every inward entry; FIFO's lot table and per-lot consumption are not built, and LIFO is never built (Indian accounting standards do not allow it) |
| 2 | **Negative stock is allowed**, with a note | a shop sells before the purchase bill is entered; while an item is negative its average cost is left alone, and the stock report says the value is not trustworthy until it turns positive |
| 3 | **Orders get their own stage (F3b)** | purchase and sales orders are documents with numbers, statuses and partial fulfilment; they are worth nothing before items exist |
| 4 | **One store**, no godowns | a `godown` column can be added later without touching what is built now |
| 5 | **Closing stock is shown, not posted** | the balance sheet gains a computed closing-stock row, labelled as computed; no journal is written |

## 3. Units, both exact

* **quantity** in milli-units (`qty × 1000`): 2.5 kg is `2500`, 12 pieces is `12000`;
* **rate** in paise per whole unit, like every other amount.

`items::value_of` turns the two into paise with half-up rounding, the same rule the odd-paisa
tax split uses, so a stock value cannot drift from the money by a paisa a line.

## 4. What is in (m35)

* **schema v4** — `item` and `voucher_line`, created by `schema.sql` so an older books file
  gains them on open; `db::migrate` stamps the version and has a place for a future backfill.
  A test winds a file back to v3 and proves it carries forward.
* **the item master** (`crates/bookself-core/src/items.rs`): create, rename, retire, delete;
  the guards a master needs (a name, 4/6/8-digit HSN, a rate off the slab list, a
  non-negative opening stock, no duplicate names however they are capitalised) and the
  guard a piece of history needs (**an item that has moved stock cannot be deleted, only
  retired**).
* `voucher::GST_RATES_BP` is now one list with three users: the tax rounding, the item
  master's validation, and `gstr1::rate_for` recovering the rate that was charged.

## 4a. What is in (m36)

* **item lines on the posting path** (`crates/bookself-core/src/stock.rs`). `sale`,
  `purchase`, `credit_note` and `debit_note` each gained a `_with_items` twin; the old
  signatures are thin wrappers that pass no lines, so nothing that already worked changed
  behaviour. A voucher with lines writes them into `voucher_line` **in the same
  transaction** as its ledger entries: either the header, the entries and the lines are
  all there, or none of them are.
* **the invariant.** The lines add up to the voucher's taxable value, or the post is
  refused with both figures in the message. This is a check, not a note: a stock book that
  disagrees with the ledger by a paisa a bill is worse than no stock book.
* **the lines are signed by the voucher, not by the caller.** A caller always writes a
  positive quantity; a sale stores it negative (goods out), a purchase positive, a credit
  note positive (a sales return comes back) and a debit note negative. Amounts are always
  positive paise, rounded half-up by `items::value_of`.
* **the stock book is a replay, never a cache.** `stock::position` and `stock::positions`
  walk the live item lines in `(date, voucher, position)` order from the item's opening
  stock and compute the closing quantity and value. A cancelled voucher is simply not in
  the walk, so cancelling puts the goods back with no compensating entry anywhere.
* **moving weighted average**, in integer paise: an inward line adds its own value, an
  outward line leaves at the average of the shelf. A line that crosses zero only carries
  value for the part that stays above it, and while the shelf is short the value is zero
  -- which is the negative-stock decision below, made concrete.
* **`shortfalls`** turns the negative-stock decision into a note on the post: "Rice is
  short by 3 pcs -- the stock is allowed to go negative and will be filled by the next
  purchase". The bill is never refused; the shopkeeper is told.

## 4b. What is in (m37)

* **`reports::stock_summary`** — the shelf in one page. One row per item: name, unit, HSN,
  GST rate, opening, in, out, closing quantity, the closing value in paise and the average
  rate that value implies, with the total value and a count of the items that are short.
  `active_only` hides retired items from the screen without hiding their history.
* **`reports::item_ledger`** — one item over a period: the opening quantity and value as
  the item stood *before* the period, one row per move with the balance running after it,
  and the closing line. The sheet adds up by hand, opening + in - out = closing, and the
  value column is not a second calculation: it is the same average carried forward.
* **one rule, one place.** `stock::Stepper` is now the valuation rule itself.
  `stock::position` replays with it and the item ledger walks with it, so the two reports
  and the summary cannot compute the same figure three different ways.
* **`stock::movements`** hands back an item's live moves with the voucher that made them --
  the same walk, line by line, which is all the item ledger reads.
* **exports**: `export::stock_summary_csv` / `_json` and `export::item_ledger_csv` /
  `_json`, following the house rule -- CSV in plain decimal rupees a spreadsheet can add
  up, JSON in integer paise. They deliberately do **not** join `ReportKind` yet: the stock
  screen (m38) is where the picker learns about them.

## 4c. What is in (m38)

* **the Items screen** (`crates/bookself-app/src/items.rs`): add, edit, retire and delete an
  item without leaving the window, with the GST rate picked off the engine's slab list
  instead of typed. Retire is the button that matters: the engine refuses to delete an item
  that has moved stock, and the window shows that refusal rather than hiding the button.
* **the shelf underneath it**: closing quantity, the rate it implies, the total stock value
  and how many items are short -- all read from `stock::positions` on the reload, never per
  frame.
* **`items::parse_quantity`** in the engine: `"2.5"` becomes 2500 milli-units, at most three
  decimals, a fourth refused rather than rounded away. The screen parses nothing itself.
* **eleven report kinds**: `ReportKind::StockSummary` and `ReportKind::ItemLedger` join the
  picker, so both stock reports are read on screen and exported like every other report.
  `ReportRequest` gained `item`, and a missing item is a validation error, exactly the way a
  missing ledger is for the ledger statement.
* **thirty-eight strings** in both tables, so the screen reads in Hindi too.

## 5. What is still to come

1. **m38b — items on a bill**: a line editor in the sale and purchase forms -- pick the
   item, type the quantity and the rate, watch the taxable value add up, and the invariant
   (the lines add up to the taxable value) enforced by the engine before anything posts.
   The stock book has been ready for this since m36; the form is what is missing.
2. **m39 — HSN into GSTR-1**: Table 12, the table `docs/gstr1-scope.md` had to leave out.
3. **m40 — release `0.7.0`.**

**F3b (orders)** comes after that, on its own sign-off.
