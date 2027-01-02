//! Bookself core: the accounting engine.
//!
//! This crate is deliberately UI-free and network-free. It owns every rule about
//! money, vouchers and reports; the desktop app (or any future front end) is only a
//! client of these functions.
//!
//! Invariants (see `docs/domain-model.md`):
//! 1. Every voucher balances: `sum(debits) == sum(credits)`, or it is rejected.
//! 2. Money is always `i64` paise — never a float.
//! 3. A company can only post inside its financial year.
//!
//! ```no_run
//! use bookself_core::{CompanyOptions, db, company, voucher, reports, money};
//!
//! let conn = db::init(std::path::Path::new("/tmp/books.db")).unwrap();
//! let acme = company::create(&conn, "Acme Traders", &CompanyOptions {
//!     state_code: Some("08".into()), ..Default::default()
//! }).unwrap();
//!
//! let sale = voucher::sale(&conn, &acme, &voucher::SaleInput {
//!     party: "Ram Traders",
//!     taxable: money::parse_amount("10000").unwrap(),
//!     gst_rate_bp: 1800, // 18%
//!     ..Default::default()
//! }).unwrap();
//!
//! let tb = reports::trial_balance(&conn, acme.id, None).unwrap();
//! assert!(tb.balanced());
//! ```

pub mod appdirs;
pub mod backup;
/// Running balances: the jod every report reads instead of walking the book (schema v18).
pub mod balances;
pub mod bank_statement;
pub mod bill;
/// The bill on paper: one HTML file the shop's own browser prints (no PDF writer, no new
/// dependency -- see `docs/bill-scope.md`).
pub mod bill_details;
pub mod bill_html;
/// Bill-wise outstanding: which bills are open, due when, and how late -- the engine
/// behind v0.13.0's chase list.
pub mod billwise;
pub mod chart;
/// The clarification mark: which vouchers have been looked at, and what the paper said --
/// the engine behind m74.
pub mod clarify;
/// The chart of accounts: the group tree with each group's balance -- the screen behind m72.
pub mod coa;
pub mod company;
pub mod dates;
pub mod db;
pub mod document_html;
/// The edit log: what changed, when, and by what -- the audit trail behind m71.
pub mod editlog;
/// The NIC e-invoice JSON built from a bill, checked offline (m135).
pub mod einvoice;
pub mod error;
pub mod export;
pub mod fx;
pub mod gst_recon;
pub mod gstr1;
pub mod gstr3b;

/// Table 12 of GSTR-1: what left the shop, code by code.
pub mod hsn;
pub mod integrity;
/// Interest on what is overdue: simple interest from each bill's due date, both sides -- the
/// engine behind the interest report (m129).
pub mod interest;
pub mod items;
pub mod ledger;
pub mod masters;
pub mod models;
pub mod money;
pub mod recurring;
pub mod reports;
/// SmartFind: one box that finds a ledger, an item or a voucher by name.
pub mod search;
pub mod stock;
/// The people who use the books, and what each of them may do -- the roles behind m79.
pub mod upi;
pub mod users;
pub mod voucher;
pub mod vouchers;

pub use error::{BookselfError, Result};
pub use models::{Company, Entry, Group, Item, Ledger, LedgerBalance, Side, Voucher, VoucherType};
pub use stock::{ItemLine, NewLine, Position};

/// Options for [`company::create`]. All fields are optional except the name.
#[derive(Debug, Clone, Default)]
pub struct CompanyOptions {
    /// Financial year start (ISO date). Defaults to 1 April of the current Indian FY.
    pub fiscal_year_start: Option<String>,
    pub gstin: Option<String>,
    /// Two-digit GST state code, e.g. `"08"` for Rajasthan.
    pub state_code: Option<String>,
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
