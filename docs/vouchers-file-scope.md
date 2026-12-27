# The vouchers file — scope

`bookself.masters` carries a shop's **vocabulary**: the chart, the ledgers and the items.
`bookself.vouchers` carries what the shop **did** with it. Together they are the second install
that a shop can be rebuilt on, and this file records the decisions the way
`docs/recurring-scope.md` and `docs/bill-scope.md` do.

## What the file holds

Per voucher: its type, number, date and narration; its **ledger legs** by name with their side
and amount; its **item lines** by item name with a positive quantity, a rate and what the line
is worth; the bill's discount and round-off; and — when it was cancelled — when and why.

Company block: the same one the masters carry (name, GSTIN, state code, financial year start,
base currency), because a date is read against the year it belongs to.

Oldest first, and by row inside a date, so the file reads like a day book and two exports of
the same books are the same bytes.

## The seven decisions

**D1 — The legs are the legs.** A voucher goes out with the legs it was posted with, and comes
back through `voucher::replay`, which **re-derives nothing**: no GST is recomputed, no round-off
is re-guessed, no discount is re-applied. A sale of 1,000 on the old machine is a sale of 1,000
on the new one. The alternative — exporting the *inputs* (`taxable`, rate, discount) and letting
the other install post them again — would silently change history the day a rate table or a
rounding rule changed.

**D2 — Documents are reported, not carried.** An order and a delivery challan hold **no money**
and are paper in flight. Leaving them behind cannot change a single rupee of the books, and
carrying them would mean carrying a challan that a bill already took over — the one thing the
stock book must never do twice (`docs/order-scope.md`, decision 4). The import counts them and
says so out loud: *"2 documents left behind (paper in flight)"*.

**D3 — A cancelled voucher arrives cancelled.** Posted first, then cancelled with the reason the
file gives (a blank reason becomes "cancelled in the source books"). The audit trail is part of
the books: a migration that quietly dropped it would be lying about the shop's history. It also
keeps the number series honest, because a cancelled voucher still holds its number.

**D4 — Empty books only.** The same rule the masters have, and for the same reason: a number
means what it means because nothing else has it. A shop moving to a new install has empty
books; **merging two sets of books** needs a decision this patch does not take — two shops'
`SAL-0001` are not the same voucher and renumbering one side is a judgement call, not a format.

**D5 — Names, never ids; quantities unsigned.** A ledger or an item is a name. A quantity on
the file is always positive and the voucher type says which way the goods went, exactly as on
the entry form — a signed file would be two ways of saying one thing, and one of them wrong.
Every line's `amount` is checked against quantity × rate on the way in, so a hand-edited file
cannot post a bill whose invoice detail and whose ledger disagree.

**D6 — The discount and the round-off travel as columns, not twice.** `round_off_paise` is also
a ledger leg on the Round Off account. `replay` hands `insert` `Adjust::NONE` (so no second
leg is written) and then sets the two columns from the file, which is what the printed bill
reads. A bill that comes back therefore prints the same discount line it printed before.

**D7 — One transaction, all or nothing.** Every voucher is written inside one transaction: a
refusal half way through leaves the books exactly as they were. That includes a refusal the
engine itself makes — an item that is retired, a ledger the target does not have, a date
outside the financial year.

## How a migration actually runs

**Two files, in this order.** `masters-*.json` first — the chart, the ledgers (including the
party ledgers a bill created on the way) and the items — then `vouchers-*.json`. A voucher
names a ledger and an item; the import does **not** invent them, because an account created
behind the shopkeeper's back is an account nobody balanced. Ask for the vouchers first and the
refusal says so by name: *"sale SAL-0001: ledger \"Ram Traders\" not found. Import this shop's
masters file first."*

The ledger masters screen lists both files in one picker and reads the file's own `format` to
send it to the right engine, so the order is the only thing a person has to remember.

## What is not here

- **Merging two sets of books** (D4).
- **Documents** — orders and challans (D2).
- **Attachments, printed copies, the audit of who cancelled** beyond the reason text.
- **Multi-currency**: a voucher posts in the book's currency, like everything else.
- **A merge of masters is not implied**: import the masters file first, then this one. The
  vouchers import will refuse a ledger or an item that the target does not have, by name.

## Where it stands

`crates/bookself-core/src/vouchers.rs` (`FORMAT = "bookself.vouchers"`, version 1) and
`voucher::replay` / `voucher::adjust_of`. The Ledger masters screen grew an **Export vouchers
(JSON)** button and one picker for both files; the import reads the file's own `format` field
and sends it to the right engine, so nobody has to know which button a downloaded file wants.

Twelve tests: ten in `tests/vouchers_file.rs` (the file's shape, a paisa-for-paisa round trip,
the discount and round-off columns, documents left behind, a cancellation arriving cancelled,
a second import refused, a line that does not add up, a masters file refused, the wrong shop
refused, vouchers before the masters refused by the name they need) and two in the module for
the format sniffer and an unknown voucher type.
