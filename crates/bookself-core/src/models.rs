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

/// The voucher kinds Bookself supports.
///
/// The first eight are **money** vouchers: every one of them posts ledger legs that balance.
/// The last three are **documents**: they name goods and a party and post no money at all --
/// an order asks for goods, a delivery challan sends them out before the bill is written. They
/// are vouchers because they need a number, a date, a list and a cancel like everything else
/// (`docs/order-scope.md`, decision 1).
///
/// The stock journal is the fourth voucher that posts no money and is not a document: goods
/// move between the shelf and the world with no bill and no rupee (m113).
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
    /// What the shop asked its supplier for. Moves nothing, posts nothing.
    PurchaseOrder,
    /// What a customer asked the shop for. Moves nothing, posts nothing.
    SalesOrder,
    /// Goods out of the shop with no bill yet: the shelf moves, the books do not.
    DeliveryChallan,
    /// Goods that move with no money and no paper at all: stock written off, stock found,
    /// stock the shop took for itself. The accountant's stock journal (m113) -- item lines,
    /// and never a ledger leg.
    StockJournal,
}

impl VoucherType {
    /// The money vouchers, in the order the window lists them.
    ///
    /// The three documents are **not** here on purpose: the entry form that walks this list
    /// posts ledger legs, and an order is not a sale. `DOCUMENTS` is the list for the screens
    /// that hold goods. Nor is the stock journal, for the same reason: it holds goods and
    /// posts nothing (m113).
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

    /// The three documents: an order each way, and the challan that sends goods out.
    pub const DOCUMENTS: [VoucherType; 3] =
        [Self::PurchaseOrder, Self::SalesOrder, Self::DeliveryChallan];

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
            Self::PurchaseOrder => "purchase_order",
            Self::SalesOrder => "sales_order",
            Self::DeliveryChallan => "delivery_challan",
            Self::StockJournal => "stock_journal",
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
            Self::PurchaseOrder => "PO",
            Self::SalesOrder => "SO",
            Self::DeliveryChallan => "DC",
            Self::StockJournal => "SJ",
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
            "purchase_order" | "purchaseorder" | "po" => Some(Self::PurchaseOrder),
            "sales_order" | "salesorder" | "so" => Some(Self::SalesOrder),
            "delivery_challan" | "deliverychallan" | "challan" | "dc" => {
                Some(Self::DeliveryChallan)
            }
            "stock_journal" | "stockjournal" | "sj" => Some(Self::StockJournal),
            _ => None,
        }
    }

    /// True for the eight that post ledger legs, and false for the four that do not: the three
    /// documents and the stock journal.
    ///
    /// One predicate for the whole codebase: the posting path, the doctor, the register and the
    /// stock book all ask this question instead of listing kinds themselves. Answering it here
    /// is what keeps a stock journal out of the trial balance and the GST returns: it has no
    /// legs to sum, and every reader already asks this first (m113).
    pub fn posts_ledger(self) -> bool {
        !self.is_document() && !self.moves_stock_only()
    }

    /// True for an order -- what was asked for, nothing moved.
    pub fn is_order(self) -> bool {
        matches!(self, Self::PurchaseOrder | Self::SalesOrder)
    }

    /// True for the challan -- goods out of the shop, no bill yet.
    pub fn is_challan(self) -> bool {
        matches!(self, Self::DeliveryChallan)
    }

    /// True for the stock journal: goods move, money does not (m113).
    ///
    /// It is not a document -- nobody is addressed by it, and there is no party to print on
    /// it -- and it is not a money voucher either. It is the fourth thing a voucher can be.
    pub fn moves_stock_only(self) -> bool {
        self == Self::StockJournal
    }

    /// True for the three documents: they hold goods, never money.
    pub fn is_document(self) -> bool {
        self.is_order() || self.is_challan()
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
    /// The line under the shop's name: what the shop does, in its own words.
    pub tagline: Option<String>,
    pub pan: Option<String>,
    /// The block a buyer pays into. Four fields, not one paragraph, so a reminder can quote them.
    pub bank_name: Option<String>,
    pub bank_account: Option<String>,
    pub bank_ifsc: Option<String>,
    pub bank_branch: Option<String>,
    /// The UPI ID a bill's QR pays into (m134): `shop@okhdfcbank`. `None` is a shop that has
    /// not given one, and its bills print no QR at all -- a code that pays nobody is worse
    /// than no code, because a customer only finds out after scanning it.
    pub upi_vpa: Option<String>,
    /// Terms and conditions: one term per line, numbered when the paper is drawn.
    pub terms: Option<String>,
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
    /// Where the party is, as it prints in the bill-to block. Line breaks kept.
    pub address: Option<String>,
    /// Where the goods go, when that is not the same place. The ship-to block.
    pub ship_to: Option<String>,
    pub pan: Option<String>,
    /// How the shop reaches this party (schema v21): the phone and the email, printed in
    /// the buyer block of a bill when they are there. `None` is "never filled in".
    pub phone: Option<String>,
    pub email: Option<String>,
    /// The party's own bank (schema v21): the name, the account money going to them is
    /// paid into, and its IFSC. Printed under the contact lines when filled in.
    pub bank_name: Option<String>,
    pub bank_account: Option<String>,
    pub bank_ifsc: Option<String>,
    /// The most this party may owe the shop, in paise. Zero is "no limit set", which is what
    /// every party says until the shop fills the form in (m113).
    pub credit_limit: i64,
    /// Interest on an overdue balance, in basis points **a year**: 1800 is 18% a year. Zero is
    /// none. Stored, never charged by itself: the shop raises the interest as its own journal,
    /// and the books say what it said (m113).
    pub interest_rate: i64,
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
    /// Who the paper is addressed to. Only a document carries one: a money voucher's party is
    /// its debtor or creditor leg, which is in `entries`. `None` on every money voucher.
    pub party: Option<String>,
    /// The number of the bill that billed this delivery challan, once one has. `None` while the
    /// challan is the document that moves the goods. See [`VoucherType::is_challan`].
    pub billed_as: Option<String>,
    /// The voucher this one takes back (m81): set on a reversal, and on nothing else.
    ///
    /// The pair points one way on purpose -- the reversal knows what it reverses, and the entry
    /// it takes back is found by asking for it -- so a books file cannot hold a reversal that is
    /// half linked to two different entries.
    #[serde(default)]
    pub reversal_of: Option<i64>,
    /// The currency the bill was **written** in, if it was not written in rupees: `USD`. `None`
    /// on a rupee voucher, which is every voucher unless the shop says otherwise.
    ///
    /// The three foreign fields are the bill's own figures and nothing else reads them: the legs
    /// in [`Voucher::entries`] are rupees, always (see `crate::fx`).
    #[serde(default)]
    pub currency: Option<String>,
    /// The rupees one unit of [`Voucher::currency`] was worth on the bill's date, in millionths:
    /// `83.25` is `83_250_000`. Zero on a rupee voucher.
    #[serde(default)]
    pub fx_rate_micro: i64,
    /// The bill's total in its own currency's hundredths -- cents, for a dollar bill. Zero on a
    /// rupee voucher. What the customer owes, and what the paper prints.
    #[serde(default)]
    pub fx_total: i64,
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

    /// Is this the entry that takes another one back?
    pub fn is_reversal(&self) -> bool {
        self.reversal_of.is_some()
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
    /// Milli-units the shop wants to be told at. Zero means no level was set.
    pub reorder_qty: i64,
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
