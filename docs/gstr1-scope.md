# GSTR-1 and GSTR-3B — what is built, and what was decided

Stage F2. The scope was signed off before any code: the six decisions below were agreed, so
what follows is the record of them, not a set of questions.

The app **never sends anything**. It writes a file; the bookkeeper uploads it to the portal.
`bookself-core` stays network-free (CI enforces that), so this is a printer, not a filer.

---

## 1. What the books already carry

| A return needs | Where it is |
|---|---|
| Your GSTIN | `Company.gstin` |
| Your state code | `Company.state_code` |
| Buyer's GSTIN | `Ledger.gstin` (party ledger) |
| Place of supply | `Ledger.state_code` (party) |
| Invoice number, date | `Voucher.number` (`SAL-0001`), `Voucher.date` |
| Invoice value | voucher total (party ledger debit) |
| Taxable value, rate | sale amount and rate -> tax legs; the rate is recovered by reproducing the legs |
| CGST / SGST / IGST split | tax ledger legs (`CGST Output`, `IGST Output`, …) |
| Cancelled invoices | `Voucher.cancelled_at` — excluded from every table, counted in Table 13 |
| Credit / debit notes | `VoucherType::CreditNote` / `DebitNote` |

## 2. The six decisions, as agreed

| # | Decision | What the code does |
|---|---|---|
| 1 | **Monthly only**, no QRMP | `Period` is one calendar month; `fp` = `MMYYYY`; both `2026-12` and `122026` are read |
| 2 | **Match the offline tool's JSON** | `SCHEMA_VERSION = "GSTR1_1.1"`, portal keys, `invoice dates DD-MM-YYYY` |
| 3 | **Credit notes don't need the original invoice** | Table 9B carries `nt_num`, `nt_dt`, `val`, `pos` and the items; `oinum` is omitted. A note to an unregistered buyer has no place in 9B, so it comes off Table 7 at the rate it was charged at — which keeps the totals matching the books |
| 4 | **0% is exempt** | a 0% sale is Table 8 in GSTR-1 and Table 3.1(c) in 3B, never a 0% row in Table 7 |
| 5 | **Reverse charge out of scope** | `rchrg: "N"` everywhere; 3.1(d) is left blank and the worksheet says so |
| 6 | **Paisa for paisa, no rupee rounding** | every amount is written from the paise; the self-check compares to the paisa |

Amendments (9A), exports (6A), advances (11A), TDS/TCS and e-invoice IRNs stay out: the
books cannot express them, and a table invented from nothing is worse than a table left out.

## 3. Tables covered

**GSTR-1** (`crates/bookself-core/src/gstr1.rs`)

- **4A** B2B invoices, one row per invoice per rate (`ctin`, `inum`, `idt`, `val`, `pos`,
  `rchrg`, `inv_typ: "R"`, `itms[0].itm_det`).
- **5A** B2C large: inter-state, unregistered, invoice value above ₹2,50,000 with tax.
- **7** B2C small: everything else unregistered, aggregated by supply type, state and rate.
- **9B** credit notes against registered buyers.
- **8** nil rated and exempt: the month's 0% supplies.
- **12** the HSN-wise summary (`crates/bookself-core/src/hsn.rs`): one row per HSN code,
  unit and rate, with the quantity, the taxable value and the tax. Built from the item
  lines, never from a bill's total; a bill with no lines is counted and named in the notes.
- **13** documents issued: the invoice series, its `from`/`to`, how many, how many cancelled.

**GSTR-3B** (`crates/bookself-core/src/gstr3b.rs`) — a worksheet, not an upload: the portal
form has no JSON worth matching.

- **3.1(a)** outward taxable supplies, rate by rate.
- **3.1(c)** nil rated and exempt.
- **3.2** inter-state supplies to unregistered buyers, state by state.
- **4A(5)** all other ITC: the month's purchase tax legs, less debit notes.
- 4B, 5, 6.1, interest and late fee: **blank, and said so in the notes**.

## 4. The self-check

Both modules re-add what they are about to write and compare it with the reports the app
already has for the same month:

- GSTR-1: output tax in the file == `reports::gst_summary().total_output`.
- GSTR-3B: 3.1(a) == `total_output`, and 4A(5) == `total_input`.

A disagreement stops the export and shows both numbers. A month with nothing taxable skips
the check (there is nothing to compare), which is why an empty month exports an empty file
instead of an error.

## 5. What is deliberately absent

- **Nothing on Table 12 by hand.** The table is exactly what the item lines say; it cannot
  be edited, and a bill that was never itemised is reported as a gap rather than estimated.
- **Amendments, exports, advances, reverse charge, TDS/TCS, IRN.**
- **A screen.** The engine is done; the Reports screen and the Hindi strings are the next
  patch. Until then these are library calls, not buttons.

## 6. Where the tests are

Thirty-six of them: seventeen for GSTR-1 in the module (period arithmetic, each table, the
cancellation rule, the JSON keys, escaping, the CSV shape, the GSTIN refusal, and the
self-check catching a journal that moved a tax ledger), nine for 3B (rate-wise outward, ITC,
debit and credit notes, 3.2, nil, the worksheet's refusal, the CSV, an empty month), and
ten for Table 12 in `crates/bookself-core/tests/gstr1_hsn.rs` (a month of itemised bills,
one code across two bills, one code at two rates, a credit note taking goods back out, a
purchase never reaching the table, the UQC mapping, a bill with no lines named in the note,
an item with no HSN code flagged rather than hidden, and the table travelling inside the
JSON and the CSV).
