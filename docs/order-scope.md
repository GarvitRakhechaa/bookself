# The order and the challan — what F3b is, and what was decided

Stage F's last piece, taken on its own decision. An order is what a shop *asks for*; a delivery
challan is goods that *left the shop* before the bill was written. Neither is money, and that is
the whole design problem: every voucher in this app until now was a set of ledger legs that had
to balance.

The four decisions below were taken before the code, and they are the reason the patch is short:
nothing in the accounting engine learned a new rule, and the stock book learned a filter.

---

## 1. The decisions

| # | Question | Decision | Why |
|---|---|---|---|
| 1 | Are an order and a challan vouchers, or a table of their own? | **Vouchers**, with three new kinds and **no ledger legs** | They need a number, a date, a party, a list, a cancel and a paper — all of which a voucher already has. A second table would have been a second numbering scheme, a second cancel, and a second list to keep in step; the engine now knows two kinds of voucher: money, and documents |
| 2 | Does an order move stock? | **No.** An order is a question, not a movement | "10 bags coming on Tuesday" does not put rice on the shelf. If an order moved stock, the stock summary would disagree with the godown, and a cancelled order would make it worse |
| 3 | Does a challan move stock? | **Yes, the quantity only.** Value, GST and the total stay on the bill | The goods really have left; the money has not been agreed. This is the Tally shape of the transaction, and it keeps GST in one place: the return can only ever read the bill |
| 4 | When the bill is written for a challan, who moves the goods? | **The bill.** The challan is marked with the bill's number (`billed_as`) and stops being a movement | Otherwise the same 2 kg leaves the shelf twice — once on the challan and again on the bill — and the shop's stock is wrong by whatever went out on credit. Handing the movement over also means GSTR-1 Table 12 reads the bill, where the HSN belongs |

### What follows from decision 1

- **Three kinds**: `purchase_order`, `sales_order`, `delivery_challan` (`PO-0001`, `SO-0001`,
  `DC-0001` — their own series, as every voucher type has).
- **The two-legs rule is not weakened for money vouchers.** A sale still needs at least two legs
  that balance; a document may have none, and has no discount, no round-off and no tax. It is
  refused if it is empty: a document with no goods on it is not a document.
- **A document has a party, a money voucher does not.** The vault column `voucher.party` is set
  by documents only; a bill's party is its debtor or creditor leg, and nothing is stored twice.
- **An order does not create a ledger.** Nothing has been bought or sold, so the customer of an
  order is text on the paper, not a master.

### What follows from decisions 3 and 4

- The stock book replays `sale`, `purchase`, `credit_note`, `debit_note` and **an unbilled
  challan**. Orders are never replayed, and a billed challan is not either.
- A challan that leaves the shop short warns, exactly as a sale does — it never refuses.
- `voucher::mark_billed` names the bill on the challan and refuses a second bill, a cancelled
  challan, and a bill number the shop does not have. `voucher::unbilled_challans` is the list the
  shop chases.

## 2. What this patch is, and what is still to come

F3b is four patches, because a scope decision does not become a screen by itself:

| Patch | What it adds | State |
|---|---|---|
| **m49** | schema **v7** (the three kinds, `party`, `billed_as`, one table rebuild), `VoucherType::{is_document, is_order, is_challan, posts_ledger}`, `voucher::document`, `mark_billed`, `unbilled_challans`, the stock filter, the doctor's exemption, and the three names in both languages | **landed** (`b8e585c`) |
| **m50** | the window: an **Orders** tab (order each way) and a **Challans** tab, with the item lines, the numbering, the status and the notes -- `Ctrl+9` | **landed** (`2e0411e`) |
| m51 | one button: an order into a bill or a challan, and a challan into a bill (`mark_billed`), plus a reason for a cancel | **landed** (`736126d`) |
| m52 | the paper: an order and a challan print on the same three papers a bill does (A4, 58 mm roll, text copy), and the record in `docs/progress.md` | **landed** (`bf17494`), shipped in `0.9.0` |

## 3. What this will not do

- **No inward challan.** Goods arriving from a supplier without a bill ("receipt note") is the
  mirror of the challan and is not built; a shop that needs it should post a purchase bill.
- **No order status beyond "billed" or not.** There is no partial billing, no quantity delivered
  meter, no reminder. A challan is billed or it is waiting.
- **No price on a challan's value.** A challan carries quantities and rates so the shop can see
  what it sent, but the money is the bill's, and no tax is computed anywhere on either document.
- **No amendment chain.** A wrong order is cancelled with a reason, like every other voucher.
