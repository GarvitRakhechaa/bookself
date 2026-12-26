-- Bookself schema v3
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
    created_at      TEXT    NOT NULL,
    UNIQUE (company_id, name)
);

CREATE TABLE IF NOT EXISTS voucher (
    id           INTEGER PRIMARY KEY,
    company_id   INTEGER NOT NULL REFERENCES company(id) ON DELETE CASCADE,
    voucher_type TEXT    NOT NULL CHECK (voucher_type IN (
                     'sale','purchase','payment','receipt','contra','journal','credit_note','debit_note')),
    number       TEXT    NOT NULL,
    date         TEXT    NOT NULL,                    -- ISO date
    narration    TEXT    NOT NULL DEFAULT '',
    created_at   TEXT    NOT NULL,
    -- A wrong voucher is never deleted: it is cancelled, so the audit trail keeps
    -- it. NULL cancelled_at = live; a timestamp means reports ignore the voucher.
    cancelled_at  TEXT,
    cancel_reason TEXT,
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

-- App-level settings that must travel with the file (desktop app preferences,
-- last backup time, schema bookkeeping). One row per key.
CREATE TABLE IF NOT EXISTS app_meta (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_voucher_company_date ON voucher (company_id, date);
CREATE INDEX IF NOT EXISTS idx_voucher_type_number ON voucher (company_id, voucher_type, number);
CREATE INDEX IF NOT EXISTS idx_entry_voucher ON voucher_entry (voucher_id);
CREATE INDEX IF NOT EXISTS idx_entry_ledger ON voucher_entry (ledger_id);
CREATE INDEX IF NOT EXISTS idx_ledger_company ON ledger (company_id);
