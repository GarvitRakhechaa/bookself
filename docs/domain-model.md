# Domain model

The accounting rules Bookself implements, in the order you meet them.

## 1. Accounts: groups and ledgers

A **ledger** is a named account (Cash, Ram Traders, Rent). Every ledger belongs to
**exactly one group**, and every group has a **nature**:

| Nature | Groups in the standard chart | Normal balance |
|---|---|---|
| `asset` | Fixed Assets, Investments, Current Assets → Cash-in-Hand, Bank Accounts, Sundry Debtors, Stock-in-Hand, Loans & Advances | Debit |
| `expense` | Purchase Accounts, Direct Expenses, Indirect Expenses | Debit |
| `liability` | Loans (Liability), Current Liabilities → Duties & Taxes, Provisions, Sundry Creditors, Bank OD A/c | Credit |
| `equity` | Capital Account | Credit |
| `income` | Sales Accounts, Direct Incomes, Indirect Incomes | Credit |

The nature is what makes reports readable: `balance_sheet` shows assets and
(liabilities + equity); `profit_and_loss` shows income and expenses. The reports
never guess from the group *name* — they use `nature`.

**Balance sign convention:** a ledger's net is stored/derived as
`opening + debits - credits`. Positive = debit balance, negative = credit balance.
This one rule means no report ever needs to know "which side this ledger is on".

## 2. Vouchers: the only way to move a balance

A voucher is a dated, numbered document with **two or more lines**. Each line is
`(ledger, side, amount)` with `amount > 0`.

Rules enforced at write time (`voucher::insert` in `crates/bookself-core`):

1. At least two lines.
2. `sum(debit) == sum(credit)` — exact paise equality, no tolerance.
3. Amounts are positive integers in paise.
4. The same ledger cannot appear twice on the same side.
5. The date must be valid ISO and inside the company's financial year.
6. Voucher numbers are unique per (company, type).

Nothing is written unless all six pass. Posting is a single transaction, so a
failure never leaves a half-written voucher (there is a test for exactly this: `unbalanced_voucher_is_rejected_and_nothing_is_written`).

### Voucher types and their typical shape

| Type | Prefix | Typical lines |
|---|---|---|
| Sale | `SAL` | Party **Dr** total; Sales **Cr** taxable; CGST/SGST/IGST Output **Cr** |
| Purchase | `PUR` | Purchase **Dr** taxable; CGST/SGST/IGST Input **Dr**; Supplier **Cr** total |
| Payment | `PMT` | source **Cr**, destination **Dr** |
| Receipt | `RCT` | source **Cr**, destination **Dr** |
| Contra | `CTR` | source **Cr**, destination **Dr** (cash ↔ bank) |
| Journal | `JRN` | one **Dr**, one **Cr** (adjustments) |
| Credit/Debit note | `CRN`/`DBN` | via `voucher post --json` |

### The transfer rule

Money moving from A to B is always: **A credit, B debit.**

```
payment  --from Bank --to "Shyam Supplies"   →  Bank Cr, Shyam Supplies Dr
receipt  --from "Ram Traders" --to Bank      →  Ram Traders Cr, Bank Dr
contra   --from Cash --to Bank               →  Cash Cr, Bank Dr
```

If a report looks wrong, check this first: the "from" account is the one losing money.

## 3. GST handling

GST is modelled as **separate ledgers**, not a field on the voucher: `CGST Output`,
`SGST Output`, `IGST Output` (liability) and `CGST Input`, `SGST Input`, `IGST Input`
(liability with a debit balance).

When you post `--gst-rate 18`:

```
tax = round(taxable × rate / 100)          # half-up at the paisa
intra-state (company state == buyer state):
    CGST = tax // 2 ;  SGST = tax - CGST   # odd paisa goes to SGST, never lost
inter-state:
    IGST = tax
```

**Intra vs inter** is decided by the company's `state_code` vs the buyer's
(`--pos`, else the party ledger's `state_code`). If either is missing, Bookself
assumes intra-state and **prints a warning** — it does not guess silently.

`report gst` then compares output tax credits against input tax debits:

```
net payable = total output − total input      # negative = credit carried forward
```

Limitations (v0.1): no reverse charge, no exempt/nil-rated supplies, no HSN
summaries, no GSTR-1/GSTR-3B export, no cess. See the roadmap.

## 4. Financial year

Indian FY: **1 April → 31 March**. The company stores its FY start; a voucher
dated outside it is rejected rather than silently corrupting the year. To keep
books for another year, create a company with that `--fy-start`.

Consequences worth knowing:

- Balance-sheet "profit for the period" is computed from FY start to the as-of date.
  There is no year-end closing entry yet (planned), so a company that spans years
  should use one database/company per FY, carrying balances forward as opening balances.

## 5. Money

Amounts are `int` paise everywhere — models, services, database, JSON export.
User input is parsed with `Decimal` and rounded half-up at the paisa
(`money::parse_amount`). Formatting uses Indian digit grouping: `12,34,567.89`.

Why it matters: with floats, `0.1 + 0.2 != 0.3`, GST splits lose paise, and a trial
balance that should tally by ₹0.00 fails by ₹0.01. There is a test for that too.

## 6. Reports and their invariants

| Report | Reads | Invariant |
|---|---|---|
| Trial balance | net of every ledger | Σ debit balances == Σ credit balances |
| Ledger statement | one ledger's entries | opening + Σ dr − Σ cr == closing |
| Day book | vouchers on a date | every voucher balances |
| P&L | income/expense movement in period | profit == Σ income − Σ expenses |
| Balance sheet | assets vs (liabilities + equity) + profit | assets == other side |
| GST summary | Duties & Taxes ledgers | net payable == output − input |

If trial balance does not tally, the bug is in posting, not reporting — report it.
