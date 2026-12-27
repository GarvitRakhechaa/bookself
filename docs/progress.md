# Progress

A scoreboard, not a promise. Every line is one patch; a patch is done when it applied
clean, the tests are green, and the thing is visible in the window.

**Last updated:** 2026-12-26 · **main:** `cea15f9` · **tag:** `v0.3.0` · **tests:** 138

```
MVP      [##########] 11 / 11   done
Polish   [##########]  4 / 4    done
Stage A  [###.......]  1 / 3    registers done, cash/bank book and group summary next
Stage B  [..........]  0 / 2
Stage C  [..........]  0 / 2
Stage D  [..........]  0 / 3
Stage E  [..........]  0 / 2
Stage F  [..........]  0 / 4    every one of these needs a decision, not code
---------------------------------------------------------------
OVERALL  16 / 31 milestones   52%     15 patches left, 4 of them gated on a decision
```

## Phase 0 - the MVP (11 / 11)

- [x] Company setup: name, GSTIN, state code, financial year start, seeded chart of accounts
- [x] Multi-company: create, switch, one file per set of books
- [x] Ledger masters: add, rename, change group, delete guards, opening balances
- [x] Sale and purchase with GST: CGST/SGST/IGST, 0/5/12/18/28 percent, odd paisa to SGST
- [x] Payment, receipt, contra, journal with the two-legs rule
- [x] Live Dr/Cr preview before posting, and the next number shown but not burned
- [x] Cancel a voucher with a reason; reports stop counting it, the audit trail keeps it
- [x] Six reports: trial balance, day book, ledger statement, P&L, balance sheet, GST summary
- [x] CSV and JSON export of every report
- [x] Backup, restore, auto-backup on start, and the doctor's five checks
- [x] Settings, crash log, and the per-user Windows installer

## Phase 1 - polish after the MVP (4 / 4)

- [x] Usability pass: year-so-far report defaults, voucher search, remembered window size
- [x] Docs pass: `getting-started.md` covers the app, not just the engine; README run command
- [x] `tally-parity.md`: every Gateway screen matched, with an honest cost per gap
- [x] This scoreboard

## Stage A - the shape of Tally, cheaply (1 / 3)

- [x] **Registers.** A register picker on the voucher list (sale, purchase, payment,
      receipt, contra, journal, credit note, debit note). The engine filters by type, so
      the title reads "Sale register" and the count and total are that register's own.
- [ ] **Cash / bank book.** A picker over the cash and bank ledgers: pick one, read its
      statement for the range, with the opening and closing balance.
- [ ] **Group summary.** The trial balance rolled up to its groups, with a drill-down to
      the ledgers inside a group.

## Stage B - dashboard and exceptions (0 / 2)

- [ ] **Dashboard.** Today's sales, cash in hand, bank balance, GST payable as cards.
      All four figures already exist in `reports::snapshot`.
- [ ] **Exception reports.** The doctor's checks on screen, each pointing at the voucher
      it is worried about.

## Stage C - the notes actually work (0 / 2)

- [ ] `voucher::credit_note` and `voucher::debit_note` with tests (the sale and purchase
      rules, reversed). The types already exist; there is no posting function yet.
- [ ] Credit note and debit note entry forms, and their registers show something.

## Stage D - more reports (0 / 3)

- [ ] Ratio analysis
- [ ] Cash flow
- [ ] Funds flow

## Stage E - moving data in and out (0 / 2)

- [ ] Masters and transactions as JSON, out.
- [ ] Masters and transactions as JSON, in, validated by the engine.

## Stage F - decisions, not code (0 / 4)

- [ ] **Hindi UI** (1-2 patches). The string table is ready; the ASCII test has to become
      language-aware first.
- [ ] **GSTR-1 / GSTR-3B** (3-4 patches). Out of the beta on purpose; needs statutory
      sign-off.
- [ ] **Inventory and order documents** (4-6 patches). A subsystem: stock ledgers, order
      and delivery documents, a valuation method.
- [ ] **Bank statement and AI invoice import** (5+ patches). Needs a paid OCR/LLM service,
      and an answer to where a shop's invoices may be sent.

## How this file gets updated

When a patch lands: tick its line, bump the two numbers in the box at the top, add the
new patch name to the "last updated" line. Nothing else in this file is allowed to
drift from `CHANGELOG.md` -- if the changelog says something shipped, it is ticked here.
