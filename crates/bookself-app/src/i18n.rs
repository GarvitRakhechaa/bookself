//! Every user-facing string, in one table.
//!
//! Three rules the tests hold us to:
//!
//! 1. Every key has text — a blank button is worse than a wrong word.
//! 2. Text stays pure ASCII: a Windows console in a legacy code page cannot draw
//!    `₹` or `—`, and this text is printed there first.
//! 3. Every report kind in `bookself_core::export` has its own label, so a new report
//!    cannot ship with a raw identifier on screen.
//!
//! Adding Hindi in v0.4 means one more `strings!` block and one more arm in
//! [`Lang::t`]; no call site changes, because the app never types a label inline.

/// A language. English is the only one until v0.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    /// English: the reference table every other language is checked against.
    #[default]
    En,
}

/// One variant per string. Ask for a [`Key`], never for a literal.
macro_rules! strings {
    ($($variant:ident => $text:literal),* $(,)?) => {
        /// A user-facing string. The text lives in [`Lang::t`].
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Key {
            $($variant,)*
        }

        impl Key {
            /// Every key in the table, so a test can walk all of them.
            pub const ALL: &'static [Key] = &[$(Key::$variant,)*];
        }

        impl Lang {
            /// The text for `key` in this language.
            pub fn t(self, key: Key) -> &'static str {
                match self {
                    Lang::En => match key {
                        $(Key::$variant => $text,)*
                    },
                }
            }
        }
    };
}

strings! {
    AppName => "Bookself",
    PreviewHeading => "Bookself - books preview",
    Company => "Company",
    BooksFile => "Books file:",
    FirstRun => "Created a set of demo books. Post your own entries next.",
    Reopened => "Using the demo books from the previous run.",
    CsvWritten => "CSV written to:",
    AmountInInr => "All amounts in INR",

    ReportTrialBalance => "Trial balance",
    ReportDayBook => "Day book",
    ReportLedgerStatement => "Ledger statement",
    ReportProfitAndLoss => "Profit and loss",
    ReportBalanceSheet => "Balance sheet",
    ReportGstSummary => "GST summary",
    ReportRatios => "Ratios",

    RatioGrossMargin => "Gross margin",
    RatioNetMargin => "Net margin",
    RatioCurrentRatio => "Current ratio",
    RatioQuickRatio => "Quick ratio",
    RatioDebtorDays => "Debtor days",
    RatioCreditorDays => "Creditor days",
    ColumnRatio => "Ratio",
    ColumnValue => "Value",
    ColumnFigures => "Figures",
    ReportCashFlow => "Cash flow",
    CashOperating => "Operating activities",
    CashInvesting => "Investing activities",
    CashFinancing => "Financing activities",
    CashOpening => "Cash and bank at the start",
    CashNetChange => "Net change",
    CashClosing => "Cash and bank at the end",
    CashTotal => "Total",
    ReportFundsFlow => "Funds flow",
    FundsOpening => "Working capital at the start",
    FundsClosing => "Working capital at the end",
    FundsProfit => "Profit for the period",
    FundsSources => "Sources",
    FundsApplications => "Applications",
    FundsTotalSources => "Total sources",
    FundsTotalApplications => "Total applications",
    FundsNetChange => "Sources less applications",
    ReportUnknown => "Report",

    ColumnDate => "Date",
    ColumnVoucher => "Voucher",
    ColumnType => "Type",
    ColumnLedger => "Ledger",
    ColumnGroup => "Group",
    ColumnNature => "Nature",
    ColumnDebit => "Debit",
    ColumnCredit => "Credit",
    ColumnBalance => "Balance",
    ColumnAmount => "Amount",
    ColumnSection => "Section",
    ColumnNarration => "Narration",
    ColumnStatus => "Status",

    RowTotal => "TOTAL",
    RowTotalIncome => "Total income",
    RowTotalExpense => "Total expense",
    RowNetProfit => "Net profit",
    RowNetLoss => "Net loss",
    RowTotalAssets => "Total assets",
    RowTotalLiabilities => "Total liabilities",
    RowProfitForPeriod => "Profit for the period",
    RowTotalOutput => "Total output tax",
    RowTotalInput => "Total input tax",
    RowNetPayable => "Net GST payable",
    RowCreditCarriedForward => "Input credit carried forward",

    SectionIncome => "Income",
    SectionExpense => "Expense",
    SectionOutput => "Output",
    SectionInput => "Input",

    SideDebit => "Dr",
    SideCredit => "Cr",

    StatusReady => "Ready.",
    NavDashboard => "Dashboard",
    NavLedgers => "Ledgers",
    NewCompanyHeading => "Create your first company",
    FieldCompanyName => "Company name",
    FieldStateCode => "State code",
    FieldFiscalYearStart => "Financial year starts",
    FieldLedgerName => "New ledger",
    FieldGroup => "Group",
    HintLedgerName => "e.g. Sharma Traders",
    ActionCreate => "Create company",
    ActionAdd => "Add ledger",
    ActionRefresh => "Refresh",
    NoLedgerYet => "No ledgers yet. Add one below.",
    MsgCompanyCreated => "Company created:",
    MsgLedgerCreated => "Ledger added:",
    HeadingMasters => "Ledger masters",
    HeadingLedgerForm => "Edit ledger",
    ActionNewLedger => "New ledger",
    ActionExportMasters => "Export masters (JSON)",
    ActionImportMasters => "Import masters (JSON)",
    FieldMastersFile => "Masters file",
    MsgNoMastersFile => "No masters file in the exports folder",
    ActionEdit => "Edit",
    ActionDelete => "Delete",
    ActionSave => "Save",
    FieldOpening => "Opening balance",
    FieldGstin => "GSTIN",
    HintOpening => "0.00",
    HintGstin => "27AAPFU0939F1ZV (optional)",
    HintFiscalYear => "2026-04-01",
    MsgWizardIntro => "Name your business. Nothing leaves this machine.",
    MsgChartReady => "A standard chart of accounts comes with the company: cash, bank, debtors, creditors, GST and common expenses.",
    MsgLedgerSaved => "Ledger saved:",
    MsgLedgerDeleted => "Ledger deleted.",
    MsgCannotDelete => "Not deleted:",
    MsgNameRequired => "Enter a name first.",

    NavSale => "Sale",
    NavPurchase => "Purchase",
    NavVouchers => "Vouchers",
    NavReports => "Reports",
    NavSafety => "Backup",
    NavSettings => "Settings",
    NavCreditNote => "Credit note",
    NavDebitNote => "Debit note",
    NavReceipt => "Receipt",
    NavPayment => "Payment",
    NavContra => "Contra",
    NavJournal => "Journal",
    FieldFrom => "Received from",
    FieldTo => "Deposit to",
    FieldPaidFrom => "Paid from",
    FieldPaidTo => "Paid to",
    FieldFromAccount => "From account",
    FieldToAccount => "To account",
    FieldDebitAccount => "Debit account",
    FieldCreditAccount => "Credit account",
    HeadingPreview => "Voucher preview",
    FieldParty => "Party",
    FieldSupplier => "Supplier",
    FieldPlaceOfSupply => "Place of supply",
    FieldGstRate => "GST rate",
    FieldTaxable => "Taxable amount",
    FieldNarration => "Narration",
    HintParty => "e.g. Sharma Traders",
    HintStateCode => "e.g. 27",
    HintAmount => "e.g. 12500.50",
    HintNarration => "optional",
    ActionChoose => "Pick",
    ActionPost => "Post voucher",
    ActionClear => "Clear",
    RowNextNumber => "Next number",
    RowTaxable => "Taxable value",
    RowGst => "GST",
    RowGrandTotal => "Total",
    MsgQuoteWaiting => "Enter a party and an amount to see the totals.",
    FieldDateFrom => "From",
    FieldDateTo => "To",
    ActionShowCancelled => "Show cancelled",
    ActionCancelVoucher => "Cancel voucher",
    FieldCancelReason => "reason",
    HintCancelReason => "e.g. wrong party",
    MsgCancelled => "Cancelled",
    MsgNoVoucherSelected => "Pick a voucher above to cancel it.",
    FieldSearch => "Search",
    HintSearch => "number, narration or type",
    FieldRegister => "Register",
    FieldGroupSummary => "Group summary",
    FieldCashBank => "Cash and bank only",
    FieldCashInBank => "Cash and bank",
    FieldReceivables => "Receivables",
    FieldPayables => "Payables",
    FieldTodaySales => "Sales today",
    HeadingExceptions => "Exceptions",
    MsgRunCheck => "Press Refresh to run the checks.",
    OptionAllTypes => "All vouchers",
    MsgNoRegister => "No vouchers of this type in this range.",
    MsgNoMatch => "Nothing matches the search.",
    MsgNoVouchers => "No vouchers in this range.",
    RowLiveTotal => "Live total",
    BadgeCancelled => "CANCELLED",
    FieldLedger => "Ledger",
    ActionRun => "Show",
    ActionExportCsv => "Export CSV",
    ActionExportJson => "Export JSON",
    MsgRunFirst => "Show a report first.",
    MsgExported => "Written to",
    MsgNoRows => "Nothing to show in this range.",
    MsgInBalance => "In balance",
    MsgOutOfBalance => "Out of balance",
    RowOpening => "Opening",
    RowClosing => "Closing",
    SectionAssets => "Assets",
    SectionLiabilities => "Liabilities",
    HeadingDoctor => "Check my books",
    FieldFolder => "Folder",
    FieldKeep => "Keep last",
    FieldAutoBackup => "Back up on start",
    ActionBackUpNow => "Back up now",
    ActionRestore => "Restore selected",
    ActionCheckNow => "Check now",
    ActionSaveSettings => "Save settings",
    MsgNoBackups => "No backups yet. One is written every time the app starts.",
    MsgSelectBackup => "Pick a backup from the list.",
    MsgBackupDone => "Backup written:",
    MsgRestored => "Restored. Safety copy:",
    MsgSettingsSaved => "Settings saved.",
    HeadingSettings => "Settings",
    FieldAppVersion => "App version",
    FieldLanguage => "Language",
    FieldDataFolder => "Data folder",
    FieldBackupsFolder => "Backups folder",
    FieldExportsFolder => "Exports folder",
    FieldCrashLogs => "Crash logs folder",
    FieldCrashFiles => "Crash files:",
    ActionOpenFolder => "Open",
    ActionTestNote => "Write a test note",
    MsgLanguageNote => "English. Hindi is planned for v0.4.",
    MsgCrashNote => "If the window ever closes on its own, one text file lands here. Nothing is sent anywhere.",
    MsgBackupSettingsNote => "How many backups to keep, and whether to take one at start, is on the Backup tab.",
    MsgNoCrashLogs => "none yet",
    MsgNoteWritten => "Note written:",
    HeadingShortcuts => "Keyboard shortcuts",
    KeysF1 => "F1",
    KeysCtrlDigits => "Ctrl+1 to Ctrl+7",
    KeysCtrlN => "Ctrl+N",
    KeysAltS => "Alt+S",
    KeysEsc => "Esc",
    ShortcutHelp => "Show or hide this list.",
    ShortcutScreens => "Dashboard, books, vouchers, reports, backup, settings, bank.",
    ShortcutNew => "Start a new voucher.",
    ShortcutPost => "Post the voucher (entry screen).",
    ShortcutClose => "Close this list.",
    MsgVoucherPosted => "Posted",

    NavBank => "Bank",
    HeadingBankStatement => "Bank statement",
    FieldStatementFile => "Statement file:",
    ActionReadFile => "Read the file",
    FieldWindowDays => "Days of drift:",
    ActionReconcile => "Reconcile",
    HeadingMatched => "Matched",
    HeadingOnlyStatement => "Only in the statement",
    HeadingOnlyBooks => "Only in the books",
    ColumnGapDays => "Days apart",
    FieldStatementClosing => "The bank says",
    FieldBookClosing => "The books say",
    MsgStatementFirst => "Read a statement file and pick the bank ledger, then reconcile.",
    MsgWindowDays => "Days of drift wants a whole number from 0 to 90.",
    MsgNothingOnSide => "Nothing on this side.",
}

/// The `kind()` values `bookself_core::export::Report` can produce.
///
/// Kept here so a test can prove every one of them has a label: add a report to the
/// engine without adding it here and the test fails, which is the point.
pub const REPORT_KINDS: &[&str] = &[
    "trial_balance",
    "day_book",
    "ledger_statement",
    "profit_and_loss",
    "balance_sheet",
    "gst_summary",
    "ratios",
    "cash_flow",
    "funds_flow",
];

impl Lang {
    /// "Masters imported: 1 new, 12 already here".
    ///
    /// A sentence with numbers in it lives here rather than in the table: the words and
    /// the order of the numbers are the language's business, and a `{}` in a table entry
    /// would force every future language to keep English's word order.
    pub fn masters_imported(self, added: usize, unchanged: usize) -> String {
        match self {
            Lang::En => format!("Masters imported: {added} new, {unchanged} already here"),
        }
    }

    /// "Statement read: 3 lines, 5,000.00 in, 1,259.00 out."
    ///
    /// The amounts arrive already formatted: the table stays a table, and the money
    /// formatting stays in `money.rs` where every other figure comes from.
    pub fn statement_read(self, lines: usize, money_in: &str, money_out: &str) -> String {
        match self {
            Lang::En => format!("Statement read: {lines} lines, {money_in} in, {money_out} out."),
        }
    }

    /// "3 matched, 1 only in the statement, 0 only in the books."
    pub fn reconciled(self, matched: usize, only_statement: usize, only_books: usize) -> String {
        match self {
            Lang::En => format!(
                "{matched} matched, {only_statement} only in the statement, {only_books} only in the books."
            ),
        }
    }

    /// What the gap between the two closing balances means, or that there is no gap to
    /// measure because the file did not say what the bank holds.
    pub fn difference_line(self, difference: &str) -> String {
        match self {
            Lang::En if difference.is_empty() => {
                "The file has no closing balance, so the two sides cannot be compared.".to_string()
            }
            Lang::En => format!("Statement closing less book closing: {difference}."),
        }
    }

    /// Label for a report kind, e.g. `"gst_summary"` -> `"GST summary"`.
    ///
    /// An unknown kind falls back to [`Key::ReportUnknown`] rather than showing a
    /// machine identifier on screen.
    pub fn report(self, kind: &str) -> &'static str {
        match kind {
            "trial_balance" => self.t(Key::ReportTrialBalance),
            "day_book" => self.t(Key::ReportDayBook),
            "ledger_statement" => self.t(Key::ReportLedgerStatement),
            "profit_and_loss" => self.t(Key::ReportProfitAndLoss),
            "balance_sheet" => self.t(Key::ReportBalanceSheet),
            "gst_summary" => self.t(Key::ReportGstSummary),
            "ratios" => self.t(Key::ReportRatios),
            "cash_flow" => self.t(Key::ReportCashFlow),
            "funds_flow" => self.t(Key::ReportFundsFlow),
            _ => self.t(Key::ReportUnknown),
        }
    }

    /// A cash flow section's words, keyed by
    /// [`bookself_core::reports::CashClass::name`].
    pub fn cash_class(self, class: &str) -> &'static str {
        match class {
            "investing" => self.t(Key::CashInvesting),
            "financing" => self.t(Key::CashFinancing),
            _ => self.t(Key::CashOperating),
        }
    }

    /// A ratio's own words, keyed by [`bookself_core::reports::RatioKey::name`].
    pub fn ratio(self, key: &str) -> &'static str {
        match key {
            "gross_margin" => self.t(Key::RatioGrossMargin),
            "net_margin" => self.t(Key::RatioNetMargin),
            "current_ratio" => self.t(Key::RatioCurrentRatio),
            "quick_ratio" => self.t(Key::RatioQuickRatio),
            "debtor_days" => self.t(Key::RatioDebtorDays),
            "creditor_days" => self.t(Key::RatioCreditorDays),
            _ => self.t(Key::RatioGrossMargin),
        }
    }
}
