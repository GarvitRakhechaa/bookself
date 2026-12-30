# Progress

A scoreboard, not a promise. Every line is one patch; a patch is done when it applied
clean, the tests are green, and the thing is visible in the window.

**Last updated:** 2026-12-30 · **tag:** `v0.12.0` · **schema:** v16 · **tests:** 674 with the
window and 663 without (`cargo test` decides: app 102, core unit 126, integration 424, diagnostics 1,
i18n 9, window 11, and 1 doc test; the window's eleven only build with `gui` / `kittest` on, which
is the 11 between the two figures)

```
MVP      [##########] 11 / 11   done
Polish   [##########]  4 / 4    done
Stage A  [##########]  3 / 3    registers, group summary, cash / bank book
Stage B  [##########]  2 / 2    dashboard and the doctor's exceptions
Stage C  [##########]  2 / 2    notes post, and they have forms
Stage D  [##########]  3 / 3    ratios, cash flow and funds flow
Stage E  [##########]  2 / 2    masters out, and back in with the engine's rules
Stage F  [########..]  4 / 5    bank statements, Hindi, the returns and inventory
Stage G  [##########]  6 / 6    the printed bill: A4, the 58 mm roll and a text copy
Stage H  [#############] 13 / 13   the shop's own list, in the order it was asked for
Stage I  [##........]  2 / 2    the last two rows of the Tally list
---------------------------------------------------------------
OVERALL  34 / 34 milestones  100%      then F3b (orders and challans): complete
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

## Stage A - the shape of Tally, cheaply (3 / 3)

- [x] **Registers.** A register picker on the voucher list (sale, purchase, payment,
      receipt, contra, journal, credit note, debit note). The engine filters by type, so
      the title reads "Sale register" and the count and total are that register's own.
- [x] **Cash / bank book.** The ledger statement's picker has a "Cash and bank only"
      box: pick the account, read its statement with the opening and closing balance.
- [x] **Group summary.** The trial balance rolled up to its groups -- group, nature,
      ledgers, Dr and Cr -- with the trial balance's own totals at the bottom.

## Stage B - dashboard and exceptions (2 / 2)

- [x] **Dashboard.** Today's sales, cash and bank, receivables, payables, voucher and
      ledger counts, and the trial balance's state as cards. Every figure is the engine's
      and is computed with the reload, not per frame.
- [x] **Exception reports.** The doctor's checks run with the reload and their failures
      sit on the dashboard, next to the figures they belong to.

## Stage C - the notes actually work (2 / 2)

- [x] `voucher::credit_note` and `voucher::debit_note` with tests (the sale and purchase
      rules, reversed), plus `quote_credit_note` / `quote_debit_note`. Eight tests in
      `tests/notes.rs`; no schema change, and the CRN/DBN series already existed.
- [x] Credit note and debit note entry forms: a goods form with the note's own reversed
      preview, posting through the engine, with `Alt+S`. Their registers are the voucher
      list's register picker, which already carries all eight types.

## Stage D - more reports (3 / 3)

- [x] Ratio analysis: six ratios with their figures, a blank where the divisor is zero,
      and the usual CSV/JSON export.
- [x] Cash flow: operating, investing and financing sections built from the vouchers
      that moved cash or bank, with the opening and closing balance around them. Seven
      tests in `tests/cash_flow.rs`, among them that the statement agrees with the cash
      and bank ledgers and that a contra is not a cash flow.
- [x] Funds flow: sources and uses of working capital -- long-term accounts on both
      sides, the period's profit as the first source -- with the change in working
      capital as the answer. Seven tests in `tests/funds_flow.rs`, among them that the
      two sides reconcile with the short-term accounts read off the trial balance.

## Stage E - moving data in and out (2 / 2)

- [x] Masters as JSON, out: the chart of accounts and the ledgers as a portable
      `bookself.masters` document -- names not ids, integer paise, no timestamp -- with a
      button on the Ledgers screen and the same `exports` folder as the reports. Seven
      tests in `tests/masters_export.rs`. Transactions still travel separately.
- [x] Masters as JSON, in, validated by the engine: empty books only, the same shop,
      the build's chart of accounts, no silent overwrites, one transaction. Eight tests in
      `tests/masters_import.rs`. Transactions as JSON are still out of scope: vouchers
      bring dates, numbers and GST that deserve their own decision.

## Stage F - what is left (3 / 5)

- [x] **Hindi UI** (one patch, not two: the table and the switch came together). 244
      strings in Devanagari in an exhaustive table, a picker on the Settings screen, and the
      choice saved with the books. The font is borrowed, not bundled -- `fonts.rs` looks for
      Nirmala UI on Windows, Noto or Lohit Devanagari on Linux, Devanagari Sangam on macOS,
      or whatever `BOOKSELF_FONT` names, and adds it as the *last* fallback so Latin text
      keeps egui's face. No font on the machine means the Hindi option waits, switched off,
      with the reason on screen. Five tests for the font lookup, one for the language codes,
      and the string tests walk both tables now.
- [x] **GSTR-1 / GSTR-3B.** `gstr1.rs` writes the offline tool's JSON (Tables 4A, 5A, 7, 8,
      9B, 12, 13) and `gstr3b.rs` writes the worksheet (3.1(a), 3.1(c), 3.2, 4A(5)); both
      refuse to write anything when their own tax does not equal the GST summary's, to the
      paisa. The window has the screen -- a month field that defaults to this month, one
      Build button that makes both, three export buttons, and the notes from the engine
      underneath -- with the strings in both languages (`Ctrl+8`). Twenty-six engine tests
      plus nine for Table 12 (`tests/gstr1_hsn.rs`) plus two for the screen's naming, and the
      six scope decisions are recorded in `docs/gstr1-scope.md`. Table 12 reads the item
      lines, so every table the books can prove is in the file. What is still absent is
      deliberate: amendments, exports, advances, reverse charge and TDS stay out, and Table
      12 cannot cover a bill nobody itemised -- it counts those and says what they are worth.
- [x] **Inventory** (5 of 5, shipped in `0.7.0`). The item master and schema v4 are in (`item`,
      `voucher_line`), so are the item lines: a sale or purchase can carry the lines behind
      its taxable value, the lines have to add up to it to the paisa, and the stock book is
      replayed from those lines at a moving weighted average. A shop may run short and is
      told so, not stopped. The stock summary and the item ledger read that replay, in CSV
      and in JSON, and both are reports in the picker now. The Items screen writes the
      master and shows the shelf underneath it, and a bill can be itemised in the entry
      form -- the taxable value is the lines' own total, and those lines are what GSTR-1's
      Table 12 is built from. Shipped in `0.7.0`. Order and delivery documents (F3b) come
      after that, on their own decision -- taken: see `docs/order-scope.md`, four patches.
      **Complete.** The engine and schema v7, the **Orders & challans** screen (`Ctrl+9`), the
      one button that carries a document's goods into a bill (or an order's into a challan),
      and the three papers a document gets -- A4, 58 mm roll, plain text -- with the line that
      says on the face of every one of them that it is not a bill.
      Shipped in `0.9.0`; `docs/order-scope.md` records the five decisions.
- [x] **The printed bill** (6 of 6). A bill is printed from the books, never retyped:
      the shop's own details are in the books as of schema v5 (address, phone, email and a
      footer for terms or bank details, trimmed and validated, carried forward from `0.7.0`),
      the window writes them on a **My shop** tab of its own, and `bill::Bill` reads one
      voucher as the customer's copy -- goods, HSN, rate-wise tax, total, and the total in
      words (`money::words`, lakh/crore), and `bill_html::to_html` lays that out as an A4
      sheet the shop's own browser prints, in English or Hindi, with a **Print bill** button
      on the voucher list. The discount is taken off the top before the tax (a percentage or
      a figure, schema **v6**), the total rounds to the rupee with the paisa on the **Round
      Off** ledger, both print on the sheet, and Table 12 spreads a bill discount over its HSN
      rows so the return and the bill agree. The last step is the paper itself: a **58 mm roll**
      (`@page { size: 58mm auto }`, its own file, so the counter printer is set up once) and a
      **plain-text copy** 32 columns wide with no rupee sign for a printer whose driver nobody
      has, both from the same `bill::Bill` and both keeping the warnings on screen.
      Shipped in `0.8.0`; `docs/bill-scope.md` records the eight decisions.
- [x] **Bank statement, read and reconciled** (the half of the old fourth item that needs
      no service and no decision). A bank's CSV is read through its preamble, matched
      against one ledger on amount and a three-day date window, and shown as three lists
      -- matched, only in the statement, only in the books -- with both closing balances
      and their difference. Nine tests in `tests/bank_statement.rs`, two in the reader,
      one for `dates::days_between`. **It posts nothing:** a bank line is a fact, and
      which ledger it belongs to is the shopkeeper's call, so the voucher forms stay the
      only way into the books.
- [ ] **AI invoice import** (4+ patches). Needs a paid OCR/LLM service, and an answer to
      where a shop's invoices may be sent before anything leaves the machine.

## Stage H - the shop's own list, in the order it was asked for (13 / 13)

Three lists were read against the code and put in one place: what has shipped (31 lines), what
is half-built (7), what is not begun but reachable from here (7), and what needs somebody
else's service and a decision about where a shop's papers may be sent (7). The order below is
the order they were asked for, not the order they are easy in.

- [x] **Outstanding / ageing** (m67). What is owed in both directions, and how old each rupee
      is: `reports::ageing` walks a party's entries oldest-first and settles the oldest bill
      with every receipt -- the books hold no bill-wise reference, so FIFO is what a shopkeeper
      means by *which bill is still open* -- and an advance sits below the zero line in the
      first bucket, because it is not old, it is simply not ours. Five buckets (0-30, 31-60,
      61-90, 91-180, 180+), one row per party biggest first, the opening balance dated the day
      the books open. Both sides come out of one call, so one screen and one file (`Type,Party,
      Total,` then the five buckets, an *As on* row and a total per side) cannot disagree, and
      the report is the twelfth kind in the export picker and the twelfth label in both
      languages. Eleven engine tests: a fresh bill, each bucket, FIFO on a receipt, a part
      payment, an advance, a bill after the date, a cancelled bill, the payable side, the
      opening balance, both sides through the export seam, and the sort.
- [x] **Drill-down from a figure to the vouchers behind it** (m68). No figure on the reports
      screen is a dead end. A ledger name -- on the trial balance, profit and loss, balance
      sheet, GST summary, cash flow or funds flow -- opens that ledger's statement; an item on
      the stock summary opens its item ledger; a party on outstanding / ageing opens their
      account; and a date on a statement or an item's moves opens the day book of that day,
      where the voucher is. The window the report was read over survives the press, the
      narrowing the new report cannot use is dropped, and a breadcrumb with **Back** says where
      the screen actually is once the picker and the report disagree. The rule lives in
      `drill.rs`, away from egui, so it is a value: eleven tests cover what each row opens, a
      blank name opening nothing, the window, Back, and a trail that keeps the newest steps.
      **The engine did not change** -- a drill is another report, not a second way to read the
      books.
- [x] **SmartFind: one box that finds anything** (m69). One box on the reports screen searches
      the ledgers, the items and the vouchers at once -- by name, HSN, voucher number, narration,
      amount or date -- and every hit is a door: a ledger to its account, an item to its ledger,
      a voucher to the day it was written on, through the same `drill::Target` m68 built, so a
      search can never lead somewhere a report cannot. The ranking is explainable, not clever:
      exact before prefix before mention, a number typed in full first of all, an amount or a
      date only when the whole query is a figure, ties settled by name so the list does not
      shuffle. `search::find` lives in the engine with **fourteen tests**, and a cancelled bill
      is found and says so. Groups are not searched: a group is a heading, and the chart of
      accounts (m72) is where the headings are read.
- [x] **F12 configure: the columns and the order, per screen** (m70). F12 (or the Configure
      button) opens a chooser for the table on screen: hide a column, move it left or right,
      reset the layout. Three tables have optional columns (trial balance, day book, stock
      summary); the others say they have none rather than pretending. The choice is kept in
      `app_meta`, one row per table, and comes back when the file is opened again. The rules --
      the last column cannot be hidden, a column brought back returns at the end, an unknown
      stored key is dropped, a value naming nothing we know is no choice at all -- live in
      `columns.rs` with **eleven tests**, away from egui. No engine change.
- [x] **The edit log, on screen** (m71). Schema **v11** adds `edit_log`, and every write the
      engine is willing to make leaves one line on it: a ledger created, altered (with the fields
      that moved) or deleted, an item created, re-rated or retired, a voucher posted with its
      number and figure, a voucher voided with its reason. The line is written after the write
      succeeds, so a refused rename, a second cancellation or an alteration that changed nothing
      leaves no trace -- that silence is the point. A new **Edit log** screen reads it over a
      window, newest first. Fifteen engine tests. It is not a financial report and no figure on
      any report reads it.
- [x] **Chart of accounts: the groups and the tree** (m72). The books read the way Tally Prime
      draws them: `Current Assets` with `Cash-in-Hand`, `Bank Accounts` and `Sundry Debtors` under
      it, each group carrying everything below it, and the one screen that shows a group nobody
      filed anything under and a ledger with nothing in it -- a chart of accounts is the shape of
      the books, not the money in them. The tree is the database's own (`account_group.parent_id`),
      so a group the shop added sits where the shop put it, and the figures are
      `reports::ledger_balances`, the same call the trial balance makes, which is why the foot of
      the chart and the foot of the trial balance are one figure (a test holds that with a taxed
      sale, a credit sale and a receipt in the books). Six engine unit tests on the tree itself
      (`coa.rs`: a parent whose parent is gone drawn at the top, a ledger whose group is gone left
      out, a looping parent chain not running away, own figures kept apart from rolled-up ones),
      nine engine tests against real vouchers (`tests/chart_of_accounts.rs`: the standard
      twenty-one groups on a new company, roll-up, the trial-balance equality, `as on`, a cancelled
      bill, alphabetical ledgers, per-company isolation, a child group the shop made), and six on
      the screen's lines (`coaview.rs`). The screen folds a group with `+` / `-`, keeps the folded
      group's figure visible, indents by depth, and every ledger row is a door: it opens that
      account's statement on the reports screen through the same `drill::Target` m68 built, with the
      chart left in the trail so **Back** returns. No engine figure changed, and no schema change.
- [x] **Import / export hub** (m73). One screen for the two documents that carry a shop
      between machines: masters (the chart, the ledgers, the items) and vouchers (the
      transactions). The export buttons and the file picker have been on the masters screen's
      toolbar since m66; what is new is the **Check** -- the file is read and its contents said
      out loud (groups / ledgers / items, or to-arrive / cancelled / documents-left-behind)
      *before* a single row is written -- and the rule that nothing is imported that has not been
      checked: changing the picker forgets the check, and the import button only appears under
      one that succeeded. The folder, the two writers, the reader and the words moved into
      `exchange.rs`, so the toolbar and the hub are one implementation and the toolbar still
      behaves as it did. Six app tests over the preview, the file-name filter and both languages.
      No schema change and no engine change: the engine's import rules are untouched.
- [x] **Voucher clarification** (m74). The bank statement screen could say which cheques the
      bank had not seen, and nothing it found could be written down. Now a **Clarification**
      screen keeps the answer: a period, a filter (*all* / *looked at* / *still to check*), one
      row per money voucher, and a mark that says somebody checked it -- with the day the paper
      agreed (a cheque's clearing day) and a note. The line above the table counts up: *38 of 52
      vouchers looked at; 14 still to check.* A mark can be taken off, a second look replaces the
      first, and no report reads any of it: the mark is about the paper, not about the money.
      Schema **v12** adds one table, `voucher_clarification`; a cancelled voucher cannot be
      marked and its mark stops counting; every mark and removal leaves a line in the edit log.
      Ten engine tests over the mark, the counts, the filters and the refusals.
- [x] **Exception reports** (m75). The doctor's one-sentence-per-check answer grew the rows
      behind it: one per hole -- what is wrong, which voucher / entry / number, the day it was
      written on, the rupees at stake, and which check found it. A new **Exceptions** screen
      shows the summary, the seven checks, a filter over the kinds actually found, and rows that
      open the day or the account they are about down the same drill path as a pressed figure
      (`ReportView::open_day` is the new door for a day). The old `doctor()` is unchanged to the
      letter -- same names, same sentences, same `DoctorReport` -- because `findings()` builds
      both readings in one run, so the summary and the list can never disagree. Seven engine
      tests. Read-only, no schema change.
- [x] **Keyboard flow: one table, and a way to reach every screen** (m76). The chords live in
      `keys::MAP` now -- chord, key, what it does -- and three things read it: the window (what a
      press meant), the voucher form (whether this is the chord that posts, so `Alt+S` is no
      longer decided inside the form), and the help window, which *draws the table itself*, so the
      list on screen and the wiring cannot drift apart (two tests hold them together). `Tab` and
      `F12` are named on the map but answered elsewhere, and the map says so. New: `Ctrl+K` opens
      a **go-to list** of every screen, narrowed by typing in either language, `ArrowUp` /
      `ArrowDown` to choose, `Enter` to go, `Esc` to leave -- and a test proves every screen is on
      that list exactly once, since reachable-by-keyboard is the whole point. The digits keep
      their old mapping. Eight app tests.
- [x] **Registers: one per voucher type** (m77). The eight money vouchers get a register each --
      sale, purchase, payment, receipt, contra, journal, credit note, debit note -- and they are
      **report kinds**, not a new screen: `sale_register` .. `debit_note_register` are the
      thirteenth to twentieth entries in the report picker, so the date window, the F12 column
      chooser, the breadcrumb and Back, a pressed line opening the day the voucher was written on,
      and CSV / JSON all come from the path m68-m70 built instead of being re-implemented. The
      engine owns the rules in `reports::register`: one kind only, oldest first; the total is the
      total of the vouchers that still stand; a **cancelled voucher is on the list, struck through
      and out of the total**, with the foot saying *"1 live of 2"* in words; **particulars** is the
      bill's party where there is one and the two legs (`Bank / Ram Traders`) where there is not;
      a blank date is no window. Orders and challans are refused by name -- their register is the
      documents screen. Eight engine tests, eight new labels in both languages, no schema change.
- [x] **Statistics: what the shop did, counted** (m78). How much was written this month, and
      over how many days -- the question a shopkeeper asks as often as *what is my profit*, which
      until now meant adding up six reports by hand. It is a **report kind** (`statistics`), so
      the window, F12, the breadcrumb, the drill and the CSV / JSON export come from the path
      m68-m70 built. One walk of the vouchers answers the whole screen: a row per kind that did
      something (live, cancelled, rupees), the masters counted beside it (ledgers, groups, items,
      retired items -- and a window does not move those, because a ledger is on the chart whether
      it was used or not), the ledger lines the live vouchers wrote, the days worked with the
      first and the last, and the **busiest day**, which opens that day's day book because a month
      that looks wrong is usually a day that looks wrong. A cancelled voucher is counted once, as
      cancelled, and out of the days, the lines and the rupees; a document is counted and moves no
      money. Seven engine tests, four new labels in both languages, no schema change.
- [x] **People: who is at the keyboard, and what they may do** (m79). The decision came first
      and it was **local roles, not a server**: Bookself stays one file on one machine, and
      multi-user means the people at that machine. Schema **v13** adds `app_user` (name, role,
      salted PIN) and `edit_log.user_name`; an older file opens and gains both, and the lines it
      already holds read as nobody's rather than borrowing a name. The window opens on **"Who is
      posting?"** -- pick a person, type the PIN, `Enter` -- and a file with nobody in it asks for
      the owner, because somebody has to administer it. **The owner may do everything; an
      accountant and an operator may post a voucher and keep the masters and nothing that takes
      something away** (no cancel, no delete, no restore, no import, no shop details, no people),
      and the rule lives in `users::Role::may` where the window asks it, so a button and a refusal
      cannot drift apart. The last owner cannot be demoted or retired, a name is one person, a PIN
      is four to six digits -- and the PIN is honestly **not** a lock on the file, only a stop at
      the keyboard; the name is what carries weight, because every write now records it and the
      Edit log shows a **Who** column. Ten engine tests, no server, no sync, nothing leaves the
      machine.

Then, last, because they leave the machine: **Docs by Ira** (an AI reading a bill) and the
seven external APIs (bank feeds, e-invoice, e-way bill, GST fetch). Neither is a patch that can
be written here; both wait on the answer to where a shop's data may be sent.

## Stage I - the last two rows of the Tally list (1 / 2)

Both were costed **medium** in `docs/tally-parity.md`, and neither needed a schema change: one
needed a query the engine did not have, the other a rule about dates.

- [x] **Group vouchers** (m80). Every voucher that touched a group **or anything under it**: a
      group is a branch, so Current Assets counts the cash box, the bank and every debtor, and a
      voucher is on the list once however many of its legs landed there. It is a **report kind**,
      not a screen, so the window, the CSV and JSON, the voucher-number press and the breadcrumb
      came from the path m77-m78 built; the cancelled stay on the list and out of the total; a
      document posts no legs and is on no group; and the trial balance's group column is now a
      door. Nine engine tests in `tests/group_vouchers.rs`, three in `drill.rs`. No schema change.
- [x] **Reversing journal** (m81). An entry that carries the day it is to be taken back on, and
      the pair is written **at once**: the entry, and its own opposite dated on that day, both live
      the moment the call returns -- nothing posts itself later, behind the shopkeeper's back. The
      reversal is numbered in its **own series** (`RJ-0001`), names the entry it takes back
      (`reversal_of`, schema **v14**, one column), needs a **reason** (kept in its own narration,
      where every voucher keeps its words), cannot be dated before the entry or outside the
      financial year, and the two-legs rule is asked of it exactly as it is asked of a journal. The
      pair is one transaction: a half-written reversal would be worse than a refused one. A reversed
      entry **cannot be cancelled on its own** -- the pair is the record; cancel the reversal first
      and the entry stands again. Nine engine tests in `tests/reversing_journal.rs`. The window
      (a reversal date on the journal form, and "reversal of / reversed by" on the voucher list) is
      the next patch; the engine is complete without it.

## Then -- the shop's own list, read against the code

The seven kinds of voucher, in the order the shop named them. A line says **have** when the app
already posts it today, and names the patch when one is still needed.

- [x] **Sale and purchase with GST** -- **have** since the MVP: `SaleInput` carries taxable
      value, rate in basis points, a discount, a round-off, place of supply and the party's
      GSTIN, and the odd paisa goes to SGST.
- [x] **Payment, receipt, contra** -- **have** since the MVP: `TransferInput`, with the
      two-legs rule and the preview before posting.
- [x] **Journal, credit and debit notes** -- **have**: the notes post, and they have forms.
- [x] **Inventory lines** -- **have**: the `item` master and `voucher_line`, schema **v4**.
- [x] **Integration** -- **done**. The vocabulary travels as `bookself.masters` (chart,
      ledgers, and the **stock master** with units, HSN, rate, opening quantity and rate, and
      retired items retired), and the transactions travel as `bookself.vouchers`: every
      voucher with its legs and its goods by **name**, replayed through
      `voucher::replay` so the second install's books are the first install's books to the
      paisa. A cancelled voucher arrives cancelled with its reason; orders and challans are
      **reported and left behind**, because they hold no money (`docs/vouchers-file-scope.md`).
- [x] **Multi-currency (forex)** -- **done** (`docs/forex-scope.md`): the engine, the paper,
      the window, the readers and the item lines. Schema **v9** (then **v10** for the item
      lines of a foreign bill): a voucher carries the currency it was written in, the
      rate it was converted at and its own total, while its legs stay rupees -- which is why **no
      report changed a figure**. One rate per voucher, the rounding paisa to Round Off, a currency
      with no rate refused, `fx::settle` booking the bank's difference to its own Exchange
      Difference ledger. The paper now prints both figures on all three sheets, the day book has a currency column, and a
      test pins the return in rupees at the invoice's rate. m65 puts the currency and the rate on
      the entry form -- previewed in rupees at the form's own rate, so the window promises what
      the post writes -- and shows the books' currency on **My shop**. m66 gave the ledger
      statement the same currency column as the day book, put the forex gain/loss on the
      dashboard from the Exchange Difference balance, and put **All amounts in INR** on the
      reports screen and the entry preview. m63b closed the last gap: a bill written in dollars
      carries its item lines, with the rupees they became kept beside them (schema **v10**), so
      the shelf, the item ledger and the printed item table never see a cent.
- [x] **Recurring vouchers** -- **done**: schema **v8**, the engine (`recurring::post_due`
      posts through the entry form's own door, nothing posts by itself, a missed month posts
      once), eight engine tests, and the **Recurring** tab that shows the templates, posts
      what is due, pauses one and lists the refusals. `docs/recurring-scope.md`.

## Quality -- the window under test (m89-m94)

Not features: the screen nobody automated before. Six patches, no schema change, no new
behaviour in the books.

- [x] **m89** -- the window finally runs inside `cargo test`. `egui_kittest` drives the same
      `eframe::App` the shop runs, headless: no screen, no GPU, no window manager, so the tests
      run on a runner. Labels come out of `Key`, never a copy of the English string, so a
      renamed button fails the test instead of drifting quietly. Image snapshots are
      deliberately *not* used (they need `wgpu` and one reference per platform -- a decision,
      written down in the file's own header).
- [x] **m89b/m89c** -- two things the first run taught, both now comments in the test: a masked
      field reaches the accessibility tree as `PasswordInput`, not `TextInput`; and
      `query_by_label` **panics** when a word appears twice, which it legitimately does (the nav
      button and the heading it opens), so "is it anywhere" is asked with `query_all`.
- [x] **m90** -- who is offered what: the owner is offered the way into People, an operator is
      not, and both halves are asserted (one half alone would pass if the button were missing).
- [x] **m91** -- the edit log names who posted: sign in through the window, write through the
      engine, ask the window. The poster is not threaded through the engine; the log reads the
      name the sign-in left in the file.
- [x] **m92** -- a ledger's name on the trial balance opens its account and Back walks back, with
      the round trip asserted on both sides.
- [x] **m93/m93b** -- a receipt typed into the form is in the books. The window under test is
      opened at a shop's size, not the harness's 800x600: the nav bar draws every screen and
      every voucher kind in one row, and a tab laid out past the right edge still has a node in
      the tree, so a query finds it and the press lands on nothing.
- [x] **m94** -- every field on the entry form knows its own name. `Response::labelled_by` binds
      each field to the label beside it, so a screen reader says "Received from, edit" instead of
      "edit", and the test asks for the field by that name instead of counting fields. Drop the
      binding and the field loses its name and the test fails.

- [x] **m96** -- the bar fits a shop's screen. Eight buttons and a menu each, in a table
      (`nav.rs`) rather than a run of `if`s, so `every_screen_is_on_the_bar_exactly_once` walks
      `Screen::ALL` and fails if a screen is on the bar twice or not at all. The window test
      measures where a button is *drawn* at 1366x768, because "findable" was never the problem:
      the old bar's last buttons had an accessibility node and a press landed on nothing.

The eleven tests run in about three seconds, on all three platforms, in the same gate as the
engine.

## Stage J - the small things a day at the counter finds (2 / 2)

- [x] **m97** -- a calendar beside the financial year box, and the edge cases that come with a
      calendar. The grid is drawn here and *counted* by the engine: `dates::weekday`,
      `days_in_month` and `is_leap_year` are the engine's, so a 29 February exists in 2028, does
      not in 2026 or 2100, and `add_years` already clamps the year after it. Opens on the month
      the box holds, stops walking at 2000 and 2100, six rows always so nothing under it moves,
      and a day pressed in the grid is the day in the box (a window test presses it).

- [x] **m98** -- the calendar on every date field the shop types into: the entry form, a
      document, the voucher list, a report, the chart's as-on, the edit log, the clarification
      worksheet and its cleared-on. One line per field, state in the window's own memory keyed by
      the field's name and place (so a filter row's two dates have two grids), and a picked day
      marks the box changed -- asserted, because a picker that writes the string without the
      reload looks broken. The GST month is left alone on purpose: it is a month, not a day.

## Stage K - the tax invoice his brother sent (3 / 3)

A Tally-style `SalesInvoice` came from a shop that prints one: tagline, Original/Duplicate/
Triplicate boxes, the buyer's order and the challan, the lorry and the e-way bill, credit days
and a due date, bill-to **and** ship-to, the bank block, the PAN, numbered terms, and a signature
line. It is paper plus the fields paper needs; the totals stay the engine's. Three patches, in
this order, because the paper cannot print what the engine does not hold.

- [x] **m99** -- the fields a tax invoice needs. `bill_details` (one row per voucher: PO, challan,
      transport, LR, vehicle, e-way, credit days) and letterhead/party columns; schema **v15**;
      dates validated by the engine, PAN checked, due date worked out rather than stored. Nothing
      prints differently yet.
- [x] **the paper** -- shipped, and recorded under Stage L's numbers as **m100--m102** (the A4
      sheet, the block's own text, and the window that shows it). This row said m100; the number
      had already been spent by the window work, so it lives where its commits are.
- [x] **m103** -- charges and TCS. Transport, packing & forwarding and testing are added **before**
      the tax, inside the taxable value; TCS is collected **after** it, on a `TCS Payable` ledger
      of its own under Duties & Taxes, at 0% unless a rate is typed, and no GST report reads it.
      One function (`voucher::totals_with`) feeds the form, the preview, the paper and the ledger
      legs, so the screen never computes what the books do not hold. Schema **v16**; the sample
      bill -- 1,27,145 + 1,271.45 -- is a test, to the paisa.

## Stage L - a window a shop can use (5 / 5)

- [x] **m100** -- the window fits the screen it opens on. Points are not pixels: a 1366x768
      laptop at 125% gives about 1093x614 points, less than the 720 the window asked for, so the
      status bar opened below the edge. The size is cut to 92% of the monitor on the first frame
      (never below the minimum it can be dragged back from), the seven form screens scroll so
      nothing is unreachable on a short screen, the status bar keeps its message and puts the
      file name beside the version, and a bill opens in the browser through `rundll32` instead of
      `cmd /C start`, so a folder named `Ram & Sons` or one in Devanagari opens. Four tests on
      the size arithmetic; no figure anywhere moved.
- [x] **m101** -- a window that has to cross between two monitors. The size is no longer written
      to the books file mid-drag (the catch-then-jump at the seam), and **F11 fills the screen the
      window is on and puts it back**, which is the way out of a window stuck half on the seam.
      One chord on the key map like every other, so it is on the F1 list and the map test covers
      it.
- [x] **m102** -- a window that opens whole on one screen: centred on the primary monitor, cut to
      92% of it, and put back in the middle when the cut was needed (resizing keeps the top-left
      corner, which is how the window used to end up over the seam). Two tests on the arithmetic.
- [x] **m104** -- the rest of the polish pass. The program's name stopped being a heading, so
      the screen's own title is the only heading on a screen; the dashboard's figures became a
      three-to-a-row grid of equal cards instead of six boxes wrapped to the window's width; the
      line under the voucher form is green when the voucher posted and red when the engine
      refused, plain when it is a note rather than either (the dashboard's own two colours, so
      the window has one pair of meanings); and the type can be made bigger, smaller or back to
      normal with `Ctrl +`, `Ctrl -`, `Ctrl 0` -- three chords on the key map, so all three are
      on the F1 list. The size is kept in `app_meta` under `zoom`, in the books file rather than
      on the machine, stepped in whole percent between 75 and 200 and clamped there; **no schema
      change**, and one new test on the step arithmetic. The theme (light/dark) is **m105**, kept
      apart on purpose: polish and theme in one patch is two things to blame for one bug.
- [x] **m105** -- light, dark, or whatever this PC is set to. `theme.rs` holds the three answers
      (a stranger in the file is no choice at all), the choice is kept in `app_meta` under
      `theme`, and the window is repainted from it at the top of every frame, so a press on the
      Settings screen changes the colour on the frame it is pressed and the login screen is
      already right. Green and red went through two functions -- `ok_colour(dark)` and
      `bad_colour(dark)` -- so the eight hardcoded colours in the dashboard, the doctor, the
      returns, the safety screen, the voucher list, the report rows and the voucher form are one
      pair of meanings in a shade that reads on either background. No schema change; four tests.

## How this file gets updated

When a patch lands: tick its line, bump the two numbers in the box at the top, add the
new patch name to the "last updated" line. Nothing else in this file is allowed to
drift from `CHANGELOG.md` -- if the changelog says something shipped, it is ticked here.
