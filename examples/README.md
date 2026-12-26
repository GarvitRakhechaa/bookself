# Examples

Sample data and snippets for the Bookself engine. Nothing here writes to your real
books — every example expects a scratch database.

## Multi-line voucher (JSON)

`multiline-salary-voucher.json` shows a three-line salary entry: expense debit, TDS
payable credit, bank credit. The shape matches what the desktop "advanced voucher"
screen will send to the engine:

```json
{
  "type": "journal",
  "date": "2026-04-30",
  "narration": "April salary, TDS withheld",
  "entries": [
    { "ledger": "Salary", "side": "debit", "amount": "45000" },
    { "ledger": "TDS Payable", "side": "credit", "amount": "5000" },
    { "ledger": "Bank", "side": "credit", "amount": "40000" }
  ]
}
```

Amounts are rupee strings in JSON so a human can read them; the engine converts to paise
with `money::parse_amount` and rejects anything that does not balance.

## Running it today (Phase 1: engine only)

Rust snippet that posts the same voucher:

```rust
use bookself_core::{ledger, money, voucher, VoucherType, Side};

ledger::create(&conn, company.id, &ledger::NewLedger::new("Salary", "Indirect Expenses"))?;
ledger::create(&conn, company.id, &ledger::NewLedger::new("TDS Payable", "Duties & Taxes"))?;

voucher::post_lines(
    &conn, &company, VoucherType::Journal,
    Some("2026-04-30"), "April salary, TDS withheld", None,
    &[
        voucher::LineInput { ledger: "Salary",      side: Side::Debit,  amount: money::parse_amount("45000")? },
        voucher::LineInput { ledger: "TDS Payable", side: Side::Credit, amount: money::parse_amount("5000")? },
        voucher::LineInput { ledger: "Bank",        side: Side::Credit, amount: money::parse_amount("40000")? },
    ],
)?;
```

`post_lines` rejects the voucher unless debits and credits match exactly.

## Note on dates

A voucher date must fall inside the company's financial year (1 April → 31 March by
default). Create the company with the matching `fiscal_year_start`, or the post is
rejected with a message naming the valid range.
