# The parity run

One dataset, entered twice — once in **Bookself**, once in **TallyPrime** — and five reports
compared figure by figure. This is the only way to turn "we think it agrees with Tally" into
"it agrees with Tally", and it needs a person who uses Tally, not a person who writes code.

**Who this is for.** A CA, a tax practitioner, or a shopkeeper who keeps books in Tally. It
takes about two hours and needs no knowledge of Rust, no terminal, and no reading of the
source. Everything they need is on this page.

**What they send back.** Five screenshots (or five CSV/PDF exports), one from each program for
each of the five reports, plus the notes column filled in. That is the whole deliverable.

**What is *not* being asked.** Not an opinion on whether the app is good, not a design review,
not a bug hunt. One question only: *do the two programs print the same numbers for the same
twenty vouchers?*

---

## 1. Set up the same shop in both

| Setting | Value |
|---|---|
| Name | `Parity Traders` |
| GSTIN | `08ABCDE1234F1Z5` |
| State | Rajasthan (state code **08**) |
| Financial year starts | **1 April 2026** |
| Currency | INR |

Ledgers to create in both programs, in their usual groups:

| Ledger | Group | Opening |
|---|---|---|
| Cash | Cash-in-Hand | 0 |
| Bank | Bank Accounts | 0 |
| Capital | Capital Account | 0 |
| Ram Traders | Sundry Debtors | 0 |
| Kolkata Traders | Sundry Debtors | 0 |
| Mohan Suppliers | Sundry Creditors | 0 |
| Sales A/c | Sales Accounts | 0 |
| Purchase A/c | Purchase Accounts | 0 |
| Rent | Indirect Expenses | 0 |

GST details: Ram Traders is registered in state 08 (`08AAACR1234A1Z2`); Kolkata Traders is
registered in state 19 (`19AAACK5678A1Z9`); Mohan Suppliers is registered in state 08
(`08AAACM9012A1Z4`).

One item, for the two bills that are itemised: **Sugar 1kg**, unit `kg`, HSN `1701`, GST **18%**,
opening quantity **100 kg** at **45.00** per kg, purchased on 2026-04-01.

> In Bookself, the stock item and the opening quantity live on the **Items** screen; in Tally
> they are the stock item's opening balance. If the stock figures refuse to match, say so in
> the notes and carry on — the five reports below are money reports, and a stock difference is
> its own line in the notes.

## 2. Enter the twenty vouchers

Amounts are in rupees. GST is 18% unless the line says otherwise. Enter them **in this order**
so both programs number them the same way.

| # | Date | Voucher | Particulars | Amount | What it is testing |
|---|---|---|---|---|---|
| 1 | 01-04-2026 | Journal | Cash Dr / Capital Cr | 5,00,000.00 | opening capital |
| 2 | 05-04-2026 | Sale | Ram Traders, 10,000 + 18% | 11,800.00 | CGST + SGST split (9% + 9%) |
| 3 | 06-04-2026 | Sale | Kolkata Traders, 20,000 + 18% | 23,600.00 | IGST, because the buyer is in state 19 |
| 4 | 07-04-2026 | Purchase | Mohan Suppliers, 8,000 + 18% | 9,440.00 | input tax |
| 5 | 08-04-2026 | Receipt | Cash Dr / Ram Traders Cr | 11,800.00 | a bill settled in full and on time |
| 6 | 09-04-2026 | Payment | Mohan Suppliers Dr / Bank Cr | 9,440.00 | a bill paid from the bank |
| 7 | 10-04-2026 | Sale | Ram Traders, **5%** rate, 4,000 + 200 | 4,200.00 | a rate that is not 18 |
| 8 | 11-04-2026 | Sale | Ram Traders, 10,000 less **10% discount**, + 18% | 10,620.00 | discount taken off the top, before tax |
| 9 | 12-04-2026 | Purchase | Mohan Suppliers, 2,000 + 18% | 2,360.00 | a second input bill |
| 10 | 13-04-2026 | Contra | Cash Dr / Bank Cr | 1,50,000.00 | cash into the bank — and it must not be a cash flow |
| 11 | 14-04-2026 | Journal | Rent Dr / Cash Cr | 5,000.00 | an expense |
| 12 | 15-04-2026 | Sale | Ram Traders, 3,333.33 + 18% | 3,933.33 | the odd paisa: who gets it |
| 13 | 16-04-2026 | Sale | **itemised**: Sugar 1kg, 10 kg @ 45.00, + 18% | 531.00 | the stock line and Table 12 |
| 14 | 17-04-2026 | Purchase | **itemised**: Sugar 1kg, 20 kg @ 45.00, + 18% | 1,062.00 | goods coming in |
| 15 | 18-04-2026 | Credit Note | against voucher 2, 1,000 + 18% | 1,180.00 | a return from the buyer |
| 16 | 19-04-2026 | Debit Note | against voucher 4, 500 + 18% | 590.00 | a return to the supplier |
| 17 | 20-04-2026 | Sale | Ram Traders, 0% rate, 2,000 | 2,000.00 | nil-rated, and it is not exempt |
| 18 | 21-04-2026 | Sale | Ram Traders, 1,000 + 18% | 1,180.00 | **then delete it in Tally and cancel it in Bookself** |
| 19 | 22-04-2026 | Receipt | Bank Dr / Ram Traders Cr | 4,200.00 | settles voucher 7 |
| 20 | 23-04-2026 | Journal | Cash Dr / Bank Cr | 25,000.00 | a second contra, entered as a journal |

On **voucher 18**: in Tally, delete the voucher (Alt+D on the voucher, or delete it from the Day
Book). In Bookself, press **Cancel** on it and give a reason. Both programs should then print the
same money figures — Bookself simply keeps the line and the reason, which is the difference this
document is not measuring.

## 3. Print the same five reports

In Bookself: **Reports** tab → pick the report → **Export CSV** (or screenshot). In Tally: the
same report from the Gateway, for the period **01-04-2026 to 23-04-2026**.

1. **Trial Balance**
2. **Profit & Loss A/c**
3. **Balance Sheet**
4. **GST Summary** (in Tally: the GST report / GSTR-3B summary for April 2026)
5. **Sales Register** (every sale voucher, with totals)

## 4. The sheet to fill in

Leave "Tally" empty and fill it while the other program is open. The **Expected** column is
deliberately empty: the question is not whether my arithmetic is right, it is whether the two
programs agree.

| # | Figure | Bookself | Tally | Same? | Note |
|---|---|---|---|---|---|
| 1 | Trial balance: total debit | | | | |
| 2 | Trial balance: total credit | | | | |
| 3 | Trial balance: Cash closing | | | | |
| 4 | Trial balance: Bank closing | | | | |
| 5 | Trial balance: Ram Traders closing | | | | |
| 6 | Trial balance: Kolkata Traders closing | | | | |
| 7 | Trial balance: Mohan Suppliers closing | | | | |
| 8 | P&L: Sales (net of notes and the cancelled bill) | | | | |
| 9 | P&L: Purchases | | | | |
| 10 | P&L: Rent | | | | |
| 11 | P&L: net profit | | | | |
| 12 | Balance Sheet: total assets | | | | |
| 13 | Balance Sheet: total liabilities + capital | | | | |
| 14 | GST: CGST output | | | | |
| 15 | GST: SGST output | | | | |
| 16 | GST: IGST output | | | | |
| 17 | GST: CGST input | | | | |
| 18 | GST: SGST input | | | | |
| 19 | GST: IGST input | | | | |
| 20 | GST: net payable | | | | |
| 21 | Sales register: number of vouchers | | | | |
| 22 | Sales register: total | | | | |

## 5. How to read a difference

A difference is only interesting if you can say which of these it is:

* **A bug in Bookself** — the figure is wrong by the engine's own rules too. This is the one we
  want, and it gets a numbered patch.
* **A decision Bookself made** — for example the odd paisa always landing in SGST, a cancelled
  voucher staying in the audit trail, or stock being valued at a moving average. These are
  written down in `docs/`; if Tally does it differently on purpose, the decision stands and the
  doc says why.
* **A difference in the question** — a different date window, a report read "as on" a date, or
  Tally counting a deleted voucher in one view and not another. Worth a line in the notes, not a
  patch.

Every line that is not "same" should end up in one of those three places. What must not happen is
the fourth: "different, nobody knows why".
