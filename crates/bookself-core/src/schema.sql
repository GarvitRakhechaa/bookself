-- Bookself schema v15
-- Amounts are INTEGER paise (see src/money.rs). Every CREATE is IF NOT EXISTS so
-- init() is idempotent and safe to run on every app start.

PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS company (
    id                INTEGER PRIMARY KEY,
    name              TEXT    NOT NULL UNIQUE,
    fiscal_year_start TEXT    NOT NULL,               -- ISO date, e.g. 2026-04-01
    base_currency     TEXT    NOT NULL DEFAULT 'INR',
    gstin             TEXT,
    state_code        TEXT,                           -- GST state code, e.g. '08'
    address           TEXT,                           -- as it prints on a bill; line breaks kept
    phone             TEXT,
    email             TEXT,
    bill_footer       TEXT,                           -- terms, bank details, a thank-you
    tagline           TEXT,                           -- the line under the name: what the shop does
    pan               TEXT,
    bank_name         TEXT,                           -- the block a buyer pays into
    bank_account      TEXT,
    bank_ifsc         TEXT,
    bank_branch       TEXT,
    upi_vpa           TEXT,                           -- UPI ID the bill's QR pays (m134)
    terms             TEXT,                           -- one term per line; numbered when printed
    created_at        TEXT    NOT NULL
);

CREATE TABLE IF NOT EXISTS account_group (
    id         INTEGER PRIMARY KEY,
    company_id INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
    name       TEXT    NOT NULL,
    parent_id  INTEGER REFERENCES account_group(id) ON DELETE CASCADE,
    nature     TEXT    NOT NULL CHECK (nature IN ('asset','liability','equity','income','expense')),
    UNIQUE (company_id, name)
);

CREATE TABLE IF NOT EXISTS ledger (
    id              INTEGER PRIMARY KEY,
    company_id      INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
    name            TEXT    NOT NULL,
    group_id        INTEGER NOT NULL REFERENCES account_group(id),
    opening_balance INTEGER NOT NULL DEFAULT 0,       -- paise; signed, positive = debit
    gstin           TEXT,
    state_code      TEXT,
    is_bank         INTEGER NOT NULL DEFAULT 0,
    address         TEXT,                             -- where the party is: the bill-to block
    ship_to         TEXT,                             -- where the goods go, when it is elsewhere
    pan             TEXT,
    phone           TEXT,                             -- how the shop reaches the party (v21)
    email           TEXT,
    bank_name       TEXT,                             -- the party's own bank, for payments to them
    bank_account    TEXT,
    bank_ifsc       TEXT,
    created_at      TEXT    NOT NULL,
    -- A party's credit terms (m113). A limit is a warning the bill screen shows and the
    -- interest is what the shop charges when it charges it: neither changes a single figure in
    -- the books by being filled in.
    credit_limit  INTEGER NOT NULL DEFAULT 0,          -- paise; 0 = no limit set
    interest_rate INTEGER NOT NULL DEFAULT 0,          -- basis points a year; 1800 = 18%
    UNIQUE (company_id, name)
);

-- What a Tally-style tax invoice carries that the voucher itself does not: the buyer's order,
-- the lorry, the challan the bill was made from. One row per voucher, written only when the shop
-- fills the form in -- a shop that does not use these fields has no rows and no empty columns.
CREATE TABLE IF NOT EXISTS bill_details (
    voucher_id   INTEGER PRIMARY KEY REFERENCES voucher(id) ON DELETE CASCADE,
    po_no        TEXT,
    po_date      TEXT,                                -- ISO date
    challan_no   TEXT,
    challan_date TEXT,                                -- ISO date
    transport    TEXT,                                -- the transporter's name
    lr_no        TEXT,                                -- the lorry receipt
    lr_date      TEXT,                                -- ISO date
    vehicle      TEXT,                                -- the truck's number
    eway_bill    TEXT,
    payment_days INTEGER                              -- credit days; the due date is this + the bill's
);

CREATE TABLE IF NOT EXISTS voucher (
    id           INTEGER PRIMARY KEY,
    company_id   INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
    -- The eight money vouchers, then the three documents (docs/order-scope.md, decision 1).
    -- A money voucher posts ledger legs that balance; a document posts none.
    -- The stock journal is the fourth kind that posts no legs: goods move, money does not
    -- (schema v17, m113).
    voucher_type TEXT    NOT NULL CHECK (voucher_type IN (
                     'sale','purchase','payment','receipt','contra','journal','credit_note','debit_note',
                     'purchase_order','sales_order','delivery_challan','stock_journal')),
    number       TEXT    NOT NULL,
    date         TEXT    NOT NULL,                    -- ISO date
    narration    TEXT    NOT NULL DEFAULT '',
    created_at   TEXT    NOT NULL,
    -- A wrong voucher is never deleted: it is cancelled, so the audit trail keeps
    -- it. NULL cancelled_at = live; a timestamp means reports ignore the voucher.
    cancelled_at  TEXT,
    cancel_reason TEXT,
    -- A bill's discount, taken off the top before the tax, and the paisa between the exact
    -- total and the total the shop asked for. Both zero on every other voucher; kept on the
    -- voucher so a reprint says what the first print said.
    discount_paise  INTEGER NOT NULL DEFAULT 0,
    round_off_paise INTEGER NOT NULL DEFAULT 0,
    -- The charges a bill adds on top of the goods -- freight, packing and forwarding, testing.
    -- They are part of the value of the supply, so they sit **inside** the taxable value and
    -- the GST on them is ordinary GST (schema v16, m103). Zero on every other voucher.
    transport_paise INTEGER NOT NULL DEFAULT 0,
    pf_paise        INTEGER NOT NULL DEFAULT 0,
    testing_paise   INTEGER NOT NULL DEFAULT 0,
    -- TCS -- tax collected at source. A rate in basis points (10 = 0.1%) and the paise it came
    -- to. Charged **after** the GST, on the TCS Payable ledger, never part of the taxable value
    -- and never in GSTR-1 or 3B. Zero on every bill that collects none, which is nearly all.
    tcs_bp          INTEGER NOT NULL DEFAULT 0,
    tcs_paise       INTEGER NOT NULL DEFAULT 0,
    -- Who a document is addressed to. A money voucher leaves this NULL: its party is a
    -- debtor or creditor leg in `voucher_entry`, and nothing is stored twice.
    party           TEXT,
    -- The bill that billed this delivery challan. Once it is set, the challan is no longer
    -- the document that moves the goods -- the bill is (docs/order-scope.md, decision 4).
    billed_as       TEXT,
    -- The voucher this one takes back (m81). A reversing journal writes two entries -- the
    -- entry, and its own opposite on the day it is to be taken back -- and the pair points one
    -- way: the reversal names what it reverses. NULL on every voucher that is not a reversal,
    -- which is every voucher posted before this column existed.
    reversal_of     INTEGER REFERENCES voucher(id),
    -- A bill written in another currency (docs/forex-scope.md). NULL is a rupee voucher, which
    -- is every voucher unless the shop says otherwise. When it is set, fx_rate_micro is the
    -- rupees one unit was worth, in millionths (83.25 -> 83250000), and fx_total is the bill's
    -- own total in that currency's hundredths. The legs in voucher_entry are rupees always:
    -- the books have one currency, and these three columns are what the bill was written in.
    currency        TEXT,
    fx_rate_micro   INTEGER NOT NULL DEFAULT 0,
    fx_total        INTEGER NOT NULL DEFAULT 0,
    -- The voucher's own jod and how many legs it has (schema v18). Written once by `post`, so a
    -- report that counts vouchers reads the voucher row alone instead of adding the legs up
    -- again: a lakh vouchers and thirty-six lakh legs is the difference between a scan and a
    -- join. A cancelled voucher keeps both figures, because the counts are of what the shop
    -- wrote, not of what it still owns -- only the running balances below leave it out.
    total_paise     INTEGER NOT NULL DEFAULT 0,       -- the debit side, in paise
    entry_count     INTEGER NOT NULL DEFAULT 0,       -- voucher_entry rows
    UNIQUE (company_id, voucher_type, number)
);

CREATE TABLE IF NOT EXISTS voucher_entry (
    id         INTEGER PRIMARY KEY,
    voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE,
    ledger_id  INTEGER NOT NULL REFERENCES ledger(id),
    side       TEXT    NOT NULL CHECK (side IN ('debit','credit')),
    amount     INTEGER NOT NULL CHECK (amount > 0),   -- paise, always positive
    position   INTEGER NOT NULL DEFAULT 0
);

-- The item master. Stock is a separate book from the ledgers on purpose: selling
-- something moves a quantity here, it does not post a cost of goods sold journal.
-- Quantities are milli-units (qty x 1000) and rates are paise, so 2.5 kg of something
-- at 12.34 a unit is exact -- there is no floating point anywhere in the engine.
CREATE TABLE IF NOT EXISTS item (
    id           INTEGER PRIMARY KEY,
    company_id   INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
    name         TEXT    NOT NULL,
    unit         TEXT    NOT NULL DEFAULT 'pcs',
    hsn          TEXT,                                   -- 4, 6 or 8 digits when set
    gst_rate_bp  INTEGER NOT NULL DEFAULT 0,             -- 1800 = 18%
    opening_qty  INTEGER NOT NULL DEFAULT 0,             -- milli-units, never negative
    opening_rate INTEGER NOT NULL DEFAULT 0,             -- paise per whole unit
    -- The level a shop wants to be told about, in milli-units. Zero is "no level": most items
    -- have none, and a level nobody set must never look like a level of zero.
    reorder_qty  INTEGER NOT NULL DEFAULT 0,
    is_active    INTEGER NOT NULL DEFAULT 1,
    created_at   TEXT    NOT NULL,
    UNIQUE (company_id, name)
);

-- The item lines behind one voucher's taxable amount. The accounting stays at ledger
-- level -- these rows are the invoice detail, and they have to add up to that amount.
-- `quantity` is signed so the direction is readable: positive is inward, negative is
-- outward, and a purchase return can be a debit note with a negative quantity.
CREATE TABLE IF NOT EXISTS voucher_line (
    id         INTEGER PRIMARY KEY,
    voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE,
    item_id    INTEGER NOT NULL REFERENCES item(id),
    quantity   INTEGER NOT NULL CHECK (quantity <> 0),   -- milli-units, signed
    rate       INTEGER NOT NULL CHECK (rate >= 0),       -- paise per whole unit
    amount     INTEGER NOT NULL,                         -- paise, rounded half-up
    -- The same line in rupees, beside the figures the bill states. A bill written in another
    -- currency keeps its own rate and amount above -- that is the invoice detail -- and the
    -- rupees they became here, because the shelf, the item ledger and every report are
    -- rupees. Zero on both means "the line above already is rupees", which is every line
    -- posted before this column existed (docs/forex-scope.md).
    base_rate   INTEGER NOT NULL DEFAULT 0,              -- paise per whole unit, in rupees
    base_amount INTEGER NOT NULL DEFAULT 0,              -- paise, in rupees
    position   INTEGER NOT NULL DEFAULT 0
);

-- The vouchers that come round again: the rent, the milk bill, the accountant's cheque.
-- A template, never a voucher -- the shop presses a button and the engine posts the real
-- one, so nothing here is in the books until it is. Ledgers are held by name, as they are
-- everywhere else, so renaming an account is a rename and not a broken template.
CREATE TABLE IF NOT EXISTS recurring (
    id            INTEGER PRIMARY KEY,
    company_id    INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
    label         TEXT NOT NULL,                          -- what the shop calls it
    voucher_type  TEXT NOT NULL,                          -- one of the six money vouchers
    first_ledger  TEXT NOT NULL,                          -- party, from-account or debit
    second_ledger TEXT NOT NULL DEFAULT '',               -- to-account or credit ('' if none)
    state_code    TEXT,                                   -- place of supply, goods only
    rate_bp       INTEGER NOT NULL DEFAULT 0,             -- GST in basis points, goods only
    amount_paise  INTEGER NOT NULL CHECK (amount_paise > 0),
    narration     TEXT NOT NULL DEFAULT '',
    every_days    INTEGER NOT NULL CHECK (every_days > 0),
    next_due      TEXT NOT NULL,                          -- ISO date
    last_posted   TEXT,                                   -- ISO date of the last voucher
    last_voucher  TEXT,                                   -- and its number
    is_active     INTEGER NOT NULL DEFAULT 1,
    created_at    TEXT NOT NULL
);

-- The currencies a shop can bill in (docs/forex-scope.md). One row is the books' own (INR,
-- is_base = 1); the rest are what an export bill or a foreign supplier can be written in.
-- `decimals` is the hundredths a unit has -- 2 for dollars, 0 for yen -- because that is what
-- turns a bill's amount into "paise of that currency". The rows are seeded by the migration,
-- not here: a table of currencies with no currencies in it is an empty one, not a correct one.
CREATE TABLE IF NOT EXISTS currency (
    code     TEXT    PRIMARY KEY COLLATE NOCASE,      -- three letters, as the bill writes them
    decimals INTEGER NOT NULL DEFAULT 2,              -- hundredths per unit: 100 = cents
    symbol   TEXT    NOT NULL DEFAULT '',             -- what a bill prints; ascii only
    is_base  INTEGER NOT NULL DEFAULT 0               -- exactly one row: the books' currency
);

-- App-level settings that must travel with the file (desktop app preferences,
-- last backup time, schema bookkeeping). One row per key.
CREATE TABLE IF NOT EXISTS app_meta (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- What changed, when, and by what: the audit trail behind m71. One line per write the
-- engine was willing to make -- a ledger created, renamed or deleted, an item retired, a
-- voucher posted or voided -- written by the write itself, after it succeeded, so nothing is
-- logged that was refused. Not a financial report: it explains the books, it is not part of
-- them.
CREATE TABLE IF NOT EXISTS edit_log (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES company(id),
    at         TEXT    NOT NULL,                 -- ISO timestamp, UTC
    day        TEXT    NOT NULL,                 -- the business day the window is asked in
    kind       TEXT    NOT NULL,                 -- ledger | item | voucher | company
    action     TEXT    NOT NULL,                 -- created | altered | deleted | cancelled
    label      TEXT    NOT NULL,                 -- the name a person knows it by
    detail     TEXT    NOT NULL DEFAULT ''       -- what actually changed
);

-- The clarification mark (m74): a voucher somebody has looked at. One row per voucher, and
-- a row is the whole mark -- the day the paper agreed (a cheque's clearing day, usually), the
-- note the person left, and when they last said so. It is not part of the books: no report
-- reads it, no figure changes because of it, and deleting a voucher takes its mark with it.
CREATE TABLE IF NOT EXISTS voucher_clarification (
    voucher_id INTEGER PRIMARY KEY REFERENCES voucher(id) ON DELETE CASCADE,
    cleared_on TEXT,                                 -- ISO date the paper agreed; NULL = no day
    note       TEXT NOT NULL DEFAULT '',             -- what the person left behind
    marked_at  TEXT NOT NULL                         -- ISO timestamp, UTC, of the last look
);

-- The running balance of every ledger: the jod a report reads instead of walking the book
-- (schema v18). One row per ledger, only live vouchers in it, kept by `voucher::post` (`+`) and
-- `voucher::cancel_at` (`-`). A ledger's opening balance is *not* here -- it belongs to the
-- ledger master, and keeping it in both places is how a trial balance starts counting it twice.
CREATE TABLE IF NOT EXISTS ledger_balance (
    ledger_id    INTEGER PRIMARY KEY REFERENCES ledger(id) ON DELETE CASCADE,
    company_id   INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
    debit_paise  INTEGER NOT NULL DEFAULT 0,
    credit_paise INTEGER NOT NULL DEFAULT 0
);

-- The same jod, one row per ledger per day: "where the ledger stood on a date" is this table's
-- whole reason to exist. The balance as of a day is the lifetime figure minus the days after it,
-- which is a handful of rows rather than a walk of the book.
CREATE TABLE IF NOT EXISTS ledger_day (
    ledger_id    INTEGER NOT NULL REFERENCES ledger(id) ON DELETE CASCADE,
    company_id   INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
    date         TEXT    NOT NULL,
    debit_paise  INTEGER NOT NULL DEFAULT 0,
    credit_paise INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (ledger_id, date)
);

CREATE INDEX IF NOT EXISTS idx_balance_company ON ledger_balance (company_id);
CREATE INDEX IF NOT EXISTS idx_day_company_date ON ledger_day (company_id, date);
CREATE INDEX IF NOT EXISTS idx_voucher_company_date ON voucher (company_id, date);
CREATE INDEX IF NOT EXISTS idx_voucher_type_number ON voucher (company_id, voucher_type, number);
-- A register asks for one kind of voucher over a window, and the party-wise register asks how
-- many bills of that kind the window holds even before it reads a line of them. With the kind and
-- the date in the same index as the company, that count is a walk of the index and never touches
-- the book: ten lakh vouchers answered it in 8 ms through this index and in 276 ms without it.
CREATE INDEX IF NOT EXISTS idx_voucher_company_type_date ON voucher (company_id, voucher_type, date);
CREATE INDEX IF NOT EXISTS idx_entry_voucher ON voucher_entry (voucher_id);
CREATE INDEX IF NOT EXISTS idx_entry_ledger ON voucher_entry (ledger_id);
CREATE INDEX IF NOT EXISTS idx_ledger_company ON ledger (company_id);
CREATE INDEX IF NOT EXISTS idx_item_company ON item (company_id);
CREATE INDEX IF NOT EXISTS idx_line_voucher ON voucher_line (voucher_id);
CREATE INDEX IF NOT EXISTS idx_line_item ON voucher_line (item_id);
CREATE INDEX IF NOT EXISTS idx_recurring_company ON recurring (company_id, is_active, next_due);
CREATE INDEX IF NOT EXISTS idx_edit_log_company ON edit_log (company_id, at DESC);

-- The people who use this file (m79): a name, a role, and a PIN that keeps an honest person
-- honest. Not company-scoped: one shop's people are the same people in every set of books the
-- file holds. The PIN is stored salted and stirred (`users::digest`), which is a way of not
-- writing a PIN down, not a lock on the file -- anyone holding the file can read the books.
CREATE TABLE IF NOT EXISTS app_user (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL,
    role       TEXT    NOT NULL CHECK (role IN ('owner', 'accountant', 'operator')),
    salt       TEXT    NOT NULL,
    pin_hash   TEXT    NOT NULL,
    is_active  INTEGER NOT NULL DEFAULT 1,
    created_at TEXT    NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_app_user_name ON app_user (name COLLATE NOCASE);
