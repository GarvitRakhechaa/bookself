//! SmartFind: one box that finds anything the books know by name.
//!
//! A shopkeeper does not remember whether the thing in front of him is a ledger, an item or a
//! voucher number -- he remembers a word and wants the screen that word belongs to. So this is
//! one search over all three, and every hit says which kind it is, because that is what decides
//! where pressing it goes.
//!
//! The ranking is deliberately plain and explainable: an **exact** name wins over a **prefix**,
//! a prefix over a **mention**, and a number typed in full beats a number that merely appears.
//! Nothing here is fuzzy and nothing is guessed: a shopkeeper who types `ram` and sees
//! *Ram Traders* first has been answered, and one who sees no rows at all knows there is no
//! such thing.

use crate::error::Result;
use crate::items;
use crate::ledger;
use crate::models::VoucherType;
use crate::money;
use crate::voucher::{self, VoucherFilter};

/// How many hits a search returns when the caller does not say.
pub const DEFAULT_LIMIT: usize = 20;

// The three scores a name can earn, worst to best. A voucher's number earns its own set,
// because a number typed in full is the strongest thing a person can mean.
const MENTION: i64 = 500;
const PREFIX: i64 = 700;
const EXACT: i64 = 900;
/// A voucher number typed in full: the most certain hit there is.
const NUMBER_EXACT: i64 = 950;
/// An amount or a date typed in full.
const FIGURE: i64 = 620;

/// What a hit is, which is also where pressing it leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HitKind {
    Ledger,
    Item,
    Voucher,
}

impl HitKind {
    /// Stable identifier, for the screen and for anything that reads a search.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ledger => "ledger",
            Self::Item => "item",
            Self::Voucher => "voucher",
        }
    }
}

/// One thing the search found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub kind: HitKind,
    /// The name to show and the name to open: a ledger's, an item's, a voucher's number.
    pub label: String,
    /// One line of context, so two hits that share a name can be told apart:
    /// the group a ledger sits in, an item's HSN and unit, a voucher's date and kind.
    pub detail: String,
    /// The day, for a voucher -- which is what the day book needs to open on it.
    pub date: Option<String>,
    /// How well it matched. Bigger is better; ties are broken by name.
    pub score: i64,
}

/// Search the books for `query`, best match first.
///
/// An empty query finds nothing: a box that is empty is not a question. `limit` of zero means
/// [`DEFAULT_LIMIT`].
pub fn find(
    conn: &rusqlite::Connection,
    company_id: i64,
    query: &str,
    limit: usize,
) -> Result<Vec<Hit>> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let limit = if limit == 0 { DEFAULT_LIMIT } else { limit };

    let mut hits = Vec::new();

    for account in ledger::list(conn, company_id, None)? {
        let score = score_name(&account.name, &needle);
        if score > 0 {
            hits.push(Hit {
                kind: HitKind::Ledger,
                label: account.name,
                detail: account.group_name,
                date: None,
                score,
            });
        }
    }

    for item in items::list(conn, company_id, false)? {
        // An HSN is a name a shopkeeper knows the goods by, so it is searched as one.
        let by_name = score_name(&item.name, &needle);
        let by_code = item
            .hsn
            .as_deref()
            .map(|hsn| score_name(hsn, &needle))
            .unwrap_or(0);
        let score = by_name.max(by_code);
        if score == 0 {
            continue;
        }
        let mut detail = match item.hsn.as_deref() {
            Some(hsn) => format!("HSN {hsn} · {}", item.unit),
            None => item.unit.clone(),
        };
        if !item.is_active {
            detail.push_str(" · retired");
        }
        hits.push(Hit {
            kind: HitKind::Item,
            label: item.name,
            detail,
            date: None,
            score,
        });
    }

    // The amount is only a question when the whole query is a number: a shopkeeper looking
    // for a bill of 1,180.00 types the figure, not a word that happens to contain digits.
    let wanted_amount = money::parse_amount(query).ok();

    for summary in voucher::summaries(
        conn,
        company_id,
        &VoucherFilter {
            include_cancelled: true,
            ..VoucherFilter::default()
        },
    )? {
        let number = summary.number.to_lowercase();
        let score = if number == needle {
            NUMBER_EXACT
        } else if number.starts_with(&needle) {
            PREFIX + 80
        } else if number.contains(&needle) {
            MENTION
        } else if summary.narration.to_lowercase().contains(&needle) {
            MENTION - 20
        } else if wanted_amount == Some(summary.total) || summary.date == needle {
            // A typed amount or a typed date both mean "the figure is what I am after".
            FIGURE
        } else {
            0
        };
        if score == 0 {
            continue;
        }
        let mut detail = format!(
            "{} · {} · {}",
            summary.date,
            kind_label(summary.voucher_type),
            money::format_amount(summary.total)
        );
        if summary.is_cancelled() {
            detail.push_str(" · cancelled");
        }
        hits.push(Hit {
            kind: HitKind::Voucher,
            label: summary.number,
            detail,
            date: Some(summary.date),
            score,
        });
    }

    // Best first; equal scores are settled by name so the list does not shuffle between
    // keystrokes, and kind last so a ledger and an item of the same name keep a fixed order.
    hits.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.label.to_lowercase().cmp(&right.label.to_lowercase()))
    });
    hits.truncate(limit);
    Ok(hits)
}

/// How well `name` answers `needle`, all lowercased: exact, prefix, mention, or not at all.
fn score_name(name: &str, needle: &str) -> i64 {
    let name = name.to_lowercase();
    if name == needle {
        EXACT
    } else if name.starts_with(needle) {
        PREFIX
    } else if name.contains(needle) {
        MENTION
    } else {
        0
    }
}

/// The voucher type as a shopkeeper names it.
fn kind_label(kind: VoucherType) -> &'static str {
    match kind {
        VoucherType::Sale => "Sale",
        VoucherType::Purchase => "Purchase",
        VoucherType::Payment => "Payment",
        VoucherType::Receipt => "Receipt",
        VoucherType::Contra => "Contra",
        VoucherType::Journal => "Journal",
        VoucherType::CreditNote => "Credit note",
        VoucherType::DebitNote => "Debit note",
        VoucherType::PurchaseOrder => "Purchase order",
        VoucherType::SalesOrder => "Sales order",
        VoucherType::DeliveryChallan => "Delivery challan",
        VoucherType::StockJournal => "Stock journal",
    }
}
