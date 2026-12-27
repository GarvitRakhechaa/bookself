# Recurring vouchers — scope

The rent, the milk bill, the accountant's cheque, the monthly interest. A shop types the same
six vouchers every month, and every month it types them slightly differently by mistake. A
**recurring voucher** is that voucher, written down once: a template that holds the ledgers,
the amount, the cadence and the date it next falls due, and posts the real voucher when the
date arrives.

This file records the decisions the way `docs/bill-scope.md` and `docs/egui-migration.md` do —
what was chosen, what was not, and why.

## What a template holds

| Field | Why it is there |
| --- | --- |
| **label** | "Shop rent". The shop's own words; it never reaches a customer's bill. |
| **voucher type** | One of the six money vouchers (see D2). |
| **first ledger** | The party of a sale or purchase; the **credited** account of a transfer; the **debited** account of a journal. |
| **second ledger** | The other leg of a transfer or journal. Empty for goods, which have a rate instead. |
| **state code** | Place of supply, for a sale. `None` means the shop's own state, as on the sale form. |
| **rate (bp)** | The GST rate, in basis points, for a sale or purchase. Forced to zero on a two-leg voucher. |
| **amount** | Paise, positive. What the template posts each time it comes round. |
| **narration** | Prints on the voucher. Empty means the label is used, so a voucher is never silent. |
| **every (days)** | The cadence, in whole days (see D3). |
| **next due** | The ISO date it is next due. The only date the template owns. |
| **last posted, last voucher** | What it made last time, so the shopkeeper can find it in the day book. |

## The nine decisions

**D1 — A template, not a nightly job.** Nothing posts itself. `recurring::post_due` is called
from the window, by a shopkeeper who pressed a button, and it returns what it posted and what
it refused. The alternative — a scheduler inside the app, or worse, one that fires on start —
was rejected on the same grounds the bank statement reader posts nothing at all: a books
file that invented vouchers while nobody was looking is a books file nobody can defend to an
auditor. There is no `std::thread`, no timer and no `spawn` anywhere in this module.

**D2 — The six money vouchers, and nothing else.** Sale, purchase, receipt, payment, contra,
journal. A **document** (order, challan) is not a habit: an order is a thing you asked for
once. A **credit or debit note** is a correction to one particular bill, and it is the bill
that repeats, not the correction. Both are refused by name in `create`.

**D3 — The cadence is whole days, and a month is thirty of them.** `every_days` is an integer,
1 to 366. "Monthly" is 30, "quarterly" is 90, "yearly" is 366 (the leap year is why it is not
365: a rent set on 5 April must land on 5 April again, and 365 days would walk it back a day
every four years). The alternative — a `monthly` flag that jumps to the same day of the next
month — needs a day-of-month rule for the 31st, which is where calendar code goes wrong. The
cost is honest and small: a 30-day rent drifts a day or two across a year; a shop that needs
the 5th exactly pauses the template and re-dates it, or sets 366 for an annual one.

**D4 — A missed month posts once, not five times.** If a template is three months behind,
posting it lands it on the first future date and posts **one** voucher. Five catch-up vouchers
is what an accountant has to find and reverse; one voucher for the current period is what a shop
actually does after a holiday. The step is bounded (10,000 iterations), so a corrupted date
cannot spin forever.

**D5 — The engine posts it.** `recurring.rs` contains **no arithmetic**: no tax split, no
round-off, no paisa. It builds the same `SaleInput` / `PurchaseInput` / `TransferInput` /
`JournalInput` the entry form builds and hands them to `voucher::sale`, `voucher::purchase`,
`voucher::receipt`, `voucher::payment`, `voucher::contra`, `voucher::journal`. Everything the
app already guarantees therefore holds for a recurring voucher without a second implementation:
the two-legs rule, the number series, the GST split with the odd paisa to SGST, the round-off to
the Round Off ledger, the financial-year guard, and the audit trail. A sale from a template
rounds off like a bill and takes no discount, because a shop's repeating sale is a bill.

**D6 — Ledgers are held by name.** Not by id, not by a foreign key. A ledger that is renamed is
renamed, and a template that pointed at an id would either break or, worse, stay silently
attached to whatever the id became. A name that does not exist is refused by the engine when the
template posts, and the refusal is shown (D8) — which is the same message the form would show.

**D7 — One voucher per press.** `post_due(date)` posts each due template once and moves its
date past `date`, so a second press on the same day posts nothing more. There is no "post all
history" button: the history is what the shopkeeper already has.

**D8 — A refusal is per template, never for the batch.** One template pointing at a ledger that
was renamed must not stop the other five. `PostedDue` returns `posted` and `refused`, each with the
label, and a refused template **keeps its date** so the shopkeeper can fix it and press again.
This is the same shape as the doctor's exceptions: name the problem, do not swallow it.

**D9 — Deleting a template keeps its vouchers.** They are in the books; the books keep their
own. Pausing a template keeps its date and its history, so "stop the rent for two months" is one
flag, not a re-entry.

## What is not here

- **Item lines on a recurring sale or purchase.** The template posts at ledger level, so a
  repeating bill carries value and GST but **no HSN rows**, and Table 12 of the return has
  nothing for it. A shop that needs the detail on a repeating bill posts that one from the sale
  form. Adding lines to the template is the obvious next patch if it is asked for.
- **The Nth of every month.** See D3.
- **A background scheduler.** See D1.
- **Templates for documents and notes.** See D2.
- **Multi-currency.** A template posts in the book's currency, like everything else.

## Where it stands

Schema **v8** adds `recurring` (one new table, one index, no rebuild; an older books file gains
it on open and nothing is backfilled). Eight tests: seven in `recurring.rs` — validation, the
refusal of a document, due-ness, posting through the engine, the single catch-up, the
per-template refusal, and pause/delete — and one in `dates.rs` for `add_days` across month ends
and a leap day.

## The screen

`crates/bookself-app/src/recurring.rs`, reached from the **Recurring** tab in the nav bar. It
shows every template -- due first, then by label -- with its type, its ledgers, its amount, its
cadence, its next date and the voucher it made last time, and it offers four things:

* **Post what is due.** One press, `recurring::post_due` with today's date. The line above the
  table says what happened (*"Posted 2 voucher(s), nothing refused"*), and every template the
  engine refused is listed underneath with the engine's own reason, so a renamed ledger is
  visible in the window rather than swallowed.
* **Pause / Resume**, which sets `is_active` and keeps the date and the history.
* **Delete**, which removes the template and keeps the vouchers it posted.
* **New template**, a form with the name, the type (the six money vouchers only), the first
  ledger -- and the second when the type is two-legged -- the amount, the cadence in days, the
  date it is first due and a narration.

The screen adds **no rule of its own**: a blank amount parses to zero and the engine refuses it
by name, a cadence of 400 days is refused by the engine, and a date outside the financial year
is refused when the template posts. There is no keyboard shortcut: the tab is the way in.
