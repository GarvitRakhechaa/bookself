//! The standard chart of accounts, modelled on how Indian accountants work.
//!
//! Groups follow the familiar tree (Capital Account, Current Assets, Sundry
//! Debtors, Duties & Taxes, …) because that is what a CA expects to see. Each
//! group carries a [`nature`](GroupNature) that decides how the balance sheet and
//! P&L read it:
//!
//! * `asset`     — debit balance  = value owned
//! * `expense`   — debit balance  = cost incurred
//! * `liability` — credit balance = amount owed
//! * `equity`    — credit balance = owner's stake
//! * `income`    — credit balance = revenue earned

/// Accounting family of an account group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nature {
    Asset,
    Liability,
    Equity,
    Income,
    Expense,
}

impl Nature {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Asset => "asset",
            Self::Liability => "liability",
            Self::Equity => "equity",
            Self::Income => "income",
            Self::Expense => "expense",
        }
    }
}

/// `(name, parent, nature)` in display order — parents before children.
pub const STANDARD_GROUPS: &[(&str, Option<&str>, Nature)] = &[
    ("Capital Account", None, Nature::Equity),
    ("Loans (Liability)", None, Nature::Liability),
    ("Current Liabilities", None, Nature::Liability),
    (
        "Duties & Taxes",
        Some("Current Liabilities"),
        Nature::Liability,
    ),
    ("Provisions", Some("Current Liabilities"), Nature::Liability),
    (
        "Sundry Creditors",
        Some("Current Liabilities"),
        Nature::Liability,
    ),
    (
        "Bank OD A/c",
        Some("Current Liabilities"),
        Nature::Liability,
    ),
    ("Fixed Assets", None, Nature::Asset),
    ("Investments", None, Nature::Asset),
    ("Current Assets", None, Nature::Asset),
    ("Cash-in-Hand", Some("Current Assets"), Nature::Asset),
    ("Bank Accounts", Some("Current Assets"), Nature::Asset),
    ("Sundry Debtors", Some("Current Assets"), Nature::Asset),
    ("Stock-in-Hand", Some("Current Assets"), Nature::Asset),
    (
        "Loans & Advances (Asset)",
        Some("Current Assets"),
        Nature::Asset,
    ),
    ("Sales Accounts", None, Nature::Income),
    ("Direct Incomes", None, Nature::Income),
    ("Indirect Incomes", None, Nature::Income),
    ("Purchase Accounts", None, Nature::Expense),
    ("Direct Expenses", None, Nature::Expense),
    ("Indirect Expenses", None, Nature::Expense),
];

/// Ledgers created for every new company: `(ledger name, group name)`.
pub const DEFAULT_LEDGERS: &[(&str, &str)] = &[
    ("Cash", "Cash-in-Hand"),
    ("Bank", "Bank Accounts"),
    ("Capital", "Capital Account"),
    ("Sales A/c", "Sales Accounts"),
    ("Purchase A/c", "Purchase Accounts"),
    ("CGST Output", "Duties & Taxes"),
    ("SGST Output", "Duties & Taxes"),
    ("IGST Output", "Duties & Taxes"),
    ("CGST Input", "Duties & Taxes"),
    ("SGST Input", "Duties & Taxes"),
    ("IGST Input", "Duties & Taxes"),
    ("Round Off", "Indirect Expenses"),
];

/// Well-known ledger names used by the voucher builders.
pub const LEDGER_SALES: &str = "Sales A/c";
pub const LEDGER_PURCHASE: &str = "Purchase A/c";
pub const LEDGER_CGST_OUTPUT: &str = "CGST Output";
pub const LEDGER_SGST_OUTPUT: &str = "SGST Output";
pub const LEDGER_IGST_OUTPUT: &str = "IGST Output";
pub const LEDGER_CGST_INPUT: &str = "CGST Input";
pub const LEDGER_SGST_INPUT: &str = "SGST Input";
pub const LEDGER_IGST_INPUT: &str = "IGST Input";

/// Where the odd paisa of a rounded bill goes. Seeded with every company (`STANDARD_LEDGERS`
/// below), and created on demand for a books file that somehow lost it.
pub const LEDGER_ROUND_OFF: &str = "Round Off";
/// Where TCS goes: money a shop collects from its buyer to hand to the government, so a
/// liability, not income. Created the first time a bill collects any (m103) rather than handed
/// to every company on day one, the way Round Off is -- a shop that never collects TCS has no
/// business reading a ledger it has never touched. It is **not** a GST ledger and no return in
/// this build reads it.
pub const LEDGER_TCS_PAYABLE: &str = "TCS Payable";
/// The group the round-off ledger sits under, the way Tally files it.
pub const GROUP_INDIRECT_EXPENSES: &str = "Indirect Expenses";
/// Where interest a shop **earns** is booked: a customer kept waiting pays for the wait, and
/// that money is income, not a correction of the sale. Created the first time a shop charges
/// anybody (m133), the way TCS Payable is, so a shop that charges nobody reads no ledger it has
/// never touched.
pub const LEDGER_INTEREST_INCOME: &str = "Interest Income";
/// Where interest a shop **pays** is booked: a supplier kept waiting is paid for the wait, and
/// that is a cost of the shop's own.
pub const LEDGER_INTEREST_EXPENSE: &str = "Interest Expense";
/// The group interest earned sits under.
pub const GROUP_INDIRECT_INCOMES: &str = "Indirect Incomes";

pub const GROUP_DEBTORS: &str = "Sundry Debtors";
pub const GROUP_CREDITORS: &str = "Sundry Creditors";
pub const GROUP_DUTIES: &str = "Duties & Taxes";
/// Where money physically sits: the "to" side of a receipt, the "from" side of a
/// payment, both sides of a contra.
pub const GROUP_CASH: &str = "Cash-in-Hand";
pub const GROUP_BANK: &str = "Bank Accounts";

/// Look up a standard group's nature by name (case-sensitive, as seeded).
pub fn nature_of(group_name: &str) -> Option<Nature> {
    STANDARD_GROUPS
        .iter()
        .find(|(name, _, _)| *name == group_name)
        .map(|(_, _, nature)| *nature)
}

/// All standard group names, for validation messages.
pub fn group_names() -> Vec<&'static str> {
    STANDARD_GROUPS.iter().map(|(name, _, _)| *name).collect()
}
