//! Plain data structs shared by the engine and (later) the desktop app over IPC.

use serde::{Deserialize, Serialize};

/// Which side of a ledger an entry sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Debit,
    Credit,
}

impl Side {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Debit => "debit",
            Self::Credit => "credit",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "debit" | "dr" | "d" => Some(Self::Debit),
            "credit" | "cr" | "c" => Some(Self::Credit),
            _ => None,
        }
    }

    pub fn opposite(&self) -> Self {
        match self {
            Self::Debit => Self::Credit,
            Self::Credit => Self::Debit,
        }
    }
}

/// The eight voucher kinds Bookself supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoucherType {
    Sale,
    Purchase,
    Payment,
    Receipt,
    Contra,
    Journal,
    CreditNote,
    DebitNote,
}

impl VoucherType {
    pub const ALL: [VoucherType; 8] = [
        Self::Sale,
        Self::Purchase,
        Self::Payment,
        Self::Receipt,
        Self::Contra,
        Self::Journal,
        Self::CreditNote,
        Self::DebitNote,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sale => "sale",
            Self::Purchase => "purchase",
            Self::Payment => "payment",
            Self::Receipt => "receipt",
            Self::Contra => "contra",
            Self::Journal => "journal",
            Self::CreditNote => "credit_note",
            Self::DebitNote => "debit_note",
        }
    }

    /// Voucher number prefix, e.g. `SAL-0001`.
    pub fn prefix(&self) -> &'static str {
        match self {
            Self::Sale => "SAL",
            Self::Purchase => "PUR",
            Self::Payment => "PMT",
            Self::Receipt => "RCT",
            Self::Contra => "CTR",
            Self::Journal => "JRN",
            Self::CreditNote => "CRN",
            Self::DebitNote => "DBN",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "sale" => Some(Self::Sale),
            "purchase" => Some(Self::Purchase),
            "payment" => Some(Self::Payment),
            "receipt" => Some(Self::Receipt),
            "contra" => Some(Self::Contra),
            "journal" => Some(Self::Journal),
            "credit_note" | "creditnote" => Some(Self::CreditNote),
            "debit_note" | "debitnote" => Some(Self::DebitNote),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Company {
    pub id: i64,
    pub name: String,
    pub fiscal_year_start: String,
    pub base_currency: String,
    pub gstin: Option<String>,
    pub state_code: Option<String>,
    /// The shop's address, as it prints on a bill. Free text: a shop's address is three
    /// lines, and the line breaks are kept.
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    /// What prints under the bill: terms, bank details, a thank-you.
    pub bill_footer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub nature: String,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    pub id: i64,
    pub company_id: i64,
    pub name: String,
    pub group_id: i64,
    pub group_name: String,
    pub nature: String,
    /// Signed paise; positive means a debit balance.
    pub opening_balance: i64,
    pub gstin: Option<String>,
    pub state_code: Option<String>,
    pub is_bank: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub ledger_id: i64,
    pub ledger_name: String,
    pub side: Side,
    /// Paise, always positive.
    pub amount: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voucher {
    pub id: i64,
    pub voucher_type: VoucherType,
    pub number: String,
    pub date: String,
    pub narration: String,
    pub entries: Vec<Entry>,
    /// `None` while the voucher stands. A timestamp (UTC, ISO) means it was cancelled:
    /// the entries stay in the database for the audit trail, but no report counts them.
    pub cancelled_at: Option<String>,
    /// Why the voucher was cancelled. Empty for live vouchers.
    pub cancel_reason: Option<String>,
}

impl Voucher {
    /// Total of the debit side (equal to the credit side for a valid voucher).
    pub fn total(&self) -> i64 {
        self.entries
            .iter()
            .filter(|e| e.side == Side::Debit)
            .map(|e| e.amount)
            .sum()
    }

    /// A cancelled voucher is still stored, but it is out of the books.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled_at.is_some()
    }

    /// Reason text, or an empty string for a live voucher.
    pub fn cancel_reason_text(&self) -> &str {
        self.cancel_reason.as_deref().unwrap_or("")
    }
}

/// A voucher as a list row: no entries, but the total and the cancellation state.
///
/// The day book and the cancel screen show hundreds of these; loading every entry line
/// for every voucher would make the list cost grows with the size of the books rather
/// than with the number of vouchers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoucherSummary {
    pub id: i64,
    pub voucher_type: VoucherType,
    pub number: String,
    pub date: String,
    pub narration: String,
    /// Debit total in paise, which equals the credit total for a posted voucher.
    pub total: i64,
    /// `None` while the voucher stands; a timestamp means it was cancelled.
    pub cancelled_at: Option<String>,
    /// Why it was cancelled. Empty for live vouchers.
    pub cancel_reason: Option<String>,
}

impl VoucherSummary {
    /// A cancelled voucher is still stored, but it is out of the books.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled_at.is_some()
    }

    /// Reason text, or an empty string for a live voucher.
    pub fn cancel_reason_text(&self) -> &str {
        self.cancel_reason.as_deref().unwrap_or("")
    }
}

/// A ledger with its computed balance for a period.
/// Something the shop trades in.
///
/// Quantities are milli-units and rates are paise, so both are exact integers. An item is
/// not a ledger: it lives in the stock book, beside the ledgers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: i64,
    pub company_id: i64,
    pub name: String,
    /// Free text: `pcs`, `kg`, `box` -- whatever the shop counts in.
    pub unit: String,
    /// 4, 6 or 8 digits, or nothing.
    pub hsn: Option<String>,
    /// Basis points: 1800 = 18%.
    pub gst_rate_bp: i64,
    /// Milli-units the shop started with.
    pub opening_qty: i64,
    /// Paise per whole unit.
    pub opening_rate: i64,
    /// A retired item keeps its history but stops being offered in the picker.
    pub is_active: bool,
}

impl Item {
    /// What the opening stock is worth, in paise.
    pub fn opening_value(&self) -> i64 {
        crate::items::value_of(self.opening_qty, self.opening_rate)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerBalance {
    pub ledger_id: i64,
    pub name: String,
    pub group_name: String,
    pub nature: String,
    pub opening: i64,
    pub debits: i64,
    pub credits: i64,
}

impl LedgerBalance {
    /// Signed closing balance in paise; positive = debit, negative = credit.
    pub fn net(&self) -> i64 {
        self.opening + self.debits - self.credits
    }

    pub fn debit_balance(&self) -> i64 {
        self.net().max(0)
    }

    pub fn credit_balance(&self) -> i64 {
        (-self.net()).max(0)
    }

    /// Movement on the debit side, ignoring the opening balance.
    pub fn debit_movement(&self) -> i64 {
        self.debits - self.credits
    }

    /// Movement on the credit side, ignoring the opening balance.
    pub fn credit_movement(&self) -> i64 {
        self.credits - self.debits
    }
}
