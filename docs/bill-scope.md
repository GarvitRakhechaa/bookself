# The bill, printed — what is built, and what was decided

Stage G. The scope was signed off before any code, in three questions, and this file is the
record of the answers rather than a set of open ones.

**The app never sends anything and never guesses.** A bill is built from the books — the
voucher, its item lines, the tax legs and the shop's own details — and written to a file the
shopkeeper prints. Nothing on the paper is typed twice.

---

## 1. The three decisions

| # | Question | Decision | Why |
|---|---|---|---|
| 1 | How does the bill reach paper? | **An HTML file in the shop's own browser**, with A4 and thermal stylesheets; the browser's Print / Save-as-PDF does the rest | Devanagari needs text shaping, which a hand-written PDF writer cannot do; the browser has the fonts and the shaping already, and this needs no new dependency |
| 2 | Where do the shop's own details live (address, phone, email, footer)? | **In the books**: four new columns on `company`, schema **v5**, carried forward like v2→v3→v4 | A `.db` carried to another machine must print the same bill; settings next to the window would be lost with the file |
| 3 | What is on the bill by default? | **The full GST bill**: HSN column, quantity, rate, amount, rate-wise tax summary, amount in words | A bill a CA cannot read is not a bill |

Round-off and a bill-level discount were **not** in the first slice: they change what posts,
so they came after the printing worked, in m46 -- and the two papers beyond A4, the roll and
the text copy, in m47. **Five decisions** were taken for them, and they are the reason the
patch is short and the arithmetic is not in the window:

| # | Question | Decision | Why |
|---|---|---|---|
| 4 | Does the total round? | **Yes, to the nearest rupee, always**, the difference going to the **Round Off** ledger | A shop bill ends in whole rupees; the paisa has to sit somewhere an accountant can find it, and a ledger is that place |
| 5 | Where does the discount sit? | **On the bill as a whole**, as a percentage or a figure | "2% off above 10,000" is the discount shops actually give; a per-line discount belongs to the next decision, not this one |
| 6 | Before or after the tax? | **Before**: the taxable value falls and the tax falls with it | That is what a trade discount is, and it is what the return has to report; a discount taken after the tax would leave the GST summary claiming tax on money nobody paid |
| 7 | How does the 58 mm roll print? | **A second HTML file with `@page { size: 58mm auto; }`**, opened in the same browser | The printer's own driver already knows the roll; a thermal driver of ours would be escape codes per brand. Two files also mean the counter printer is configured once, not chosen at every bill |
| 8 | What about a printer nobody has a driver for? | **A plain-text copy**, 32 columns, `Rs` instead of the rupee sign | A kirana shop with a serial printer can send a `.txt` to the share; a bill that cannot be printed at all is the one failure this feature exists to prevent |

## 2. What the bill is made of

| A bill needs | Where it is |
|---|---|
| Shop's name, GSTIN | `Company.name`, `Company.gstin` |
| Shop's address, phone, email | `Company.address` / `phone` / `email` (schema v5) |
| Terms, bank details, a thank-you | `Company.bill_footer` (schema v5) |
| Bill number, date | `Voucher.number`, `Voucher.date` |
| Buyer's name, GSTIN, state | the party ledger (`gstin`, `state_code`) |
| Lines: item, HSN, quantity, rate | `stock::lines_of` + the item master |
| Rate-wise tax | the voucher's tax legs, split by the rates the items were billed at |
| Amount in words | a new `money::words`, Indian numbering: lakh and crore, never million |

## 3. The patch series

| Patch | What it does |
|---|---|
| **m42** | schema v5 and the shop's own details: `company.rs::update_bill_details`, trimmed, validated, carried forward |
| **m43** | the window: a **My shop** tab of its own (not a corner of Settings -- the settings screen is for facts about the machine, not the books), with the four fields, Save, and the engine's refusals shown verbatim |
| **m44** | `money::words` (lakh/crore, "... Only") and `bill::Bill`: one voucher read as the customer's copy — the shop from the file, the buyer and its GSTIN, the goods with HSN and quantity, one rate-wise tax row, the total, and the words. A lump-sum bill prints one line and says it was never itemised; an item taxed at a rate the bill did not charge is named in the notes, never silently corrected |
| **m45** | `bill_html::to_html`: the A4 sheet (labels handed in, so it prints in either language), every typed character escaped, the shopkeeper's warnings on screen only, and **Print bill** on the voucher list writing `exports\bills\<number>-<date>.html` and opening it in the shop's browser. No thermal sheet yet |
| **m46** | schema v6 (`discount_paise`, `round_off_paise`), `voucher::Discount` and `Discount::resolve`, `money::round_to_rupee`, the round-off leg on the **Round Off** ledger, the two figures on `bill::Bill` and on the sheet, Table 12 spreading a bill discount over its HSN rows, and the entry form's percentage-or-rupees field |
| **m47** | the 58 mm roll (`bill_html::to_thermal`, its own file) and the plain-text copy (`bill_html::to_text`, 32 columns, ASCII), the two buttons beside **Print bill**, and `print::write_thermal` / `write_text` |

## 4. What this will not do

- **No PDF writer of our own.** A PDF carries no shaping engine, so a Hindi bill would print
  as broken matras. The browser's *Save as PDF* produces the same file, correctly shaped.
- **No logo.** A bitmap in the books file would be a first for this schema, and it is not
  worth an image in SQLite to gain a raster on a bill.
- **No thermal driver.** Escape codes differ per printer; the plain-text copy in m47 is what
  a shop with an odd printer can still use.
- **No signature line, no rubber stamp, no watermark.** Paper problems, not book problems.

## 5. Where the tests will be

- m42: six tests in `crates/bookself-core/tests/bill_details.rs` — stored and read back,
  `None` keeps and a blank clears, email and phone refusals, two shops do not share details,
  and an older books file gaining the columns on open.
- m45 adds its own, in the module it belongs to. `bill::Bill` holds figures only -- text
  formatting and the sheet are the printing side's job.
- m47: nine tests in `crates/bookself-core/tests/bill_paper.rs` -- the roll declares its paper,
  says what the sheet says, and keeps the warnings off the customer's copy; the text copy stays
  inside 32 columns, carries no rupee sign, and says the discount, the round-off and the words;
  a lump-sum bill invents no rate; and all three papers have a name a shopkeeper can find
  again. One more in `print.rs` for the two new files.
- m46: fourteen tests in `crates/bookself-core/tests/bill_adjust.rs` and one for
  `money::round_to_rupee` -- the discount taken
  before the tax, a percentage to the paisa, the round-off credited up and debited down, a
  rounded and discounted bill still balancing, a purchase rounding the same way, the two
  refusals, the item lines still equal to the gross value, the printed sheet carrying both
  figures, Table 12 spreading the discount over its HSN rows, and a v5 books file gaining the
  two columns on open.
