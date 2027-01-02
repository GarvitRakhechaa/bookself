# Changelog

All notable changes to Bookself are documented here.

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) ·
Versioning: [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.13.0] - 2026-12-31

The release that finishes the update, and gives the shop its stock and its money back.
The window now updates itself - it asks once a day, downloads in the background, shows
what is new, and restarts on its own; a shop on 0.12.0 installs this one by hand once,
and never thinks about it again. A bill can be paid by scanning the code printed on it.
What is late is listed bill by bill, what is late earns simple interest at the rate on
the party's ledger, and a party near the limit it was given is named on the bill itself.
The shelf can be aged, its movement read, each item's margin seen, and what actually
left the shop set against what was billed. Eight Indian languages speak in their own
script, and a B2B bill can be written out as the offline e-invoice file the portal
expects. Reports read figures the books keep as they go, so a trial balance over
years of vouchers is answered in milliseconds. Six schema steps (v17 to v20) are
carried out quietly the first time an older file is opened; no rupee moves.

### Added
- **The window asks GitHub once a day, and says nothing about the books (m106).** One `GET` a day
  for one small file (`version.txt`, three numbers and a newline) through the `curl` that Windows
  already has -- no HTTP client crate, no root certificates of ours, no console window flashing on
  the counter screen. A newer version is a button in the top bar, not an event: nothing installs
  itself, nothing is downloaded before the press, and the counter never waits for an answer,
  because the request runs on a thread of its own. No internet, a blocked GitHub, or a file that
  arrived truncated reads as *could not reach GitHub* and not as *this is the newest version* --
  the two are kept apart on purpose. The check falls due 24 hours after the last one that
  finished, is on by default, and is one checkbox on the Settings screen (`app_meta`, keys
  `update_check` and `update_checked_at`). The release workflow now writes `version.txt` and
  `SHA256SUMS` beside a program asset whose name carries no version, because the copy doing the
  asking is older than the answer. Twelve new labels in both languages, five tests on the version
  arithmetic and the day's wait, no schema change.

- **One press fetches the new version, checks it, and starts it (m107).** The download lands in
  `%APPDATA%\Bookself\updates\` and the top bar button becomes its own progress bar (`Update 42%`,
  with `5.1 / 12.0 MB` in Settings). The file is then hashed and compared against the `SHA256SUMS`
  the *same release* published; a file that fails its own check is deleted, not kept. Only then
  does anything change: the running program is renamed to `Bookself.old.exe` (Windows lets a
  running file be renamed, not overwritten, which is why no administrator and no installer are
  involved), the checked file is copied into its place -- put back if the copy fails -- the new
  copy is started and the old window closes through its normal exit. The next start deletes the
  file that was moved aside, and the new copy says *Updated to 0.13.0* once. A `cargo run` build
  is never replaced: it is downloaded, checked and named instead. `sha2` is the one new
  dependency, for a hash the standard publishes test vectors for; the test suite carries NIST's
  vector for `abc` and for the empty file. Seven new tests, no schema change.

  What this deliberately does **not** claim: the program is unsigned, so SmartScreen may warn on
  the first install; a checksum from the same release catches a broken download but not a
  compromised release; and a shop already on 0.12.0 must install 0.13.0 by hand once, because the
  updater ships inside it. [docs/update.md](docs/update.md) says all of that out loud, and includes
  the `BOOKSELF_UPDATE_BASE` hook that walks the whole download-check-swap-restart path against a
  folder on one machine, before a release exists to try it on.

- **The update happens by itself (m110).** What m106 asked and m107 fetched, m110 finishes:
  after the background download is checked, the new version restarts on its own a few
  seconds later and shows its release notes once, so no button is part of the road any
  more. Turning the daily check off in Settings still means the program makes no network
  call at all, and no book is ever touched by an update - only the program file moves.

- **A5 paper, and a whole day's bills in one file (m109).** The paper picker on the
  Vouchers screen now offers A5 beside A4, remembered in the books file (`paper`), with
  A4 unchanged byte for byte. Printing a screen's bills writes one file with a page per
  bill instead of asking the shop to print one at a time; cancelled bills and money
  vouchers are left out of the stack.

- **Bill-wise outstanding, both sides (m111-m112).** Which bill is open, of what date,
  due by when - credit days of the bill decide the due date - and how many days late,
  longest late first. Settlements are FIFO and need no reference typed on a receipt;
  part payments sit on the bill they paid, advances and on-account money keep their own
  names, and the day book is one drill away from any row. CSV and JSON carry the same sheet.

- **The stock journal (m113, `SJ`).** Goods move in and out at the moving average with
  no money in them at all - no ledger line, so no GST return, trial balance or profit
  and loss can ever hear about one. The sign is the direction. A line that takes more
  than the shelf holds posts with a warning, and cancelling the journal puts the shelf
  back exactly as it was. It is listed in the day book and the item ledger.

- **Party-wise sale and purchase registers (m115).** One row per party - how many bills
  and how much money, live and cancelled counted apart, the cancelled row kept out of
  the money - over any date window, on both sides. Bills that name no party are counted
  in a note rather than dropped.

- **Eight Indian languages in the window.** Hindi, Marathi, Gujarati, Bengali, Tamil,
  Telugu, Malayalam and Kannada, each in its own script beside English. The face for a
  script is scanned from the machine the window runs on, so a script the machine cannot
  draw is never promised.

- **A credit limit, read on the bill that crosses it.** The limit (and the interest rate
  below) are filled on the masters form and kept on the ledger. A sale or purchase bill
  that would take the party past its limit still posts - a warning is not a refusal -
  but it says so on the voucher, on whichever side crosses.

- **Simple interest on what is late.** From each bill's due date, interest runs on the
  open part at the ledger's rate (`interest_rate`, basis points a year), on both sides
  of the books. The sheet is a report like any other; one press writes one journal per
  party - Interest Income or Interest Expense, ledgers created if missing - and a
  second press the same day charges nobody twice. A cancelled journal may be posted
  again. No GST leg is invented.

- **The shelf, aged and read four ways.** Stock ageing ages what is on the shelf in
  FIFO layers. Movement analysis adds up per item: opening, in, out, closing, in rupees
  at shelf value. Item profitability sets what each item sold against what it cost and
  leaves the margin. Actual against billed sets what really left the shop (challans
  and the like) against what was billed, so the difference has a name. An item also
  carries a reorder level (schema v19); the stock summary carries the level on the row
  and counts what is down to it.

- **The code that pays the bill (m134).** The shop's UPI ID is kept on the company
  (schema v20) from the My Shop screen, and a bill the buyer pays carries its QR on A4 -
  inline, drawn as SVG, asking for the bill's own total. No UPI ID, no code: a code
  that pays a stranger is worse than none. `qrcode` is the engine's one new arithmetic
  dependency, with its image crate kept out.

- **The offline e-invoice file.** A B2B bill can be written out as JSON in the NIC
  schema the portal expects, after the validation the portal would do anyway - GSTIN
  check digit, PIN, itemised lines, tax split that adds back to the paisa. B2C bills
  are refused rather than written wrong. The IRN itself is not generated here: the
  file is carried to the portal, which is where an IRN is born.

### Changed
- **Reports read figures the books keep (schema v18).** Each voucher now keeps its
  total and each ledger its day-by-day and running balances (`total_paise`,
  `ledger_balance`, `ledger_day`), maintained by post and cancel, so the trial balance,
  balance sheet and dashboard read kept figures instead of re-adding years of entries.
  The doctor (eight checks) now also matches the kept balances back to the entries
  that made them. The bulk-seeded speed test at ten lakh vouchers is part of the
  suite (ignored, run on purpose) and its numbers are on record with it.
- **Schema v17 to v20, carried quietly.** Credit limit and interest rate on the ledger
  (v17), running balances (v18), the reorder level on the item (v19) and the shop's
  UPI ID (v20) join an older file the first time it is opened. Nothing is rewritten
  that a figure depends on without the migration tests saying so.

### Fixed
- **Two zbus advisories closed, twice over.** The D-Bus tree updated past
  RUSTSEC-2026-0751/0752 and their kin (zbus 5.19.3), `cargo audit` was given its own
  ignore file (`.cargo/audit.toml`) saying the same thing `deny.toml` says, and the
  engine-dependency check learned the one arithmetic crate the bill legitimately
  carries. Dependency movement only; no figure changed.

## [0.12.0] - 2026-12-30

The release of the paper and the window. A sale now prints as the tax invoice a wholesaler's
brother sends out -- letterhead and tagline, the Original / Duplicate / Triplicate boxes, the
buyer's order and the challan, the lorry and the e-way bill, bill-to and ship-to, the HSN rows
against the tax, the bank block and the PAN, numbered terms and a signature line -- on A4, on a
58 mm roll, and as a text copy. Charges ride **inside** the taxable value and TCS **after** the
tax, on a ledger of its own. And the window opens whole on the monitor it is opened on, scrolls
when the screen is short, says a posted bill in green and a refusal in red, can be made bigger or
smaller with `Ctrl +`, `Ctrl -`, `Ctrl 0`, and is light or dark in English or Hindi. Nothing in
the engine was renamed and no figure moved: the paper and the window read the same functions they
always did.

### Added
- **Light, dark, or whatever this PC is set to (m105).** The window has a colour of its own
  choosing now, set on the Settings screen beside the language and kept in the books file
  (`app_meta`, key `theme`), so it travels with the shop's file rather than with the machine; the
  default is **follow this PC**, which is the answer that is right on the first morning and asks
  nobody to decide anything. Green and red mean "the books are happy" and "they are not"
  everywhere in the window, and both are drawn in a shade that reads on a dark background as well
  as a light one -- the light theme's green is nearly black on a dark screen, and a warning nobody
  can read is not a warning. Eight hardcoded colours across the dashboard, the doctor, the returns
  screen, the safety screen, the voucher list, the report rows and the voucher form went through
  those two functions instead. The paper a bill is printed on does not change. No schema change;
  three tests on the choice and one on the two shades.

- **A window a shop can use, finished (m104).** Four things a person at the counter sees, not
  things the books hold, so no figure anywhere moved. The program's own name was drawn as a
  *heading* and so was every screen's title directly under it -- two headings of the same size
  stacked read as a mistake, so the name is a wordmark now and the only heading on a screen is
  the screen's. The dashboard's six figures were wrapped to the window's width, which started the
  second row in a different place on every monitor; they are a grid now, three to a row, each
  card the same width. The line under the voucher form that says what happened is **green when
  the voucher posted** and **red when the engine refused**, plain for a note that is neither (the
  lines that came off a challan): a shopkeeper should not have to read a sentence to the end to
  know whether his bill was saved, and green and red are the dashboard's own two colours, so the
  window has one pair of meanings. And the type can be made bigger or smaller -- **`Ctrl +`,
  `Ctrl -`, `Ctrl 0`** -- three chords on the key map like every other, so all three are on the F1
  list and the map test holds them. The size is remembered in the books file (`app_meta`, key
  `zoom`), not on the machine, so a shop that moves its books takes its type size with it; **no
  schema change**. Steps of 10 percent between 75 and 200, stepped in whole percent, because
  adding a tenth ten times arrives at 1.9999 and the top of the range then looks unreachable.

- **Charges inside the taxable value, and a TCS that is not GST (m103).** A bill can carry
  transport, packing & forwarding and testing charges. They go in **before** the tax, because they
  are part of the value of the supply: 1,27,145.00 of goods plus 1,271.45 of charges is
  1,28,416.45 of taxable value, 9% + 9% of it is 11,557.48 twice, and the total rounds to
  1,51,531.00. TCS is the other way round -- collected **after** the tax, at 0% unless a rate is
  typed, and posted to a `TCS Payable` ledger it creates under Duties & Taxes the first time a
  bill collects any. It never reaches GSTR-1, GSTR-3B or the GST summary, because it is not GST:
  it is money the shop collects for the government. Both are worked out in
  `voucher::totals_with` and nowhere else -- the form, the preview, the paper and the ledger legs
  read the same function, so no two of them can disagree.

- **Schema v16.** Five columns on `voucher`: `transport_paise`, `pf_paise`, `testing_paise`,
  `tcs_bp` (the rate in basis points, kept so a reprint says the rate the first print did) and
  `tcs_paise`. The charges are **inside** the sales leg because every report in this build reads
  that leg as turnover -- giving each charge a ledger of its own would mean adding a rupee back by
  hand in the trial balance, the GST summary, the returns, the ratios and the cash flow, and
  forgetting it once is exactly the mismatch this milestone was asked to prevent. An older file
  is carried forward with zeros, which read as "this bill carried neither", and the same five
  figures travel in the vouchers file with `serde` defaults so a file written before them opens.

- **The size arithmetic, and the test that was wrong about it.** The first cut of the window-size
  test asserted that a 125%-scaled 1366x768 laptop would keep the window's full width and only
  lose height. It does not: 92% of 1093 points is 1005.56, which is *less* than the 1040 the
  window asks for, so the width is cut too. The code was right and the test was wrong, which is
  the good way round for a test to fail -- it is now one test that asserts both sides are cut and
  that what comes out fits inside the screen and above the minimum.

- **A window that opens whole on one screen.** On a two-monitor counter the window used to open
  *at the seam*: half of it on each screen, the dashboard cards cut at the edge, the "People"
  window landing over the join as well. Three things were wrong together. The window opened at
  whatever size was remembered (or at 720 points, which is taller than a 125%-scaled laptop can
  show), it was **not** placed in the middle of anything, and it had **no vertical scroll**, so
  the half that did fit could not be scrolled to reach the rest.

  Now it **opens centred on the primary screen, cut to 92% of that screen** -- and when the size
  had to be cut, it is put back in the middle, because resizing keeps a window's top-left corner
  and that is exactly how a window ends up hanging over the seam. The middle is worked out
  against the primary monitor, which is the monitor the window opens on, so no monitor layout has
  to be guessed. Screens that are forms rather than tables scroll (see below), so nothing is
  unreachable when the window is short.

- **A window that has to cross between two monitors, and a way out when it will not.** Two
  screens at 1920x1080, one at 125% and one at 100%, is the ordinary shop counter and the worst
  case for a window: the same window is 1536x864 *points* on one and 1920x1080 on the other, so
  every crossing makes Windows rescale it. That part is the operating system and a toolkit cannot
  talk it out of it -- but two things here were making it worse.

  The window wrote its size into the books file **while it was being dragged** -- two SQLite
  writes every couple of seconds, on the same thread that is following the pointer -- which is
  the catch-then-jump a hand feels at the seam. It now waits until the drag has ended, and the
  size is kept once, afterwards.

  And there is now a way out of a window that has settled half on the seam and refuses to move:
  **F11 fills the screen the window is on and puts it back**. It is a chord on the key map like
  every other (`keys::MAP`), so it is on the F1 list and a test holds the map and the reader
  together. Windows' own `Win+Shift+Left/Right` still does the moving -- note that `Win+L`
  only locks the machine and never moves a window.

- **The window fits the screen it opens on, and a tall screen scrolls.** Both sizes here are
  egui *points*, and points are not pixels: a 1366x768 Windows laptop at 125% scaling -- which is
  how they ship -- offers about 1093x614 of them, less than the 720-point window this app asked
  for and less than any size it remembered from a bigger monitor. The status bar, where every
  message the app writes appears, sat below the bottom edge. The window is now **cut to 92% of
  the monitor** on the first frame, which is the first frame that knows the monitor, and never
  below the smallest size it can be dragged back from; a size that already fits is left exactly
  alone, and so is every later drag (the remembered size is still remembered).

  The seven screens that are **forms rather than tables** -- the voucher form, My shop, Settings,
  the returns worksheet, Import/export, the dashboard and the trial balance with the add-ledger
  form under it -- now **scroll**. Until this patch a 614-point-high screen clipped the bottom of
  each of them with no way to reach it: the Post button, the save button, the last field. The
  screens that scroll their own table are deliberately left alone, because two scroll areas on
  one screen steal the wheel from each other.

  The **status bar** now keeps the message readable: the books file is cut to its own name with
  the whole path on hover, and the version sits at the right edge, so a file three folders deep
  can no longer push a "Saved" off the line.

- **A bill opens in the browser without `cmd.exe` in the way.** On Windows the sheet was opened
  through `cmd /C start`, so the path went through a command interpreter first: a folder named
  `Ram & Sons`, or one written in Devanagari, could be split or mangled before the browser saw
  it. `rundll32 url.dll,FileProtocolHandler` is handed the path as a single argument and opens it
  with whatever the machine uses for `.html`.

- **The fields a tax invoice needs, and the table for what is not accounting.** A Tally-style
  invoice carries a block the goods never touch: the buyer's order and its date, the challan the
  bill was made from, the transporter, the lorry receipt, the truck, the e-way bill, the credit
  days. None of it moves a rupee, so none of it belongs on the voucher, where every column is
  read by the reports. It gets one row per voucher in a table of its own (`bill_details`), written
  only when the shop fills the form in -- a shop that does not use these fields has no rows at
  all, which prints exactly like a bill with those fields blank.

  The rest is letterhead: the shop gains a **tagline**, a **PAN**, a **bank block** (name,
  account, IFSC, branch) and **terms** (one term per line, numbered when the paper is drawn); a
  party gains an **address**, a **ship-to address** and a **PAN**. The three dates in the block
  are held to the engine's own rule -- a challan dated `2026-04-31` is refused by name at the
  counter, not discovered on paper -- and a PAN is checked and stored upper case, because it
  prints beside the GSTIN and a wrong letter there is a bill the buyer's accountant will query.

  The **due date is not stored**: it is the bill's date plus the credit days, worked out when the
  paper is drawn, so changing the credit days changes the due date and the two can never
  disagree. **Schema v15**: seven columns on `company`, three on `ledger`, and a new
  `bill_details` table; an older books file gains all of them on open and keeps every voucher
  (asserted by winding a file back to v14 and reopening it). Nothing prints differently yet --
  the paper is the next patch -- and no arithmetic changed.

- **The calendar is on every date field the shop types into.** m97 put a month grid beside the
  financial year box; this puts the same grid everywhere a date is typed by hand, because a date
  is the one thing in the window that has to be remembered exactly: **the entry form's date**, a
  document's date, the voucher list's from/to, a report's from/to, the chart's "as on", the edit
  log's from/to, the clarification worksheet's from/to and its "cleared on". Same box, same
  button in the same place, so a shop learns it once.

  The pattern is one line per field (`calendar::date_field`) and the grid's state lives in the
  window's own memory, keyed by the field's name *and* where it is drawn -- which is what lets
  two dates in one filter row have two grids instead of one shared between them. A day picked
  **marks the box changed**, so every screen that reloads on `.changed()` (all of them) reloads
  for a picked day exactly as it does for a typed one; that is asserted, because a picker that
  writes the string but not the reload is a picker that looks broken. The month in **GSTR-1 / 3B
  is deliberately left alone**: it is a month, not a day, and a day grid would put `2026-12-01`
  into a field that reads `2026-12`. No schema change, no engine change.

- **A calendar beside the financial year box.** Creating a company asked for the year start as
  text -- `2026-04-01`, the one shape the engine reads -- and a shopkeeper who typed `1-4-2026`
  got the engine's refusal and nothing else. There is now a **Pick a day** button beside the box
  that opens a month grid: Monday first (how a calendar is read here), six rows always (so the
  button under it does not move while a hand is on its way), arrows for a month and a year at a
  time, and the day the box already holds shown as picked. The box stays -- typing a date you
  know is faster -- and both write the same string, so `company::create` reads one thing.

  The edge cases, and where they are answered: the **calendar itself is the engine's**, not a
  second opinion -- `bookself_core::dates` gained `weekday` (0 is Monday) and made
  `days_in_month`/`is_leap_year` public, so a **29 February** is offered in 2028 and not in 2026
  or 2100, and `add_years` already clamps 29 February to the 28th when the year after it has no
  29th, which is what `fiscal_year_range` hands the voucher rules. The grid **opens on the month
  the box holds**, or on this month when the box is empty or holds something that is not a date
  (that refusal stays with the engine, and the typed text is not thrown away). The walk **stops
  at 2000 and 2100**, so a slip of the keyboard cannot leave a shop in the year 9999. A month
  with four week-rows and one with six draw the same height. No schema change, no engine rule
  changed: two functions in `dates` became public and one was added.

### Fixed
- **Two tests that were never run, and the Hindi copy of the bill.** `tests/bill_html.rs` builds a
  `Labels` by hand so a Hindi sheet can be printed without the window. m102 added the
  order/challan/lorry block and the sums to that struct and the test's list was never extended, so
  the test binary stopped compiling -- `cargo run` did not, which is how it went two milestones
  without being seen. Fixing it let the whole suite run for the first time since m102, and found
  three more: a GSTIN written with fourteen characters in five places (a GSTIN is fifteen, so the
  PAN read off it was `None`), the charges and the TCS never being written because the `INSERT`
  they belong to had not been given the new columns, and the buyer box, which the paper now takes
  from `bill_to_party` rather than `bill_to`. The Hindi sheet prints both boxes in Hindi again.

- **The bar fits a shop's screen, and every screen is still reachable.** It drew one button per
  screen and one more per voucher kind -- 27 of them, in a single row -- so on a 1366-wide laptop
  the last ones ("Settings", "Orders & challans", every voucher tab after "Receipt") were laid out
  past the right edge with nothing to scroll them into view. Ctrl+K found them; a mouse did not.
  The bar is now **eight buttons**, four of which open a short menu on a rest of the pointer: New
  voucher (the eight money vouchers), Books (trial balance, vouchers, clarification, exceptions,
  edit log), Masters (ledger masters, chart of accounts, items, recurring, orders & challans, my
  shop), Setup (backup, import / export, settings). What lives under which button is a **table**
  (`crates/bookself-app/src/nav.rs`), not a run of `if`s in the drawing code, which is what lets a
  test walk `Screen::ALL` and fail if a screen is on the bar twice or not at all -- so a screen
  added later cannot ship unreachable. Two words for one screen became one: the trial balance is
  "Trial balance" on the bar *and* in the go-to list (it used to be "Ledgers" in one and "Trial
  balance" in the other). No schema change, no engine change, no figure moves.
- **The security check is green again, and says why it is green.** `cargo deny` had been red on
  every push since the window's dependency tree grew, for three different reasons that looked
  like one. The **licences**: the egui window brings Boost (the Windows clipboard), the SIL Open
  Font licence and the Ubuntu font licence (the fonts it draws with) -- all permissive, all now
  allowed with a line each saying which crate and why, because "it compiled" is not a licence
  decision. The **wildcard**: `bookself-app` depends on `bookself-core` by path, which is one
  workspace at one version and not the crates.io wildcard the check hunts; both crates now say
  `publish = false` -- which was true anyway, cargo will not publish a path dependency -- and
  `allow-wildcard-paths` lets the check agree. And the **advisory**: `ttf-parser`, which egui
  reaches through `ab_glyph` to draw text, is declared unmaintained (RUSTSEC-2026-0192) with no
  safe upgrade -- unmaintained, not vulnerable, and Bookself does hand it font files (the
  Devanagari scan), so it is ignored *with its reason written down* rather than silently. When
  egui moves to `skrifa` that line goes. No code changes, no schema change.

## [0.11.0] - 2026-12-28

The release that closes the last two rows of the Tally list. A **group voucher register** answers
the question a shop asks when a heading on the trial balance looks wrong: press the group and the
vouchers behind it are listed -- the group and every group under it -- a cancelled voucher struck
through and out of the total, and a document on no group at all, because it posts no legs. And a
**reversing journal**: the entry stands and its own opposite stands beside it, dated the day it is
taken back, numbered in its own `RJ-` series so the journals beside it are never consumed, asking
for a reason and refusing a date before the one it reverses -- the pair written in one
transaction, the link held by the books, and neither half cancellable on its own. Nothing in these
tables is left open any more. Schema **v14**. **611 tests.**

### Added
- **Reversing journal: an entry and its own opposite, dated the day it is taken back.** Every other
  way a wrong entry leaves the books in this app erases it -- a cancellation takes the voucher out
  of the figures and keeps the row, the notes put a *new* voucher against the old one -- and neither
  is what an accountant means by a **reversing entry**: the entry stands, the opposite stands beside
  it, and the books read the pair. `voucher::reversing_journal` posts **both at once, in one
  transaction** (`RJ-` series, its own numbering), so nothing posts itself later behind the
  shopkeeper's back when the app happens to be open on some future date -- that was the one open
  question and this is the answer: the reversal is written when you say so, dated when you say so.
  The pair is a link the books hold, not a sentence somebody has to read twice: schema **v14** adds
  `voucher.reversal_of`, and `voucher::reversed_by` reads the pair from the other end. Four rules it
  reads out loud: the reversal **needs a reason** (kept in its own narration, where every voucher
  keeps its words -- a cancel reason has a column because a cancellation empties the voucher, while
  a reversal is a voucher and speaks for itself); it **cannot be dated before the entry**, and like
  any other voucher it must sit inside the financial year; the **two-legs rule is untouched** (two
  different ledgers, an amount above zero, both sides equal) and a refusal writes **nothing at all**;
  and a reversed entry **cannot be cancelled on its own** -- the pair is the record, so the refusal
  names the way back (*"voucher JRN-0001 is reversed by RJ-0001; cancel that reversal first and the
  entry stands again"*), and cancelling the reversal frees the entry again. A books file from before
  opens, gains the column, and reads its old vouchers as "not a reversal". Nine engine tests: the
  pair and its swapped legs, the two series climbing independently, the trial balance back where it
  started on the reversal date, the reason, the two date refusals, the three two-legs refusals, the
  cancel guard both ways, the pair read off the journal register, and the carried-forward file. The
  window is the next patch; the engine is complete without it.
- **Group vouchers: every voucher that touched a branch of the chart.** A register answers *what
  is in the sale book*; this answers the other half of the question a shopkeeper asks while he is
  reading the chart -- *what has been written against this group* -- and a group is not an
  account, it is a **branch**: **Sundry Debtors** holds Ram Traders today and three more parties
  tomorrow, and **Current Assets** holds that plus the cash box and the bank. So the report counts
  a group **and everything under it** (`reports::group_vouchers`, `GROUP_VOUCHERS_NAME`), and it
  is a **report kind** (`group_vouchers`), not a screen, because that is where it gets its date
  window, its CSV and JSON, and the press on a voucher number that opens the day the voucher was
  written on for free -- the path m77 and m78 built, so there is one seam and not two. Three rules
  it reads out loud: a voucher is on the list **once** however many of its legs landed on the
  branch (the contra that moved cash into the bank is one line, not two, and its money is counted
  once); a **cancelled voucher stays on the list, struck through and out of the total**, which is
  the register's rule because this is a register asked of a group; and a document -- an order or a
  challan -- posts no legs at all, so **no group holds it**, the same reason it is on no trial
  balance. The header says what the branch is -- the group, its nature, and how many ledgers hang
  under how many groups -- and the window never moves that half, because a master is not dated.
  The **trial balance's group column is now a door**: press a group and you are standing in the
  vouchers behind that heading, one level above the ledger name beside it, with Back kept. No
  schema change. Nine engine tests -- the branch and its children, the voucher counted once, the
  void on the list and out of the total, a leaf group, a group nobody has posted to, the window
  against the masters, the two refusals, a document on no group, and the seam through
  `export::build` to the CSV, the JSON and the file name -- and three in `drill.rs` for the press.

### Fixed
- **The linter and the desk were using different compilers.** `rust-toolchain.toml` pins
  **1.89**, and every machine that opens this repository uses it -- but CI asked
  `dtolnay/rust-toolchain@stable` and ran whatever Rust shipped that week, so a push could
  fail on the runner with findings the desk never saw -- and the failures came in waves,
  because a crate that cannot be linted hides the crate behind it. Five CI steps now install
  the pinned toolchain, which is the whole of the change that matters: the same `cargo fmt` and
  the same `cargo clippy -D warnings` answer the same way in both places. What that had been
  hiding: two identical `FIGURE` arms in the search scorer, now one arm with a note saying why
  a typed amount and a typed date are the same hit; a `&**open` the compiler would have
  dereferenced anyway; three borrows the compiler would have taken anyway and one lifetime it
  can elide, in the report viewer; and figures written in **lakhs** (`1_00_000`, `-1_80_000`,
  `1_18_000`) in four places, which keep their grouping -- a shop says one lakh, not one
  hundred thousand -- with a documented exception instead of being flattened. Six files are
  formatted once by the pinned rustfmt. No behaviour changes.

### Upgrading
A books file from `0.10.0` -- or from any release before it -- opens unchanged and is carried
forward the next time it is opened, on its own: schema **v14** adds one column,
`voucher.reversal_of`, and every voucher already in the file reads as **not a reversal**, which is
exactly what it is. No voucher is retyped, no figure restated, and the reversals a shop posts from
here on sit beside the entries they take back rather than erasing them. Back up first, as always:
**Safety -> Back up now** writes a copy the restore knows how to find.

## [0.10.0] - 2026-12-28

The release where the app started showing its own work. Everything Bookself could already do
it can now put on a screen a shopkeeper reads: a **register for every voucher type**, a
**statistics** page that counts what the shop wrote and which day was the busiest, **outstanding
/ ageing** that says what is owed and how long it has been owed, the **doctor's seven
exceptions** for a file that has gone wrong, **clarification** marks for paper that has been
checked, and the **chart of accounts** as a tree that folds. A **figure is now a door**: press
it and you are standing inside the thing it counted, with the way back kept. There is a **key
map** with a chord for every screen and **SmartFind**, one box that finds a party, a bill, a
number, a date or an amount. Bills written in **dollars** are typed in the window, posted in
rupees, printed with both figures and settled with the exchange difference booked; the rent and
the milk bill can **come round again** by themselves; masters and vouchers **leave and come back**
through a file; every table remembers the columns the shopkeeper put where he wanted them; and
the app can now say **who** is at the keyboard -- an owner, and the hands at the counter, each
with a PIN, with the log carrying the name. Schema **v13**. **590 tests.**

### Added
- **People: who is at the keyboard, and what they may do.** One books file is one shop, and a
  shop is more than one person -- the owner, the muneem who posts the bills, the hand at the
  counter -- but until now the file had no idea who was typing: every line of the edit log said
  *what* changed and never *who* changed it, and any of them could void a bill or delete an
  account. Schema **v13** adds `app_user` -- a name, a role, a salted PIN -- and the log's new
  `user_name` column; a books file from before opens, gains both, and its older lines read as
  nobody's rather than borrowing a name. The window now opens on **"Who is posting?"**: pick the
  person, type the PIN, `Enter`. A file with nobody in it asks for the **owner** instead, because
  somebody has to be able to administer the file. **An owner may do everything; an accountant and
  an operator may post a voucher and keep the masters, and nothing that takes something away** --
  no cancelling, no deleting a ledger or an item, no restoring a backup, no importing a file, no
  changing the shop's details, no adding people -- and the rule is the engine's (`users::Role::may`),
  asked by the window rather than re-decided in it, so the buttons and the refusal cannot drift.
  (Today those two roles are the same set of permissions; shops name people that way, and the
  difference gets filled in when a shop asks for it.) Three more rules worth stating: the **last
  owner standing cannot be demoted or retired**, a name is one person however it is capitalised,
  and a PIN is four to six digits -- typed at a counter, not kept in a password manager. The PIN
  is stored salted and stirred, which is a way of not writing a PIN down, **not a lock on the
  file**: anyone holding the books can read them. What the PIN does is stop the wrong person at
  the keyboard, and what the name does is say who did what: every write now leaves the name on its
  log line, and the **Edit log** screen has a *Who* column. Signing in writes the name into the
  file's own settings, which is how the log finds it -- the window and the log read the same row,
  so the two cannot disagree. Ten engine tests: the role table, adding a person, a shared name, the
  PIN's shape, the right and the wrong PIN, the name on the line, the last owner, a new PIN, a
  retired person, and a pre-m79 file carried forward.

- **Statistics: what the shop did, counted.** A shopkeeper asks *how much did I write this
  month* as often as *what is my profit*, and until now that answer was a hunt through six
  reports adding up rows by hand. There is a **Statistics** report now -- the thirteenth name in
  the picker, `statistics` in a file -- and it is built the way the registers were: **a report
  kind, not a screen of its own**, so the date window, the F12 column chooser, the breadcrumb and
  Back, the CSV / JSON export and the file naming all come from the path m68-m70 built. One walk
  of the vouchers answers everything it shows, so the counts cannot disagree with each other the
  way two queries would: **one row per kind that did something** (in the order the voucher screens
  list them, nothing for a kind nobody used), with its live count, its cancelled count and the
  rupees it moved; the **masters** counted beside it -- ledgers, groups, items, and how many of
  those items are retired -- because a ledger is on the chart whether it was used this month or
  not, so **the window does not move them**; the **ledger lines** the live vouchers actually
  wrote; **how many days** the shop posted on and the first and last of them; and the **busiest
  day**, which is also a door -- pressing it opens that day's day book, since a month that looks
  wrong is usually a day that looks wrong. A cancelled voucher is counted once, as cancelled, and
  nowhere else: not on the days, not in the lines, not in the rupees -- the rule the register
  reads out loud. A document is counted (the paper was pushed) and moves no rupees. Seven engine
  tests: a seeded shop counted by hand, a cancelled sale, the window that moves the counts and not
  the masters, empty books that still have a chart, an order that is counted and worth nothing,
  a tie for the busiest day, and one that walks it through the export seam to the CSV and JSON.
  No schema change.

- **Registers: one per voucher type, and a report like any other.** The voucher list could
  already filter itself to one kind (Stage A), which answers *what is in the sale book* while the
  shopkeeper is posting; it does not answer *show me the sale register for Diwali week, and let me
  write it out*, because a voucher-list filter is not a report: it has no window, no columns, no
  file, and no way back to a figure. So the eight registers (sale, purchase, payment, receipt,
  contra, journal, credit note, debit note) are now **report kinds** -- `sale_register` ..
  `debit_note_register`, the thirteenth to twentieth entries in the picker -- rather than a new
  screen. Everything the reports screen already does then comes free and cannot drift: the date
  window, the F12 column chooser, the breadcrumb and **Back**, a press on a line opening the day
  the voucher was written on, and CSV / JSON with the file named after the register. The engine
  owns the rules (`reports::register`): **one kind only, oldest first**; the total is the total of
  the vouchers that still stand, with a **cancelled voucher on the list, struck through and out of
  the total** -- the register is the one place a void stays visible, and the foot says *"1 live of
  2"* in words because a struck-through line nobody explains is a line somebody adds up by hand;
  the **particulars** column is the bill's party where there is a party (the debtor on a sale, the
  creditor on a purchase) and the two legs where there is not (`Bank / Ram Traders` on a receipt),
  so no line is an empty column beside a figure; and a blank date box is *no window*, not the year
  zero. The three documents -- order and challan -- are refused by name rather than answered with
  an empty list, since their register lives on the documents screen. No schema change. Eight
  engine tests over one kind at a time, the party and the legs, a cancelled line, the window,
  empty books, a refused document, a blank and a wrong date, and one that walks the register
  through the export seam to the CSV and the JSON envelope.

- **The key map, and a way to reach every screen without a mouse.** The chords were scattered --
  `F1` and `Esc` read in the window, `Alt+S` read inside the voucher form -- and the help window
  was a hand-written list of five lines that promised what the code had to remember to implement.
  The map is now **one table** (`keys::MAP`): the chord, the key, what it does. The window asks
  that table what a press meant, the voucher form asks it whether this is the chord that posts,
  and the help window *draws the table itself* -- so a chord on screen is a chord that is wired,
  and a test holds the two together (`every line of the map is a key the window listens for`,
  `the map and the reader are the same table`). Two chords are named without being answered here:
  `Tab`/`Shift+Tab` (egui walks the fields of whatever form has the keyboard) and `F12` (the
  reports screen reads it, because the column chooser belongs to the table on screen). New:
  **`Ctrl+K` opens a "go to" list of every screen**, narrowed by typing in either language --
  `बैंक` finds the bank -- with `↑`/`↓` to choose, `Enter` to go and `Esc` to leave; the list is
  `Screen::ALL` in the order the bar draws them, and a test asserts every screen is on it exactly
  once, because "reachable by keyboard" is the whole point. The nine digits keep the mapping they
  had (`Ctrl+1` .. `Ctrl+9`), the map says where they stop, and `Ctrl+K` takes over from there.
  Eight app tests over the table, the chords, the palette's narrowing, wrap-around and clamping.

- **Exception reports: the doctor's seven checks, and the rows behind them.** "Check my books"
  has always answered in one sentence per check -- *"12 voucher(s) with fewer than two lines"* --
  which is the right shape for a summary and useless to a shopkeeper with twelve exceptions on
  the screen: there was nothing to press and nothing to work through. The engine's run now builds
  two readings of itself. The lines are untouched (`doctor`, same seven checks, same words, same
  `DoctorReport`), and beside them comes a row per hole: **what** is wrong, **which** voucher,
  entry or number it is, the day it was written on, the rupees at stake, and which check found it.
  A new **Exceptions** screen reads that list: the summary line, the seven checks with their own
  sentences, a filter over the kinds the run actually found -- broken reference, entry with
  nothing above it, unbalanced voucher, voucher with too few lines, shared number, trial balance --
  and a row that opens the day or the account it is about, down the same drill path as a pressed
  figure (a new `ReportView::open_day` mirrors the ledger walk, so Back returns to the list).
  Seven engine tests over a clean file, a tampered voucher on the day it was written on, a
  voucher stripped of its lines, a duplicated number, a line whose ledger was deleted from under
  it, the ordering, and the promise that the lines and the rows are one run. Read-only: nothing
  here repairs anything, and no schema change.

- **Clarification: the mark a bookkeeper puts on a voucher once the paper has been checked.**
  The bank statement screen could line a CSV up against the books and say which cheques the bank
  had not seen, and nothing it found could be written down: the next person to open the file
  started from nothing. A **Clarification** screen now keeps that answer. Pick a period, pick
  *still to check*, and the worksheet lists one row per money voucher -- date, voucher, what it
  says, its total -- with a button that marks the row as looked at, a day the paper agreed on
  (a cheque's clearing day, when there is one) and a free note. The line above the table counts
  up as the work is done: *38 of 52 vouchers looked at; 14 still to check.* A mark can be taken
  off again, and a second look replaces the first rather than piling up. Schema **v12** adds one
  small table, `voucher_clarification` -- and the mark is deliberately *not* part of the books:
  no report reads it, no figure changes because of it, and the engine's own write is the only
  thing that ever touches it. A cancelled voucher cannot be marked (it is out of the books,
  there is nothing left to check), a mark made before a cancellation stops counting, and a day
  that is not a day is refused rather than guessed at. Every mark and every removal leaves a
  line in the edit log, so the worksheet is backed by the same audit trail as the rest of the
  books. Ten engine tests -- the mark round trip, one row per voucher, a mark that moves no
  money, the cancelled voucher, the period's counts against the filter's rows, the unmark, a
  complete month, a refused day and a stranger's voucher -- and the screen offers the same three
  filters in both languages.

- **One screen for everything that leaves the books and everything that comes back.** The
  masters screen's toolbar has been able to write `masters-*.json` and `vouchers-*.json` since
  m66, and to read either of them back in by the `format` the file carries; what was missing was
  a place to stand and see both halves at once. **Import / export** is that place: the two export
  buttons, the file picker over the exports folder, and -- the part that matters -- a **Check**
  button that reads a file and says what is in it *before* anything is written. A masters file
  reads out as *21 groups, 34 ledgers, 12 items*; a vouchers file as *120 to arrive, 3 cancelled,
  2 documents left behind*, with the paper named out loud because a shop that expects its
  challans to arrive should hear that they will not. Nothing is imported that has not been
  checked in this session, changing the picker forgets the answer, and the button that writes
  appears only under a check that succeeded. The folder, the two writers, the reader and the
  words moved into `exchange.rs`, so the hub and the old toolbar are two doors onto one
  implementation rather than two implementations; the toolbar behaves exactly as it did. Six
  app tests: a masters export checks out as 21 groups and 14 ledgers (the seed's twelve plus the
  two parties the test's bills created), a vouchers export as one live and one cancelled, a file
  is read by its format and not by its name, a stranger's file is refused before anything is
  written, the picker offers only the names this build writes, and the check's lines carry the
  counts in both languages. No schema change, no engine change.

- **The chart of accounts: the whole tree, and what each group stands at.** The trial balance is
  the books read ledger by ledger; this is the same books read the way Tally Prime draws them --
  `Current Assets` with `Cash-in-Hand`, `Bank Accounts` and `Sundry Debtors` folded under it,
  each group carrying the total of everything below it -- and it is the one screen that shows a
  group nobody has filed anything under and a ledger with nothing in it, because a chart of
  accounts is about the shape of the books and not the money in them. `coa::chart` reads the
  tree from the database's own `account_group.parent_id` (a group the shop added sits where the
  shop put it) and the figures from `reports::ledger_balances` -- the same call the trial
  balance makes -- so the foot of the chart and the foot of the trial balance are one figure;
  there is a test that holds that equality with a taxed sale, a credit sale and a receipt in the
  books. Groups come out depth-first, parents before children, siblings in seed order; the
  screen indents by depth, folds a group with `+` / `-`, keeps the folded group's figure
  visible, and every ledger row is a door: pressing it opens that account's statement on the
  reports screen, with the chart in the trail so **Back** returns to it. A ledger with no
  balance is on the chart and not on the trial balance, which is the difference between the two
  screens in one line. Twenty-one tests: six on the tree itself (a group whose parent is gone
  drawn at the top, a ledger whose group is gone left out, a parent chain that loops not running
  away), nine on the engine against real vouchers (`as on` leaving a later bill out, a cancelled
  bill out, alphabetical ledgers, one shop's chart not another's), and six on the screen's lines
  (folding hides the ledgers and the child groups and keeps the figure). No engine figure
  changed: the chart is another way of reading, not another way of counting.

- **The edit log: what changed, when, and by what.** Every write the engine is willing to make
  now leaves one line in a new table (schema **v11**): a ledger created, altered or deleted --
  with the fields that actually moved, *name "Ram Traders" -> "Ram Traders & Sons"; opening
  0.00 -> 75.00* -- an item created, re-rated or retired (*active -> retired*), a voucher posted
  with its number, day and figure, and a voucher voided with its reason. The line is written
  **by the write it describes, after that write has succeeded**, so a refused change leaves no
  trace: a rename the engine rejects, a second cancellation, an alteration that changes nothing
  -- none of them log anything, which is the half that makes a log worth reading. There is a new
  **Edit log** screen with its own window (`NavEditLog`, newest first, the year so far by
  default), and the log is a plain table so it travels with the books file. Fifteen engine tests
  cover the lines and the silences. This is not a financial report: it explains the books, it is
  not part of them, and no figure on any report reads it.

- **F12: the table you asked for, not the one this build ships.** Press **F12** -- or the
  **Configure** button beside *Run* -- and the reports screen opens a chooser for the table in
  front of you: tick a column to hide or show it, nudge it left or right with the arrows, or
  **Reset** back to the shipped layout. Three tables carry optional columns today (trial
  balance, day book, stock summary); the rest show what they show, because every column on them
  is part of the answer, and the chooser says so rather than pretending. The choice is kept with
  the books, in `app_meta`, one row per table, so configuring the day book cannot move a column
  on the trial balance, and it is still your table when the file is opened next month. The rules
  are the part that can be wrong, so they live in `columns.rs` away from egui with eleven tests:
  the last visible column cannot be hidden (a table with no columns is not a choice), a column
  brought back comes back at the end, the arrows stop at the edges, a stored choice survives a
  build that renamed a column, a value that names no column we know is treated as no choice at
  all, and one table's choice is not another's. Nothing in the engine changed: the columns are
  drawn from the same reports as before. Four labels are new in both languages.

- **One box that finds anything.** The reports screen grew **SmartFind**: a shopkeeper types the
  word he remembers -- a party, an item, an HSN, a voucher number, a narration, an amount, a date
  -- and gets one list of everything the books call by that name. Every hit says what it is and
  one line about it (a ledger's group, an item's HSN and unit, a voucher's date, kind and total),
  and every hit is a door: a ledger opens its account, an item opens its ledger, a voucher opens
  the day it was written on -- the same doors m68 built, so a search never leads somewhere a
  report cannot. The ranking is plain and predictable rather than clever: an **exact** name
  before a **prefix**, a prefix before a **mention**, a voucher's number typed in full before
  anything else, and an amount or a date only when the whole query is a figure. A cancelled bill
  is still found and says **cancelled**, because the one thing a shopkeeper looks for by number
  is often the bill he has just voided. Ties are settled by name, so the list does not shuffle
  between keystrokes. `search::find` is the engine's -- fourteen tests: exact-before-prefix,
  capitals, an HSN, a retired item, a number, a narration, an amount, a date, a cancelled bill,
  an empty box, nothing found, the limit, and the tie. Three labels are new in both languages.

- **A figure is a door.** Every row on the reports screen that stands for something the books
  know by name can be pressed: a ledger name on the trial balance, profit and loss, balance
  sheet, GST summary, cash flow or funds flow opens **that ledger's own account**; an item on
  the stock summary opens **its ledger**; a party on **Outstanding / ageing** opens their
  account, bill by bill; and a date on a statement or on an item's moves opens **the day book
  of that day**, where the voucher itself is. The window keeps the dates it was reading over,
  drops the narrowing the new report cannot use (so a ledger name never leaks into an item
  ledger), and grows a **breadcrumb with a Back button** -- after two presses the report on
  screen is rarely the one the picker names, so the line says where the screen actually is.
  The rule that decides which row opens what lives in `drill.rs`, away from egui, so it is a
  value that can be tested without a window: eleven tests for the drill itself -- what a ledger
  opens, what a movement opens, the window surviving the press, a blank name opening nothing,
  Back returning to the report it came from, and the trail keeping the newest steps and not the
  afternoon. Two labels are new in both languages. Nothing in the engine changed: a drill is
  another report, not a second way to read the books.

- **What is owed, and how long it has been owed.** A new report, **Outstanding / ageing**, reads
  both sides of the books at one date: one grid of debtors and one of creditors, each row a
  party with its total and then five columns -- `0-30`, `31-60`, `61-90`, `91-180`, `180+` -- and
  a totals row underneath. The books keep no bill-wise reference for a party -- a receipt is a
  credit to the ledger, not to an invoice -- so the engine ages **oldest bill first**: every
  receipt settles the oldest open rupee, a part payment leaves the rest in the bucket it was
  always in, and an advance shows **below the zero line in the first bucket**, because it is not
  old, it is simply not ours. A bill dated after the day being read is not outstanding yet, a
  cancelled bill is never chased, the opening balance is dated the day the books open (so it is
  as old as the books), and the biggest party is at the top. Both sides come out of one call, so
  the screen and the file cannot disagree: `outstanding` is the twelfth kind in the export
  picker, its CSV is `Type,Party,Total,` then the five buckets with an *As on* row and a total
  per side, and the screen heading says which day the ages are counted from. Eleven engine
  tests. Rolled-up figures, drill-down from them, and an ageing chart are not this patch.

- **A bill written in dollars carries its item lines.** The refusal that stood here since the
  engine landed -- *a bill in USD carries no item lines* -- is gone, and the line keeps both
  figures: `rate`/`amount` in the money the bill states, exactly as typed, and
  `base_rate`/`base_amount` in rupees, written once on the way in at the bill's one rate. Schema
  **v10** adds those two columns with a zero default, and every rupee reader -- the shelf, the
  item ledger, the printed item table -- asks for the base figures and falls back to the bill's
  own when they are zero, which is every line posted before this patch, so an old books file
  opens unchanged. Converting each line on its own can leave a paisa over; that paisa goes on the
  largest line, so the lines add up to the rupee value of the goods to the paisa and the stock
  book cannot drift from the bill. The discount and the round-off are stored in rupees too, which
  is what the printed bill and table 12 of the return read. Four new doors
  (`sale_`, `purchase_`, `credit_note_`, `debit_note_with_items_in_currency`), the entry form
  posts through them, and the vouchers file carries the bill's own figures and works the rupees
  out again on the way in. Three tests, one of which replaces the refusal test.

- **The statement says which currency, and the dashboard says what the rate cost.** The party
  ledger statement grew the same `USD @ 83.25` column the day book has -- in the window and in
  the CSV, filled from the voucher the row belongs to, with the figures beside it rupees either
  way -- so a shopkeeper reading an account can see which of its bills were written abroad
  without adding up anything. The dashboard grew a **forex gain / loss** card, read from the
  Exchange Difference balance: the gain when it is a credit balance, the loss when it is a debit
  one, and **no card at all** until the shop has settled a bill written in another currency --
  a zero on every new shop would only raise a question it cannot answer. And **All amounts in
  INR**, one quiet line at the foot of the reports screen and at the foot of the entry preview --
  under the figures, where a printed statement puts it -- so no screen ever leaves a rupee
  figure looking like a dollar one. Two labels are new in both languages. Two
  tests, and the statement-CSV and snapshot tests now pin the new column and the empty case.

- **A bill in dollars can be typed in the window.** The entry form grew one row: the **bill's
  currency** (empty is the books' own rupees, and the list is the engine's own seeded list, so a
  currency this build cannot convert is never offered) and, when one is picked, the **rate** --
  *rupees per unit, e.g. 83.25*. The preview is converted with it: `voucher::quote_at_rate` turns
  the quote the form already had into the figures the post will write, every leg at the one rate
  and the paisa the rounding leaves over folded into the round-off figure exactly as the post
  folds it into the round-off leg, so the window cannot promise a number the books will not take
  -- which `tests/forex.rs` now holds the two against each other to prove. Posting goes through
  the engine's foreign door (`sale_in_currency` and its three twins), and the one refusal the
  engine makes is made in the window's own words before anything is written: *a bill in USD
  carries no item lines*. The **My shop** screen shows the **books currency** (INR) as a fact,
  not a setting -- every report, return and ratio is in rupees, and a base currency a shop could
  change is a way to be wrong on all of them at once (D1). Three labels are new in both
  languages. Three tests.

- **The paper says both figures.** A bill written in another currency now prints what the
  customer owes and the rupees the books hold, on all three papers (A4 sheet, 58 mm roll, text
  copy): one line under the total -- *"Billed in USD 118.00 at 83.25 = Rs 9,823.50"* -- because a
  bill that shows only one of the two is a bill somebody has to re-type. The line is printed from
  the figures on the voucher, so it says what the first print said; a rupee bill prints nothing
  extra. The **day book** gained a currency column (`USD @ 83.25`) in the window and in its CSV,
  and the GSTR-1 owes nothing to the foreign work at all -- it is already in rupees at the
  invoice's rate, which is now pinned by a test rather than by a promise: 100 dollars of goods
  and 18 of tax at 83.25 file as 8,325.00 and 1,498.50. `bill::Bill` carries the currency it was
  written in (`fx`), so the two figures travel together to every paper. Two labels are new in
  both languages (*Billed in*, *at*), and so is *Currency*.

- **A bill in dollars, and the rupees it becomes.** A shop that exports bills in USD and files in
  rupees, and until now Bookself had one currency everywhere. A voucher carries the currency it was
  **written** in, the rate it was converted at, and its own total -- `currency`, `fx_rate_micro`
  (rupees per unit, in millionths: 83.25 is `83_250_000`) and `fx_total` -- while its ledger legs
  stay rupees, always. That is the point of it: **no report, return or ratio changes a single
  number**, because nothing new is posted; the three columns are what the bill says about itself.
  `voucher::sale_in_currency` (and the `purchase_`, `credit_note_` and `debit_note_` twins) builds
  exactly the legs a rupee bill builds and converts them at **one rate**, rounded half-up per leg,
  with the paisa the rounding leaves over going to the **Round Off** ledger instead of into a
  customer's balance. The rate is typed, never fetched: a currency with no rate is **refused**,
  `INR` is refused (the books' own currency is not a foreign one), and an unknown code is refused
  by name. `fx::settle` closes the other half -- what the bank actually paid against what the bill
  was worth -- with **one journal against Exchange Difference**, so the customer's account lands on
  zero and the cost of the currency is a line a shop can read; paid exactly, nothing is written.
  One refusal is deliberate and named: **a foreign bill carries no item lines** in this patch,
  because the shelf is valued in rupees and one line cannot be in two currencies at once -- the
  lump-sum export invoice posts, goods-added-to-a-foreign-bill is the next decision. Schema **v9**
  adds the `currency` table (seeded, INR the one base row) and the three voucher columns, with no
  rebuild and no backfill: an old books file opens as a file of rupee vouchers, and
  `bookself.vouchers` gained the same three fields with defaults, so a file written before v9 still
  imports. Engine only -- the paper, the extra report column and the entry form are the next two
  patches. `docs/forex-scope.md` records F1--F4, D1--D4 and the item-line decision. Twenty new
  tests -- seventeen in `tests/forex.rs`, three in the module.

- **Vouchers that come round again.** The rent, the milk bill, the accountant's cheque -- a shop
  types the same six vouchers every month, and now it types them once. A **recurring voucher**
  is a template: one of the six money vouchers (a sale, a purchase, a receipt, a payment, a
  contra, a journal -- never a document and never a note), its ledgers by name, its amount, its
  cadence in days and the date it next falls due. `recurring::post_due` posts what has come due
  **through the entry form's own door**, so the number series, the GST split, the round-off, the
  financial-year guard and the audit trail are the engine's, and `recurring.rs` contains no
  arithmetic at all. Three rules are deliberate: **nothing posts itself** (the shop presses a
  button -- a books file that invented vouchers overnight is a books file nobody could defend),
  **a missed month posts once and lands in the future** instead of five catch-up vouchers the
  accountant has to reverse, and **a template the engine refuses keeps its date** while the
  others post, so the shopkeeper is told which one it was and can fix it. Schema **v8** adds the
  `recurring` table (one table, one index, no rebuild); `docs/recurring-scope.md` records the
  nine decisions, including why "monthly" is thirty days. Eight tests. The screen is next.

- **The Recurring tab.** The engine from the patch before it now has a face: a **Recurring**
  screen in the nav bar that lists every template -- the ones that have come due first -- with
  its type, its ledgers, its amount, its cadence, its next date and the voucher it made last
  time. **Post what is due** is one press and says what happened (*"Posted 2 voucher(s),
  nothing refused"*); every template the engine refused is listed underneath with the engine's
  own reason, so a renamed ledger shows up in the window instead of being swallowed. **Pause**
  keeps a template's date and its history, **Delete** keeps the vouchers it posted, and the form
  below makes a new one out of a name, one of the six money vouchers, its ledgers, an amount, a
  cadence in days and the date it first falls due. The screen adds no rule of its own: a blank
  amount and a 400-day cadence are refused by the engine, in the engine's words.
- **The vouchers file: the transactions out, and back in.** The masters carried a shop's
  vocabulary; nothing carried what the shop *did* with it. `bookself.vouchers` is that file:
  every voucher with its type, number, date and narration, its **ledger legs by name** with
  their side and amount, its **item lines by name** with a positive quantity and rate, the
  bill's discount and round-off, and -- when it was cancelled -- when and why. It comes back
  through the new `voucher::replay`, which **re-derives nothing**: the legs are the legs, so a
  sale of 1,000 on the old machine is a sale of 1,000 on the new one, not a sale this build
  would have calculated differently today. The engine still decides -- the two-legs rule, the
  balance, the financial year, the number and the stock movement all go through `insert`, and
  a ledger or an item the target does not have is refused by name. Three rules are deliberate:
  **empty books only, and the same shop** (a number means what it means because nothing else
  has it), **a cancelled voucher arrives cancelled** with its reason so the audit trail travels
  with the books, and **orders and challans are reported and left behind** -- they hold no
  money, and a half-billed challan would move the same goods twice. The bill's
  `discount_paise` and `round_off_paise` travel as **columns**, so a replayed bill prints the
  same discount line without the round-off leg being written twice. A migration is **two files
  in this order** — the masters first, then the vouchers — because a voucher names ledgers and
  items and the import will not invent an account behind the shopkeeper's back; ask for the
  vouchers first and the refusal names the ledger it needed. The Ledger masters screen
  has an **Export vouchers (JSON)** button and **one** picker for both files; the import reads
  the file's own `format` field and sends it to the right engine, so nobody has to know which
  button a downloaded file wants. `docs/vouchers-file-scope.md` records the seven decisions.
  Twelve tests -- ten of them round-tripping real books paisa for paisa, one of them proving
  that a voucher posted from a file inherits the transaction it is given instead of opening a
  second one.
- **The stock master in the masters file.** A masters document carried the chart of accounts
  and its ledgers, which left a hole: a voucher line names an **item**, so a shop that moved
  its masters to a second install arrived with a vocabulary that could not describe its own
  bills. `bookself.masters` now carries the items too -- name, unit, HSN, GST rate, opening
  quantity and rate in milli-units and paise, and whether the item is retired -- sorted by
  name like everything else, so two exports of the same books are still the same bytes. The
  import is as strict with items as it already was with ledgers: an item this build would not
  create (a rate that is not a slab) is refused by `items::create`, an item that is already
  here with different figures is refused rather than overwritten, an identical one is counted
  and left alone, and a duplicate name in the file is refused -- all of it inside the one
  transaction, so a refusal leaves the books exactly as they were. The `items` key is
  **defaulted**: a masters file written before today still reads, and simply brings fewer
  masters. Seven tests; the import screen says how many items arrived, separately from the
  ledgers.

### Changed
- **The dependencies that were asking to be updated.** The five GitHub Actions the CI, the
  release and the security scan run on are now on their current majors -- `checkout` 7,
  `download-artifact` 8, `attest-build-provenance` 4, `dependency-review-action` 5 and
  `gitleaks-action` 3 -- and Dependabot asks for them as **one** pull request from now on
  instead of six, because they touch three workflow files that share one runtime. And
  `thiserror`, declared in the workspace on the very first day and **never used in a single
  line of Rust** (the error type writes its own `Display` and `Error`), is gone: a dependency
  nobody calls is a supply chain nobody reads.

### Fixed
- **`docs/tally-parity.md` was describing a younger app.** It still said credit and debit
  notes were "enum only", that sales orders, purchase orders and delivery challans were
  out of scope, that masters could not leave the app, and that a bank statement could not
  come in -- all four were built between `0.6.0` and `0.9.0`. The tables now say what the
  code does, and a new section says plainly what is actually left: vouchers as a document,
  a group vouchers register, a reversing journal, and the one item that waits on a decision
  (invoice import from a photograph).

### Upgrading
A books file from `0.9.0` -- or from any release before it -- opens unchanged and is carried
forward the next time it is opened, on its own: schema **v13** adds the people, the name on
every log line, and each earlier release's columns along the way, with no voucher retyped, no
figure restated and nothing taken away. The lines already in the edit log carry **no name**,
and show a dash rather than borrowing one: nobody wrote down who it was. A shop that wants the
log to name its people from here on signs in -- the first person on a file becomes the
**owner**, and an owner may add the rest. Back up first, as always: **Safety -> Back up now**
writes a copy that the restore knows how to find.

## [0.9.0] - 2026-12-27

The paper that comes before the bill. A shop can now record an **order** (either way), send the
goods on a **delivery challan**, and turn either of them into the bill with one button -- and
the challan is named on the bill the moment it posts, so the same quantity never leaves the
shelf twice. A document posts **no money**: it carries goods and a party, never a tax, a
discount or a total, which is why the return, the GST summary and every report read the bill
and nothing else. Orders and challans have a screen of their own (`Ctrl+9`) and print on the
same **three papers** a bill does -- A4, a 58 mm roll, a plain-text copy -- each of them saying
on its face that it is not a bill. Schema **v7** adds the three kinds, the party and the
billed-as number. **387 tests.**

### Added
- **Orders and delivery challans, on the engine's side (F3b, first patch).** A shop can now
  record what it asked for and what it sent before the bill was written: a **purchase order**,
  a **sales order** and a **delivery challan**, each with its own number series (`PO-0001`,
  `SO-0001`, `DC-0001`). They are vouchers with **no ledger legs** -- a document carries goods
  and a party, never money -- so the two-legs rule is unchanged for every sale, purchase, note,
  payment, receipt, contra and journal, and a document with no goods on it is refused. An order
  moves nothing at all; a **challan takes the quantity off the shelf** and leaves value, GST and
  the total to the bill, so the return can only ever read the bill. When the bill is written,
  `voucher::mark_billed` names it on the challan (`billed_as`) and the challan stops being a
  movement, which is how the same 2 kg does not leave the shelf twice; `unbilled_challans` is
  the list the shop chases. Schema **v7** adds the three kinds, `party` and `billed_as` -- one
  table rebuild, and an older books file is carried forward on open. Seventeen tests, and the
  three documents have names in both languages. The screens and the paper are the next patches.
- **The Orders & challans screen (F3b, second patch).** A tab of its own, `Ctrl+9`, with two
  lists in one place: **Orders** (a sales order or a purchase order, picked in the form) and
  **Challans**. Both take a party, a date, a narration and item lines -- pick an item, type the
  quantity and the rate, **Add line** -- and the table shows what each line is worth, in the
  engine's own arithmetic. Posting hands the document to `voucher::document` and says the
  number it got (`SO-0001`, `PO-0001`, `DC-0001`); a short shelf on a challan comes back as a
  note and never as a refusal. The list underneath is what the books hold, live and cancelled,
  with the goods value, the line count and the status a shop cares about -- **waiting for a
  bill**, or **billed as SAL-0007** -- and a cancel button that keeps the audit trail. Nothing
  on this screen posts money: that is the point of it. Nine strings in both languages, two
  tests. Turning an order into a bill and the paper itself are the next patches.
- **One button from a paper to the money (F3b, third patch).** Every live document in the list
  now carries the buttons the next step needs. **Make a bill** on an order or a challan carries
  its party and its goods to the entry form -- a sales order and a challan become a **sale**, a
  purchase order becomes a **purchase** -- with the taxable value left to the lines and the
  discount left alone. When the voucher posts, a challan is named on the bill in the same breath
  (`voucher::mark_billed`), so its status in the list turns from **waiting for a bill** to
  **billed as SAL-0007** and the goods stop being taken off the shelf twice. **Make a challan**
  on an order puts its lines into the challan draft on the same screen: an order is not consumed
  by sending the goods. And cancelling now asks **why** -- the reason goes into the audit trail,
  and a blank one is refused by the engine, in its own words. Four strings both ways, two tests.
  The paper itself is the last patch.
- **The paper the goods travel with (F3b, fourth and last patch).** An order or a challan now
  prints the same three papers a bill does -- the **A4 sheet** a shop files, the **58 mm roll**
  the driver carries, and the plain-text copy for a printer that wants bytes -- into
  `exports\documents\`, under the document's own number. The paper carries the shop, the party,
  the goods, what they are worth, and one line at the foot that a bill never has: *not a bill:
  no tax has been charged on this paper.* A cancelled document still prints and says so with
  its reason: a challan is the record of goods that moved, and the shop has to be able to show
  both. F3b is complete -- the orders and challans that were missing since 0.4.0 are now in the
  books, on the screen and on paper.

### Upgrading
A books file from `0.8.0` opens unchanged and gains what this release needs -- the three
document kinds, `party` on a voucher and `billed_as` on a challan (schema **v7**) -- the next
time it is opened: nothing is retyped, no bill already printed says anything different, and no
report moves, because a document posts no money. Nothing is taken away.

## [0.8.0] - 2026-12-27

The bill as the shop finally hands it over. A bill now carries a **discount** -- a percentage
or a figure in rupees -- taken off the **top, before the tax**, so the taxable value and the
GST on it fall together; and the total **rounds to the rupee**, the odd paisa going to the
**Round Off** ledger so the voucher still balances to the paisa (schema **v6**). And the bill
prints on **three papers from one `bill::Bill`**: the A4 GST sheet, a **58 mm thermal roll** in
a file of its own so the counter printer is set up once, and a **plain-text copy** 32 columns
wide with no rupee sign for a printer whose driver nobody has -- in English or Hindi, with the
shopkeeper's own warnings kept on the screen and off the customer's copy. **359 tests.**

### Added
- **The bill in the shop's own hands: a 58 mm thermal roll and a plain-text copy.** A bill now
  prints on three papers from the same books: the A4 GST sheet, a **58 mm roll** laid out for a
  thermal head (`@page { size: 58mm auto }`, one narrow column, the amount in words kept), and
  a **plain-text copy** 32 characters wide with no rupee sign, for a printer whose driver
  nobody has. The roll is its own file (`SAL-0001-2026-04-01-58mm.html`) so the counter printer
  is set up once instead of a paper size chosen at every bill; the text copy is written and
  never opened. Both carry every figure the sheet carries -- gross, discount, taxable,
  rate-wise tax, round-off, total -- because all three read the same `bill::Bill`, and the
  shopkeeper's warnings stay on the screen on all three. Two buttons beside **Print bill**:
  **58 mm roll** and **Text copy**. No new dependency, no thermal driver.
- **A discount and a round-off, taken where they belong.** A bill can now carry a discount --
  a percentage or a figure in rupees -- taken off the **top**, before the tax, so ten percent
  off a 10,000 bill is a 9,000 bill with 9,000 worth of GST on it: money the shop never asked
  for, not money it spent, which is why the discount has no ledger leg of its own. And the
  total now rounds to the whole rupee, the paisa between the exact figure and the printed one
  going to the **Round Off** ledger, credited when the bill was rounded up and debited when
  down, so the voucher still balances to the paisa. Both are remembered on the voucher
  (schema **v6**: `discount_paise`, `round_off_paise`) and both print on the sheet -- gross
  value, less discount, taxable, tax, round off, total -- so a reprint says what the first
  print said. The entry form asks for the discount as a percentage or as rupees and rounds by
  default, with the live preview showing every figure before anything is posted. Table 12
  spreads a bill-level discount over the bill's HSN rows in proportion to what each row is
  worth, so the return and the bill agree to the paisa. A discount larger than the bill, or
  one that takes the whole bill, is refused in the shopkeeper's own figures.

### Upgrading
A books file from `0.7.0` opens unchanged and gains the two columns this release needs
(`discount_paise`, `round_off_paise`, schema **v6**) the next time it is opened: nothing is
retyped and no bill already printed says anything different. Nothing is taken away.

## [0.7.0] - 2026-12-27

Inventory, and the paper it ends on. An item master with units, HSN codes and GST rates; item
lines behind every sale, purchase, credit note and debit note, with one invariant -- the lines
add up to the taxable value to the paisa, or nothing posts; a stock book replayed from those
lines at a moving weighted average, which is why a cancelled voucher puts the goods back and a
bill nobody itemised moves nothing; two stock reports; a window that can add an item, itemise
a bill and read the shelf; GSTR-1's Table 12, built from the same lines; the shop's own
address, phone and footer in the books (schema **v5**), with a **My shop** tab to type them
on; one voucher read as the customer's copy (`bill::Bill`), with the total written out in
lakh and crore; and that sheet printed from the shop's own browser, in English or Hindi, with
the HSN column a GST bill needs. **334 tests.**

### Added
- **The item master (first slice of inventory).** A shop can now say what it trades in: a
  name, a unit (`pcs`, `kg`, `box`), an optional 4/6/8-digit HSN code, a GST rate off the
  slab list, and an opening stock. Quantities are stored in milli-units and rates in paise,
  so 2.5 kg at ₹12.34 is exact and worth ₹30.85 to the paisa. **An item is not a ledger**:
  stock is a separate book, and nothing here posts anything. The schema goes to v4 -- `item`
  and `voucher_line` -- and an older books file gains both tables when it is opened. An item
  that has moved stock can be retired but not deleted; a test winds a file back to v3 and
  proves it carries forward. Thirteen tests. Lines, stock movements, valuation and the
  reports are the next patches.
- **Item lines, and a stock book that cannot drift from them.** A sale, purchase, credit
  note or debit note can now carry the item lines behind its taxable value, and one rule
  is an invariant rather than a warning: **the lines add up to the taxable value to the
  paisa**, or nothing is posted. Nothing new is stored twice -- what is on the shelf is
  replayed from the live voucher lines in date order at a moving weighted average, so
  cancelling a voucher puts the goods back and a voucher nobody itemised moves nothing.
  A shop is allowed to run **short** (a bag of rice is often sold before the bill comes):
  the quantity goes negative, the value sits at zero, the shop is told in a note, and the
  next bill that fills the hole sets the rate for whatever is left over. Eighteen tests.
- **The stock reports.** `reports::stock_summary` is the shelf in one page -- one row per
  item with its opening, in, out, closing, the value of what is left and the rate that
  value implies -- and `reports::item_ledger` is one item's statement over a period, an
  opening line and a closing line around every move with the balance running beside it.
  Both are built on the same replay the stock book uses (`stock::Stepper`), so a summary
  and a statement cannot disagree, and neither can disagree with the vouchers. CSV in plain
  decimal rupees for a spreadsheet, JSON in integer paise for a tool. Fifteen tests. The
  Items and Stock screens are the next patch.
- **The Items screen, and the stock reports in the picker.** A shop can now add what it
  trades in without leaving the window: name, unit, HSN, a GST rate off the slab list and an
  opening stock, with edit, retire and delete (and the engine's own refusal when an item has
  already moved stock). The shelf underneath the table is the stock book's own figure -- the
  closing quantity, the rate it implies, the total value and a count of the items that are
  short. `ReportKind` grows to eleven, so **Stock summary** and **Item ledger** are reports
  like any other: read on screen, exported as CSV or JSON, in either language. Thirty-eight
  new strings in both tables. Typing a quantity now goes through `items::parse_quantity`,
  which refuses a fourth decimal instead of quietly rounding it away. Four tests.
- **Items on a bill, in the entry form.** A sale, purchase, credit note or debit note can
  be itemised from the window: pick an item, type the quantity and the rate, and the line
  is added to a table that shows what each one is worth. The taxable value is no longer
  typed once the bill has lines -- it *is* their total, so the invoice detail and the
  ledger cannot become two different numbers, and the form hands the engine a `taxable`
  it already agrees with. The lines are checked before the preview draws: an unknown, a
  retired or a repeated item is refused in the engine's own words, and a short shelf is
  still allowed -- the note arrives after the post, the way it always did. Three tests.
- **Table 12: the HSN summary.** `hsn::summary` reads the month's item lines and the item
  master and answers what GSTR-1's last table asks: how much of each HSN code left the shop,
  in which unit (the portal's UQC: `kg` becomes `KGS`, an unknown unit becomes `OTH` rather
  than a plausible wrong one), at what rate, worth how much. A bill with several codes has
  its tax split across its rows by taxable value, and the paisa rounding leaves over goes to
  the largest row -- so a bill's rows add up to the bill, and the month's rows to the month.
  The table travels inside the return: the `hsn` section of the JSON file, and rows starting
  `12,` in the readable CSV. A bill nobody itemised cannot be in the table, so it is counted
  and the note carries what the month is missing -- told, never silently dropped. Nine tests.
- **The shop's own details, for the bill.** Four new columns on `company` -- address, phone,
  email and a footer for terms or bank details -- through schema **v5**, carried forward: a
  books file from `0.7.0` gains them the next time it is opened. They live in the books and
  not in a settings file, so a `.db` carried to another machine prints the same bill. Every
  field is trimmed, a blank clears it and `None` leaves it alone; an email has to look like
  one and a phone number has to be digits and the marks a person writes them with, with the
  refusal naming what was typed. Six tests. The printing itself is the next patch.
- **The My shop screen.** A tab of its own, not a corner of Settings: name and GSTIN shown
  read-only, then address, phone, email and a bill footer, with one Save. The screen parses
  nothing and validates nothing -- a blank box clears the field, an email that is not one is
  refused in the engine's words, and what comes back from the save is what the form shows, so
  the window and the books cannot disagree. Thirteen strings in both languages. Two tests.
- **The bill as data, and the amount in words.** `bill::Bill` reads one voucher the way the
  customer's copy reads it: the shop (from the file, not from a stale window), the buyer and
  its GSTIN, the goods with HSN and quantities, one rate-wise tax row, the total, and the
  total in words. `money::words` writes the Indian way -- "Rupees One Crore Twenty Three
  Lakh ... Only". A lump-sum bill prints one line and says it was never itemised; an item
  taxed at a rate the bill did not charge is named in the notes and left alone; a cancelled
  voucher and a journal are refused by number. Nothing draws yet: the paper is m45.
  Eleven tests in a new `bill` suite, five for the words. `voucher::get` reads one voucher
  by id.
- **The bill on paper.** `bill_html::to_html` writes the A4 sheet the customer takes away:
  the shop (address, phone, GSTIN), the buyer, one row per item with its HSN, quantity and
  rate, the tax rate-wise (CGST + SGST, or IGST -- never both), the total, and the total in
  words, with the shop's own footer underneath. The labels are handed in (`Labels`), so the
  same sheet prints in English or Hindi and the engine knows neither language; every
  character a person typed is escaped, so a customer named `Ram & Sons <script>` prints as
  a name. The shopkeeper's warnings print on the screen and are hidden on paper, next to the
  one button that does anything: **Print**, which is the browser's own dialog. Pick a
  voucher in the list, press *Print bill*, and the file is written to `exports\bills\` and
  opened in the default browser -- no new dependency, and Devanagari is shaped by the
  browser, which is the only print engine on a Windows counter that gets it right.
  Seven tests for the sheet, four for the window's side, three in the module.

## [0.6.0] - 2026-12-27

GSTR-1 and GSTR-3B, built from the books and checked against them to the paisa, with the
tables the books cannot answer left out rather than filled with a zero. 230 tests.

### Added
- **The returns, built from the books.** `gstr1.rs` writes a month's GSTR-1 in
  the shape the GSTN offline tool reads -- Tables 4A, 5A, 7, 8, 9B and 13 -- and `gstr3b.rs`
  writes the 3B worksheet keyed by the portal's own table numbers (3.1(a), 3.1(c), 3.2,
  4A(5)). The rate is not guessed: the seven slabs are tried with the same function the
  posting used and the one that reproduces the tax legs wins. Both refuse to write a file
  whose own tax does not equal the GST summary's, to the paisa, and both leave out what the
  books cannot express (HSN, reverse charge, amendments, exports, advances) rather than
  inventing a zero. The window has the screen behind `Ctrl+8`: a month field that defaults
  to this month, one button that builds both returns, the numbers on screen, three export
  buttons, and the engine's notes underneath -- in English or Hindi. Twenty-eight tests.

## [0.5.0] - 2026-12-27

The window in Hindi -- same books, same numbers, one screen of Devanagari -- with the
font borrowed from the machine instead of bundled. 202 tests.

### Added
- **Hindi.** 244 strings in Devanagari, one exhaustive table (a key without Hindi text is
  a compile error, not a gap a test has to find), a language picker on the Settings screen,
  and the choice saved with the books in `app_meta` so it comes back next time. The font is
  **borrowed, not bundled**: `fonts.rs` reads the folder the machine keeps its fonts in,
  ranks every file by what its name says (Nirmala UI, Mangal, Aparajita, Utsaah on Windows;
  Noto or Lohit Devanagari on Linux; Devanagari Sangam on macOS), and takes the best one --
  or whatever `BOOKSELF_FONT` names -- and
  installs it as the *last* fallback -- so Latin text keeps egui's own face and only
  Devanagari falls through to the machine's font. A machine with no such font keeps the
  Hindi option switched off, with the reason beside it, instead of showing a screen of
  boxes; and English stays pure ASCII, because the terminal preview still prints it to a
  Windows console. Five tests for the font lookup, one for the language codes, and the
  string tests walk both tables now.

### Fixed
- **The release build without the window.** `bank.rs` draws with egui, but the module was
  compiled into the engine build as well, so `cargo build --workspace --release` (no
  features) stopped on `unresolved import eframe` -- the release job in CI had been red
  since the bank screen landed, while the test job stayed green because it builds
  `--all-features`. The screen now sits behind `gui` like every other screen, and the
  default build is the engine again.

## [0.4.0] - 2026-12-27

Every screen TallyPrime's Gateway has, and a bank statement reconciled against the
ledger it belongs to -- except the four items that need a decision (Hindi, GSTR-1/3B,
inventory, AI invoice import). 196 tests.

### Added
- **Bank statement in, reconciled, never posted.** The Bank screen reads the CSV a bank
  hands you and lines it up against one ledger. The reader is forgiving about shape and
  strict about meaning: it finds the header below the account number and the period, keeps
  `"UPI/RAM TRADERS, JAIPUR"` one cell, takes two columns (withdrawal / deposit) or one
  with a `Dr`/`Cr` marker, and accepts `1,234.56`, `(500.00)` and `500.00 Dr` as amounts
  and `dd/mm/yyyy` as dates -- but a file with no date column or no amount column is
  refused with a reason, never guessed at. The reconciliation matches on amount with a
  date window (three days by default: a cheque written on Friday clears on Monday), and
  gives the three lists that matter -- **matched**, **only in the statement** (a bank
  charge nobody posted), **only in the books** (a cheque still in the post) -- plus the
  two closing balances and their difference. **Nothing is posted:** which ledger
  `UPI/RAM TRADERS/4471` belongs to is a judgement about the shop, not about the file, so
  the screen shows the two sides and the voucher forms stay the only way in. Twelve tests:
  nine in `tests/bank_statement.rs` over real bank shapes and a real ledger statement,
  two in the reader, one for `dates::days_between`.
- **Masters in:** a `bookself.masters` document can now be brought into a company, through
  the engine's own rules rather than the window's -- **empty books only** (a company with
  vouchers, cancelled ones included, is refused, because masters are the vocabulary those
  vouchers were read against), **the same shop** (name, financial year start, state code,
  and the GSTIN when both sides carry one), **the chart comes from the build** (a group
  this build does not have is refused, and so is a group whose nature or parent disagrees
  with it, so a hand-edited file cannot turn Duties & Taxes into an asset), **no surprises
  in the ledgers** (a ledger already here with different numbers is refused instead of
  overwritten; an identical one is counted and left alone, so importing twice is
  harmless), and **all or nothing** (one transaction, so a refusal leaves the books
  untouched). The Ledgers screen lists the `masters-*.json` files in the `exports` folder,
  imports the chosen one and says how many ledgers were new. Eight tests in
  `tests/masters_import.rs`, every refusal paired with a check that nothing was written.
- **Masters out:** the chart of accounts and its ledgers as a portable JSON document --
  `bookself.masters`, version 1 -- carrying names rather than database ids and integers
  rather than rupees-and-paise, with no timestamp so two exports can be compared with
  `fc`. The company's GSTIN, state code and financial year travel with it, so the file
  says how a voucher posted against those masters should be read. Exported from the
  Ledgers screen (**Export masters (JSON)**), written to the same `exports` folder as the
  reports; `Masters::from_json` refuses a document whose `format` or `version` it does not
  know, and refuses a ledger with no group. Vouchers are deliberately not in it. Seven
  new tests in `tests/masters_export.rs`. `appdirs::exports_dir()` is now one shared path
  instead of a copy inside the reports screen.
- **Funds flow:** a ninth report, and the last of the three analysis statements -- the
  sources and uses of working capital. Long-term accounts move funds (capital paid in, a
  loan taken or repaid, a fixed asset bought or sold), the period's profit is a source no
  voucher mentions, and the two sides add up to the change in working capital. The
  identity `sources - applications = closing working capital - opening working capital`
  is asserted against the short-term accounts read one by one off the trial balance, not
  against the statement itself. Exported like the others (CSV
  `Side,Particulars,Group,Amount`, JSON with `"kind": "funds_flow"`). Seven new tests
  in `tests/funds_flow.rs`.
- **Cash flow:** an eighth report, the statement an accountant reads before a loan
  application -- operating, investing and financing activities, the cash and bank
  balance at the start, the net change and the balance at the end. Every line is a
  voucher's other side read by its group, so each rupee on the statement traces back to
  a voucher, and a contra is correctly not a cash flow at all. `opening + the three
  sections = closing` holds by construction and is asserted against the cash and bank
  ledgers themselves. Exported like the others (CSV `Section,Particulars,Group,Amount`,
  JSON with `"kind": "cash_flow"` and `"class": "operating"`). Seven new tests in
  `tests/cash_flow.rs`.
- **Ratios:** a seventh report -- gross margin, net margin, current ratio, quick ratio,
  debtor days and creditor days -- read off the profit and loss account and the balance
  sheet, with the two figures behind each number so it can be checked by hand. A ratio
  with no divisor is blank, not zero. Exported like the others (CSV `Ratio,Value,Unit`,
  JSON with `"kind": "ratios"`). Five new tests in `tests/ratios.rs`.
- **Credit note and debit note entry screens:** two new tabs, each a goods form with the
  party, the taxable value, a GST rate and a place of supply, previewing the note's own
  reversed legs (`Credit note` shows Sales **Dr** and the output tax **Dr**) and posting
  through `voucher::credit_note` / `debit_note` with `Alt+S`. The voucher list's register
  picker now has live vouchers to show under those two types.
- **Credit notes and debit notes in the engine:** `voucher::credit_note` reverses a sale
  (Sales **Dr**, GST output **Dr**, party **Cr**) and `voucher::debit_note` reverses a
  purchase. They reuse the sale's and purchase's own rules -- same debtor/creditor groups,
  same tax ledgers, same intra/inter-state decision -- so a note and the voucher it
  reverses always agree, and the GST summary and the profit fall by a note without either
  of them knowing notes exist. `quote_credit_note` / `quote_debit_note` preview them, and
  the CRN/DBN number series were already there. Eight new tests in `tests/notes.rs`. The
  entry screens and the registers for these two types come next.
- **Dashboard:** a home screen with today's sales, cash and bank, receivables, payables,
  the voucher and ledger counts, and whether the trial balance tallies. Every figure is
  the engine's -- `reports::snapshot` plus one `voucher::summaries` call for the day's
  sales -- and all of it is computed in the same reload, never per frame. It is the first
  tab, and `Ctrl+1` now goes to it.
- **Exceptions on the dashboard:** the doctor's checks are shown without pressing
  anything -- a green "All N checks passed", or the failing checks with their detail.
- **Group summary:** a box on the Books screen rolls the trial balance up to its account
  groups -- group, nature, how many ledgers, total Dr and Cr -- from the same rows the
  trial balance draws, so the totals at the bottom are the trial balance's own. New
  `bookself-app::books` module, three tests, no engine change.
- **Cash / bank book:** the ledger statement's picker has a "Cash and bank only" box,
  which narrows it to the cash and bank ledgers -- Tally's Cash/Bank Book, pick the
  account and read it.
- **Registers:** the voucher list has a register picker -- sale, purchase, payment,
  receipt, contra, journal, credit note, debit note -- and the engine filters by type, so
  the title reads "Sale register", the page holds that register's vouchers, and the count
  and live total are the register's own. No new engine code: `VoucherFilter.kind`
  already existed.
- **Three usability fixes:** the reports tab opens on the year so far (financial year
  start to today) instead of a blank range, the voucher list has a search box that
  filters by number, narration or type without a database round trip, and the window
  remembers its size in the books file -- one write at most every couple of seconds.

### Changed
- **Docs that match the app.** `docs/getting-started.md` now starts with installing and
  using Bookself -- first run, every tab, the keyboard list, where the books live -- and
  keeps the developer path below it, with the real run command
  (`--features gui --bin bookself`) and the 137/138 test split. `README.md` and
  `CONTRIBUTING.md` show that same command instead of the one that fails on a two-binary
  crate, `ROADMAP.md` no longer calls the finished desktop UI "in progress", and
  `docs/tally-parity.md` maps TallyPrime's Gateway onto what exists here.

## [0.3.0] - 2026-12-26

### Added
- **Alt+S posts a voucher:** the entry screen takes the keyboard seriously -- the
  Post button shows its shortcut, F1 lists it, and nothing needs a mouse.
- **Windows installer:** `scripts/build-installer.ps1` plus an Inno Setup recipe (`installer/bookself.iss`) build a per-user `Bookself-<version>-setup.exe` that needs no admin rights and leaves `%APPDATA%\Bookself` alone on uninstall; the release workflow now attaches it to every tag. See `docs/installer.md`.
- **Ledger masters and a fuller first run:** create, edit and delete a ledger (opening balance, GSTIN, state code) with the engine's delete guard shown as the reason a ledger cannot go, and a first-run form that asks for the GSTIN alongside the state code and financial year.
- **Settings and crash logs:** one screen that names the books file and every folder around it (with an Open button), and a panic hook that writes `logs/crash-*.log` instead of dying silently -- plus F1 for the shortcut list and Ctrl+1 to Ctrl+5 to jump between screens.
- **Backup screen:** write a backup now, read the list with sizes, restore with an automatic safety copy, and a one-click check of the books -- plus a backup each time the app starts, with how many to keep.
- **Reports screen with CSV and JSON export (M3.1)** — a "Reports" tab picks any of the
  six reports, takes a date range (and a ledger for the ledger statement) and draws the
  result as a table: trial balance with its Dr/Cr totals, day book, ledger statement with
  opening and closing, profit and loss, balance sheet with its balance check, and the GST
  summary with net payable or credit carried forward. Each section shows its figure the
  way the CSV writes it, and the export buttons write `%APPDATA%\Bookself\exports\
  <report>-<date>.csv|json` and print the path.
- **One request, one report** — `export::ReportKind`, `export::ReportRequest` and
  `export::build` turn "trial balance from April to December" into the report itself, so
  the window, the terminal and the CSV cannot disagree about which date lands where.
  `Report::file_name` names an export after itself (`trial_balance-2026-12-26.csv`), and
  a ledger statement asked for without a ledger is refused with a sentence rather than a
  blank table. Eight tests in `tests/report_build.rs` build every kind.
- **Voucher list and cancel screen (M2.3)** — a "Vouchers" tab lists the books through
  `voucher::summaries`, with a date range, a "show cancelled" toggle and the live total
  of what is listed. Selecting a voucher opens a cancel box whose reason the engine
  requires; the cancel goes through `voucher::cancel`, so the voided voucher stays in the
  list with its reason and a CANCELLED badge. The audit trail is now visible from the
  window instead of only from the database.
- **Voucher list rows (M2.3 groundwork)** — `voucher::summaries` returns
  `VoucherSummary` rows (number, type, date, narration, total, cancellation state) for a
  `VoucherFilter`, with the total aggregated in SQL instead of loading every entry line:
  the day book and the cancel screen read the whole list in one query. `list` and
  `summaries` now build their WHERE clause from one helper, so a filter cannot mean one
  thing to the day book and another to the cancel screen. Seven tests in
  `tests/summaries.rs` hold every row to the voucher it points at.
- **Voucher cancellation** — `voucher::cancel(conn, id, reason)`. A wrong voucher is
  voided with a reason instead of being deleted, so the audit trail keeps it and the
  sequence of voucher numbers stays intact. Every report (trial balance, day book,
  ledger statement, P&L, balance sheet, GST summary, dashboard snapshot) ignores
  cancelled vouchers, so voiding one restores the figures from before it was posted.
  `voucher::cancelled` lists them for the audit screen, `voucher::count` counts live
  vouchers only, and `VoucherFilter::include_cancelled` opts a query back in.
- Schema **v3**: `voucher.cancelled_at` and `voucher.cancel_reason`. `db::init` now
  migrates an older file forward instead of only stamping `user_version`, so books
  written by v0.2.x open without a manual step.
- **Ledger masters can be corrected, but the books never lose history.**
  `ledger::update` renames a ledger, moves it to another group and fixes its opening
  balance. A rename is always safe (entries point at the ledger id, so every report
  follows), a duplicate name is refused case-insensitively, and moving a ledger that
  already has entries to a group of a *different nature* is refused — that would move
  its balance between the P&L and the balance sheet, which is a rewrite, not an edit.
  `ledger::delete` removes only a ledger no voucher has ever touched; cancelled
  vouchers count, so voiding one does not unlock its ledger. `ledger::entry_count`
  tells the UI how many lines stand in the way and the error says what to do instead:
  "Nil the balance with a journal voucher."
- **CSV + JSON export for every report** — `export::Report` wraps a trial balance, day
  book, ledger statement, P&L, balance sheet or GST summary and renders it with
  `to_csv()` / `to_json()`. CSV follows RFC 4180 (CRLF, minimal quoting) and writes
  plain decimals (`1234.56`, no `₹`, no digit grouping) so a spreadsheet reads numbers
  as numbers; the day book exports one row per entry line, which is what makes it
  sortable and pivotable. JSON is `{"kind": "...", "data": ...}`, pretty-printed, with
  amounts as the engine's exact integer paise. Nothing is written to disk: the engine
  returns a `String` and the app decides where the bytes go.
- **App crate with a string table and a terminal preview** — `crates/bookself-app`
  exists with two layers that survive the move to a window. `i18n` holds every
  user-facing string in one macro-built table (`Key` -> text), so nothing in the app
  types a label inline; a test walks the table and fails on an empty string, on
  non-ASCII text (a legacy Windows console cannot draw `₹`), and on a report kind
  without a label of its own. `preview` renders the trial balance, P&L and GST summary
  as fixed-width text, so the books can be used from a terminal today. `cargo run -p
  bookself-app` creates throwaway demo books under the OS temp folder, posts the same
  vouchers the engine tests assert against, prints the three reports and writes two
  CSV files next to the database. It never touches a real books file.
- **The window, first slice (M1)** — `crates/bookself-app/src/gui.rs` behind the `gui`
  feature: a company picker, the ledger list, the trial balance grid and an "add ledger"
  form, all driven by `bookself-core`, so the window computes no figure of its own. A
  fresh install opens the create-company form instead of an empty screen. The feature
  stays off by default so the engine tests never compile egui; CI builds every feature
  on every platform, which is why the Linux winit backends are enabled explicitly.
- **Entry-screen backend** — `voucher::quote_sale` / `voucher::quote_purchase` return
  a `GstQuote` (taxable, CGST, SGST, IGST, total, notes) without writing anything, so
  the voucher form can show live totals and the tax split while the user types; both go
  through the same `tax_for` / `split_cgst_sgst` / `is_intra_state` arithmetic as the
  post, and a test holds the quote to the posted voucher. `voucher::next_number_preview`
  shows the number the next voucher will get without reserving it, so an abandoned form
  never burns a number.
- **Voucher entry screen (M2.1)** — the window has Sale and Purchase tabs backed by
  [`bookself_app::entry`]. The form shows the number the voucher will get and asks for
  date, party, place of supply, GST rate, amount and narration; on every keystroke it
  quotes the engine (taxable, GST, total, and the Dr/Cr legs from the chart of
  accounts), so a wrong rate or an inter-state supply reads correctly *before* the
  post. Posting goes through `voucher::sale` / `voucher::purchase` and reloads the
  trial balance; the form keeps no arithmetic of its own.
- **Two-leg vouchers quoted before posting** — `voucher::quote_transfer` and
  `voucher::quote_journal` return a `LegQuote`: the legs in the order the engine stores
  them, debit and credit totals, and `balanced()`. They write nothing and refuse
  exactly what `receipt` / `payment` / `contra` / `journal` refuse -- a zero amount, the
  same ledger on both sides, a ledger that does not exist -- so a receipt form can show
  its two sides before the post instead of after it. Eight tests in `tests/entry.rs`
  hold each quote to the voucher it turns into.
- **Receipt, payment, contra and journal forms (M2.2 UI)** — the window has a tab per
  voucher type. The four two-leg forms pick their ledgers from the right chart groups
  (debtors and cash/bank for a receipt, cash/bank and creditors for a payment, both
  sides of a contra, any ledger for a journal) and render the `LegQuote` the engine
  would post, so both sides are visible before the button is pressed. `chart` gains
  `GROUP_CASH` and `GROUP_BANK` so the pickers and the engine name the same groups.

### Planned
- Desktop UI (`crates/bookself-app`, egui): first-run wizard, voucher entry screens,
  report viewer, settings with backups and "Check my books".
- Windows `.msi`/`.exe` installer, macOS `.dmg`, Linux AppImage (Phase 2).
- Tally XML/CSV import, outstanding receivables, year-end carry-forward (v0.3).

### Fixed
- **Windows PowerShell 5.1 could not parse the scripts.** A BOM-less UTF-8 file is read
  as ANSI by 5.1, where an em dash decodes to a curly quote -- which 5.1 treats as a
  string delimiter, so the script died with `Unexpected token`. Every script is now
  ASCII, and a CI job (`Scripts stay ASCII`) keeps it that way.
- **Installer builds without PowerShell 7.** `scripts/build-installer.ps1` runs on the
  Windows PowerShell 5.1 that ships with Windows; `pwsh` is not required.

## [0.2.1] - 2026-12-26

### Security
- Bundled SQLite is upgraded to 3.54 via `rusqlite` 0.44 (`libsqlite3-sys` 0.41), closing
  [RUSTSEC-2026-0459] / CVE-2026-119375. A crafted database file paired with a `-wal`
  sidecar of a different page size could make ordinary queries return stale process
  memory. "Someone hands you a copy of their books to look at" is our primary threat
  model, so this ships as a patch release.

### Changed
- MSRV raised to **Rust 1.89** (was 1.85): `libsqlite3-sys` 0.39+ needs 1.88 and
  `rusqlite` 0.41+ needs 1.89. `rust-toolchain.toml`, `Cargo.toml`, `README.md`,
  `CONTRIBUTING.md` and `docs/getting-started.md` are updated.

[RUSTSEC-2026-0459]: https://rustsec.org/advisories/RUSTSEC-2026-0459.html

## [0.2.0] - 2026-12-26

**The accounting engine is rewritten in Rust and becomes the product's foundation.**
The v0.1 Python CLI is removed; the domain model, rules and expected figures carry over
one-to-one, verified test by test.

### Added
- `bookself-core` crate (workspace `crates/bookself-core`), UI-free and network-free:
  - money as `i64` paise with exact parsing (`parse_amount`) and Indian digit grouping
  - companies seeded with 21 standard groups and 12 default ledgers, GSTIN + state code
  - ledgers with signed opening balances and party GST state
  - vouchers: sale, purchase, payment, receipt, contra, journal, plus arbitrary
    multi-line posting — every post atomic and balance-enforced
  - GST: `gst_rate_bp` splits CGST + SGST intra-state and IGST inter-state, with the odd
    paisa assigned to SGST instead of being lost
  - reports: trial balance, day book, ledger statement, P&L, balance sheet, GST summary,
    and a dashboard `snapshot`
  - offline safety: `VACUUM INTO` backups with rotation, safe restore (keeps a
    pre-restore copy and clears stale WAL sidecars), and `integrity::doctor` checks
  - platform data/config paths (`%APPDATA%\Bookself`, `~/Library/Application Support`,
    `~/.local/share/bookself`) with a `BOOKSELF_DATA_DIR` override
- Date handling without a calendar dependency: ISO dates, civil-day arithmetic,
  Indian financial year (1 April), leap-year aware.
- JSON-serialisable models (serde) ready for the desktop IPC boundary.
- CI for Rust: `fmt`, `clippy -D warnings`, test matrix on Linux/macOS/Windows, release
  build, plus a guard that fails if the engine gains a UI or network dependency.
- `cargo deny` policy (licences, advisories, sources) and RustSec `cargo audit`.
- Setup and test scripts for Windows (with MSVC/Rust preflight) and macOS/Linux.
- [ADR-004](docs/adr/0004-rust-core-and-egui.md): Rust for the engine, egui for the first
  desktop UI, and why the engine stays shell-agnostic.
- [docs/offline-first.md](docs/offline-first.md): the data-ownership and backup model.

### Changed
- Repository is now a Cargo workspace; `docs/architecture.md` and the contributor guide
  describe the Rust layout and commands.
- Dependencies are limited to `rusqlite` (bundled SQLite), `serde` and `thiserror`, and
  CI enforces that allow-list.

### Removed
- The v0.1 Python implementation, its CLI and its `docker/` folder. No CLI is shipped:
  Bookself is a desktop application.

### Known limitations
- No desktop window yet (Phase 2): the engine is exercised through its test suite.
- No Tally import, inventory, payroll or e-invoicing.
- One financial year per company; year-end closing entries are manual.
- GST: no reverse charge, exempt/nil-rated supplies, cess, HSN or GSTR exports.

## [0.1.0] - 2026-12-26

First public release: a Python CLI proving the accounting model (vouchers, GST split,
trial balance, P&L, balance sheet, GST summary) with 61 tests. Superseded by 0.2.0.

[Unreleased]: https://github.com/GarvitRakhechaa/bookself/compare/v0.12.0...HEAD
[0.12.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.12.0
[0.11.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.11.0
[0.10.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.10.0
[0.9.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.9.0
[0.8.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.8.0
[0.7.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.7.0
[0.6.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.6.0
[0.5.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.5.0
[0.4.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.4.0
[0.3.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.3.0
[0.2.1]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.2.1
[0.2.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.2.0
[0.1.0]: https://github.com/GarvitRakhechaa/bookself/releases/tag/v0.1.0
