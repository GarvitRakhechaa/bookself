//! Every user-facing string, in one table.
//!
//! Four rules the tests hold us to:
//!
//! 1. Every key has text in **every** language — a blank button is worse than a wrong
//!    word. The Hindi table is one exhaustive `match`, so a key without Hindi text does
//!    not compile.
//! 2. English stays pure ASCII: the terminal preview writes it to a Windows console in a
//!    legacy code page, which cannot draw `₹` or `—`. Hindi is Devanagari and is only
//!    ever drawn by the window, which loads a Devanagari font for it.
//! 3. Every report kind in `bookself_core::export` has its own label, so a new report
//!    cannot ship with a raw identifier on screen.
//! 4. A sentence with numbers in it is a method on [`Lang`], not a table entry: the word
//!    order is the language's business.
//!
//! Adding a language means one more `hindi!`-style table and one more arm in
//! [`Lang::t`]; no call site changes, because the app never types a label inline.

use bookself_core::users::Role;

/// A language of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    /// English: the reference table every other language is checked against.
    #[default]
    En,
    /// Hindi, in Devanagari. Needs a Devanagari font on the machine: see `fonts.rs`.
    Hi,
}

impl Lang {
    /// Every language the window offers, in the order the picker shows them.
    pub const ALL: &'static [Lang] = &[Lang::En, Lang::Hi];

    /// What to store in `app_meta`, and what the packager reads.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Hi => "hi",
        }
    }

    /// A stored code back to a language. An unknown code is `None`, never a guess.
    pub fn from_code(code: &str) -> Option<Lang> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" => Some(Lang::En),
            "hi" => Some(Lang::Hi),
            _ => None,
        }
    }

    /// The language's own name, in Latin letters so it reads on a machine that has no
    /// Devanagari font yet -- the picker has to be usable before the font is chosen.
    pub fn label(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Hi => "Hindi",
        }
    }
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

        /// The English text for `key`.
        fn english_text(key: Key) -> &'static str {
            match key {
                $(Key::$variant => $text,)*
            }
        }
    };
}

/// The Hindi table: one arm per [`Key`], and the compiler will not let one go missing.
macro_rules! hindi {
    ($($variant:ident => $text:literal),* $(,)?) => {
        /// The Hindi text for `key`.
        fn hindi_text(key: Key) -> &'static str {
            match key {
                $(Key::$variant => $text,)*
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
    ColumnParty => "Party",
    ColumnBills => "Bills",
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
    NavGroupBooks => "Books",
    NavGroupMasters => "Masters",
    NavGroupSetup => "Setup",

    ActionPickDay => "Pick a day",
    MonthJan => "January",
    MonthFeb => "February",
    MonthMar => "March",
    MonthApr => "April",
    MonthMay => "May",
    MonthJun => "June",
    MonthJul => "July",
    MonthAug => "August",
    MonthSep => "September",
    MonthOct => "October",
    MonthNov => "November",
    MonthDec => "December",
    WeekMon => "M",
    WeekTue => "T",
    WeekWed => "W",
    WeekThu => "T",
    WeekFri => "F",
    WeekSat => "S",
    WeekSun => "S",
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
    ActionExportVouchers => "Export vouchers (JSON)",
    ActionImportFile => "Import the chosen JSON",
    FieldImportFile => "Import file",
    MsgNoImportFile => "No JSON file in the exports folder",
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
    NavPurchaseOrder => "Purchase order",
    NavSalesOrder => "Sales order",
    NavDeliveryChallan => "Delivery challan",
    NavDocuments => "Orders & challans",
    DocTabOrders => "Orders",
    DocTabChallans => "Challans",
    FieldDocDate => "Date",
    MsgOrderPosted => "Order posted",
    MsgChallanPosted => "Challan posted",
    DocWaiting => "Waiting for a bill",
    DocBilledAs => "Billed as",
    MsgDocumentNoMoney => "A document carries goods and no money: nothing posts to the ledgers.",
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
    ActionBack => "Back",
    ActionClear => "Clear",
    RowNextNumber => "Next number",
    RowTaxable => "Taxable value",
    RowGst => "GST",
    RowGrandTotal => "Total",
    BillBilledIn => "Billed in",
    BillAtRate => "at",
    ColumnCurrency => "Currency",
    FieldCurrency => "Bill currency",
    FieldBooksCurrency => "Books currency",
    HintRate => "rupees per unit, e.g. 83.25",
    MsgAllAmountsInr => "All amounts in INR",
    FieldForexGainLoss => "Forex gain / loss",
    RowGross => "Gross value",
    RowLessDiscount => "Less: discount",
    RowRoundOff => "Round off",
    RowTransportCharges => "Transport Charges",
    RowPackingCharges => "P&F / Other Charges",
    RowTestingCharges => "Testing Charges",
    RowTcs => "TCS",
    FieldTransportCharges => "Transport charges",
    FieldPackingCharges => "P&F / other charges",
    FieldTestingCharges => "Testing charges",
    FieldTcsRate => "TCS rate",
    FieldDiscount => "Discount",
    DiscountNone => "No discount",
    DiscountPercent => "Percent",
    DiscountAmount => "Rupees",
    FieldRoundOff => "Round off the total",
    MsgRoundOffHint => "to the nearest rupee",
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
    MsgPartyRegisterNoParty => "bills here carry no debtor or creditor line, so they are on no party row",
    RowLiveTotal => "Live total",
    BadgeCancelled => "CANCELLED",
    FieldLedger => "Ledger",
    ActionRun => "Show",
    ActionExportCsv => "Export CSV",
    ActionExportJson => "Export JSON",
    MsgRunFirst => "Show a report first.",
    MsgExported => "Written to",
    MsgNoRows => "Nothing to show in this range.",
    MsgDrillHint => "Press a name to open what is behind it.",
    FieldFind => "Find",
    HintFind => "a ledger, an item, or a voucher number",
    MsgNoHits => "nothing by that name",
    ActionConfigure => "Configure",
    ActionReset => "Reset",
    MsgConfigureHint => "F12 - choose the columns this table shows, and their order.",
    MsgNoColumns => "this screen has no columns to change",
    NavEditLog => "Edit log",
    MsgEditLogHint => "Every change to the books, newest first.",
    MsgNoChanges => "nothing has changed in this window",
    ColumnWhen => "When",
    ColumnWhat => "What",
    ColumnAction => "Action",
    ColumnName => "Name",
    ColumnDetail => "Detail",
    LogCreated => "created",
    LogAltered => "altered",
    LogDeleted => "deleted",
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
    MsgLanguageNotSaved => "Language changed for this session, but it could not be saved to the books file.",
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
    MsgLanguageNote => "English or Hindi. The window, its reports and its buttons follow this choice.",
    FieldTheme => "Theme",
    ThemeSystem => "Follow this PC",
    ThemeLight => "Light",
    ThemeDark => "Dark",
    MsgThemeNote => "The whole window changes colour. The paper a bill is printed on does not.",
    FieldUpdates => "Updates",
    FieldCheckByItself => "Check by itself",
    ActionUpdate => "Update",
    MsgUpdateChecking => "Asking GitHub...",
    MsgUpdateLatest => "This is the newest version.",
    MsgUpdateAvailable => "A newer version is out:",
    MsgUpdateUnreachable => "Could not reach GitHub. Your books are not affected.",
    MsgUpdateNever => "Not checked yet.",
    MsgUpdatePrivacy => "The check fetches one file from GitHub and sends nothing about your books. When a newer version is found, its program and its notes are downloaded too.",
    ActionUpdatePage => "Open the page",
    MsgUpdateDownloading => "Downloading",
    MsgUpdateRestarting => "Starting the new version",
    MsgUpdateFailedDown => "The download did not finish. Nothing was replaced; try again.",
    MsgUpdateFailedSum => "The file that arrived is not the file that was published. Nothing was replaced.",
    MsgUpdateFailedPlace => "This computer would not let Bookself replace its own file. Use the page to install it.",
    MsgUpdateTestBuild => "Downloaded and checked. This is a test build, so nothing was replaced. The file is at",
    MsgUpdatedTo => "Updated to",
    MsgCrashNote => "If the window ever closes on its own, one text file lands here. Nothing is sent anywhere.",
    MsgBackupSettingsNote => "How many backups to keep, and whether to take one at start, is on the Backup tab.",
    MsgNoCrashLogs => "none yet",
    MsgNoteWritten => "Note written:",
    MsgFolderNotOpened => "The folder could not be opened:",
    HeadingShortcuts => "Keyboard shortcuts",
    KeysF1 => "F1",
    KeysCtrlDigits => "Ctrl+1 to Ctrl+8",
    KeysCtrlN => "Ctrl+N",
    KeysAltS => "Alt+S",
    KeysEsc => "Esc",
    ShortcutHelp => "Show or hide this list.",
    ShortcutScreens => "Dashboard, books, vouchers, reports, backup, settings, bank.",
    ShortcutNew => "Start a new voucher.",
    ShortcutPost => "Post the voucher (entry screen).",
    ShortcutFillScreen => "Fill this screen with the window.",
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
    MsgLanguageNeedsFont => "Hindi needs a Devanagari font: set BOOKSELF_FONT to a .ttf file, or install Nirmala UI.",
    FieldHindiFont => "Hindi font",
    NavReturns => "GSTR-1 / 3B",
    HeadingReturns => "GST returns",
    FieldReturnPeriod => "Return period",
    HintReturnPeriod => "2026-12 or 122026",
    ActionBuildReturn => "Build the returns",
    FieldGstr1 => "GSTR-1, outward supplies",
    FieldGstr3b => "GSTR-3B, summary and credit",
    RowInvoices => "Invoices",
    RowTax => "Tax",
    RowItc => "Input credit",
    RowNil => "Nil rated",
    MsgNoGstin => "This company has no GSTIN: set it before a return can be built.",
    MsgReturnBuilt => "Built for",
    MsgReturnNothingSent => "Nothing was sent anywhere: the files are yours to upload.",

    NavItems => "Items",
    HeadingItems => "Item master",
    HeadingItemForm => "Edit item",
    ActionNewItem => "New item",
    ActionAddItem => "Add item",
    ActionRetire => "Retire",
    ActionUnretire => "Un-retire",
    ColumnItem => "Item",
    ColumnUnit => "Unit",
    ColumnHsn => "HSN",
    ColumnGstRate => "GST rate",
    ColumnOpening => "Opening",
    ColumnIn => "In",
    ColumnOut => "Out",
    ColumnClosing => "Closing",
    ColumnRate => "Rate",
    ColumnQty => "Qty",
    FieldItem => "Item",
    FieldItemName => "Item name",
    FieldUnit => "Unit",
    FieldHsn => "HSN code",
    FieldOpeningQty => "Opening quantity",
    FieldOpeningRate => "Opening rate",
    HintItemName => "e.g. Urad Dal",
    HintUnit => "pcs, kg, box",
    HintHsn => "4, 6 or 8 digits",
    HintOpeningQty => "e.g. 2.5",
    HintOpeningRate => "e.g. 120.00",
    NoItemYet => "No items yet. Add one below.",
    MsgItemCreated => "Item added:",
    MsgItemSaved => "Item saved:",
    MsgItemRetired => "Item retired:",
    MsgItemUnretired => "Item back in the picker:",
    MsgItemDeleted => "Item deleted:",
    HeadingStock => "Stock on the shelf",
    RowTotalValue => "Total stock value",
    ReportStockSummary => "Stock summary",
    ReportItemLedger => "Item ledger",
    ReportOutstanding => "Outstanding / ageing",
    FieldAsOn => "Aged as on",
    MsgNoOutstanding => "nothing is outstanding on this side",
    ReportBillWise => "Bill-wise outstanding",
    BillLate => "Late",
    BillOnAccount => "on account",
    BillAdvance => "advance",
    RowOverdue => "Overdue",
    RowDueNextWeek => "Due in 7 days",
    NavShop => "My shop",
    HeadingShop => "My shop",
    MsgShopNote => "These lines print at the top and the bottom of every bill.",
    FieldAddress => "Address",
    FieldPhone => "Phone",
    FieldEmail => "Email",
    FieldBillFooter => "Bill footer",
    HintAddress => "e.g. 12, Johari Bazar, Jaipur 302003",
    HintPhone => "e.g. 98290 12345",
    HintEmail => "e.g. shop@example.com",
    HintBillFooter => "e.g. Goods once sold will not be taken back.",
    ActionSaveDetails => "Save these details",
    MsgDetailsSaved => "Saved: these lines will print on the next bill.",
    BillTitleSale => "TAX INVOICE",
    BillTitlePurchase => "PURCHASE BILL",
    BillTitleCreditNote => "CREDIT NOTE",
    BillTitleDebitNote => "DEBIT NOTE",
    BillTo => "Bill to",
    BillNumber => "Bill no.",
    FieldCgst => "CGST",
    FieldSgst => "SGST",
    FieldIgst => "IGST",
    RowInWords => "In words",
    MsgCheckBeforePrinting => "Check before printing",
    ActionPrintBill => "Print this bill",
    BillCopyOriginal => "Original for Recipient",
    BillCopyDuplicate => "Duplicate for Supplier/Transporter",
    BillCopyTriplicate => "Triplicate for Supplier",
    BillMobile => "Mobile No.",
    BillEmail => "Email Id",
    BillPoNo => "P.O. No.",
    BillPoDate => "P.O. Date",
    BillChallanNo => "Challan No.",
    BillChallanDate => "Challan Date",
    BillTransport => "Transport Name",
    BillLrNo => "L.R. No.",
    BillLrDate => "L.R. Date",
    BillVehicle => "Vehicle No.",
    BillEway => "E-Way Bill No.",
    BillPaymentTerm => "Payment Term",
    BillDue => "Due",
    BillDays => "Days",
    BillBuyerBox => "(Buyer) Bill to Party",
    BillShipTo => "Ship to Party",
    BillPan => "PAN No.",
    BillSr => "Sr",
    BillGstColumn => "GST",
    BillPer => "Per",
    BillEoe => "E. & O.E.",
    BillTotalQty => "Total Qty",
    BillTaxableAmount => "Taxable Amount",
    BillCgstAmount => "CGST Amount",
    BillSgstAmount => "SGST Amount",
    BillIgstAmount => "IGST Amount",
    BillGrandTotal => "Grand Total",
    BillBankDetails => "Company Bank Details",
    BillAccountNo => "A/C",
    BillIfsc => "IFSC Code",
    BillBranch => "Branch",
    BillAmountInWords => "Amount in words",
    BillNote => "Note",
    BillTerms => "Terms & Conditions",
    BillForShop => "For",
    BillProprietor => "Proprietor / Auth Sign.",
    HeadingLetterhead => "What prints at the top and the bottom of a bill",
    FieldTagline => "Tagline",
    HintTagline => "What the shop deals in, in one line",
    FieldShopPan => "PAN",
    FieldBankName => "Bank",
    FieldBankAccount => "Account no.",
    FieldBankIfsc => "IFSC",
    FieldBankBranch => "Branch",
    FieldTerms => "Terms and conditions, one per line",
    HintTerms => "Goods once sold will not be taken back.",
    MsgLetterheadSaved => "Letterhead saved",
    HeadingPartyPaper => "What prints about this party",
    FieldPartyAddress => "Address",
    HintPartyAddress => "Line by line, as it should print on a bill",
    FieldShipTo => "Ship to",
    HintShipTo => "Leave blank if the goods go to the address above",
    FieldPartyPan => "PAN",
    HintPan => "Five letters, four digits and a letter",
    HintBankName => "The bank the money comes back to",
    HintBankAccount => "Account number as it prints on a cheque",
    HintBankIfsc => "Eleven characters, e.g. HDFC0001234",
    HintBankBranch => "The branch, as the bank writes it",
    MsgPartyPaperSaved => "Saved for this party",
    HeadingBillDetails => "The block across the top of the paper",
    MsgBillDetailsNote => "PO, challan, transporter, lorry receipt, e-way and credit days. None of it moves a rupee; it only prints.",
    FieldCreditDays => "Credit days",
    HintCreditDays => "Leave blank for cash",
    ActionSaveBillDetails => "Save the bill details",
    MsgBillDetailsSaved => "Bill details saved",
    FieldCopy => "Which copy",
    ActionPrintThermal => "58 mm roll",
    ActionMakeBill => "Make a bill",
    ActionMakeChallan => "Make a challan",
    MsgChallanBilled => "challan billed",
    PaperA4 => "A4",
    PaperRoll => "58 mm",
    PaperText => "Text",
    PaperSalesOrder => "SALES ORDER",
    PaperPurchaseOrder => "PURCHASE ORDER",
    PaperChallan => "DELIVERY CHALLAN",
    PaperTo => "To",
    PaperGoodsValue => "Value of goods",
    PaperNotABill => "Not a bill: no tax has been charged on this paper.",
    PaperCancelled => "CANCELLED",
    PaperPrint => "Print this paper",
    MsgPaperWritten => "Paper written to",
    MsgLinesFromDocument => "Lines taken from",
    ActionSaveText => "Text copy",
    MsgThermalWritten => "58 mm sheet written to",
    MsgTextWritten => "Text copy written to",
    ActionPrintSelected => "Print bill",
    MsgBillWritten => "Bill written to",
    MsgBillRefused => "Nothing printed:",
    HeadingItemLines => "Item lines",
    ActionAddLine => "Add line",
    ActionRemoveLine => "Remove",
    RowLinesTotal => "Lines total",
    MsgNoLines => "No item lines: this bill posts as a lump sum.",
    MsgTaxableFromLines => "the taxable value is the lines' total",
    MsgLineItemRequired => "Pick an item before adding the line.",
    MsgLineAlreadyThere => "That item is already on this bill. Add the quantities into one line.",
    HintLineQty => "e.g. 2.5",
    HintLineRate => "per unit",
    NavRecurring => "Recurring",
    HeadingRecurring => "Vouchers that come round again",
    HeadingRecurringForm => "New template",
    ActionPostDue => "Post what is due",
    ActionPause => "Pause",
    ActionResume => "Resume",
    FieldRecurringLabel => "Name",
    FieldEveryDays => "Every (days)",
    FieldNextDue => "Next due",
    HintRecurringLabel => "Shop rent",
    MsgNothingDue => "Nothing is due today",
    MsgNoRecurring => "No templates yet. Add one below: the rent, the milk bill, the cheque you write every month.",
    MsgRecurringDeleted => "Template deleted. The vouchers it posted stay in the books.",
    NavChart => "Chart of accounts",
    FieldChartAsOn => "As on",
    MsgChartHint => "Every group the books are kept in, with the ledgers filed under it. Press a ledger to open its account.",
    MsgChartEmpty => "No groups yet: a company is born with the standard chart, so this is a books file that lost its masters.",
    NavExchange => "Import / export",
    HeadingExchangeExport => "Out of the books",
    HeadingExchangeImport => "Into the books",
    ActionCheckFile => "Check the file",
    MsgExchangeHint => "Masters carry the chart, the ledgers and the items; vouchers carry the transactions. Both are JSON files in the exports folder, and neither leaves this machine by itself.",
    MsgCheckFirst => "Check the file first: what is imported is what was read out loud here.",
    NavClarify => "Clarification",
    MsgClarifyHint => "Pick a voucher and mark it once you have looked at the paper. A mark changes no figure: it says who checked what, and the day a cheque cleared when there is one.",
    FieldClearedOn => "Cleared on",
    FieldNote => "Note",
    ActionMarkClarified => "Mark as looked at",
    ActionUnmark => "Take the mark off",
    FilterAll => "All",
    FilterMarked => "Looked at",
    FilterUnmarked => "Still to check",
    ColumnLookedAt => "Checked",
    MsgNotLookedAt => "not yet",
    MsgNoMark => "There was no mark on that voucher.",
    MsgExceptionsHint => "The doctor reads the books and lists what does not add up. A line opens the day or the account it is about.",
    MsgNoExceptions => "Nothing to report: every check passed.",
    HeadingChecks => "The checks",
    MsgCheckOk => "ok",
    MsgCheckFailed => "failed",
    FaultReference => "Broken reference",
    FaultOrphanEntry => "Entry with nothing above it",
    FaultUnbalanced => "Unbalanced voucher",
    FaultStub => "Voucher with too few lines",
    FaultDuplicate => "Shared voucher number",
    FaultTrialBalance => "Trial balance",
    NavEntry => "New voucher",
    KeysCtrlK => "Ctrl+K",
    ShortcutGoTo => "Go to any screen",
    KeysTab => "Tab / Shift+Tab",
    KeysF11 => "F11",
    KeysCtrlPlus => "Ctrl +",
    KeysCtrlMinus => "Ctrl -",
    KeysCtrlZero => "Ctrl 0",
    ShortcutZoomIn => "Bigger type",
    ShortcutZoomOut => "Smaller type",
    ShortcutZoomReset => "Type back to normal",
    KeysF12 => "F12",
    ShortcutTab => "Move through the fields",
    HeadingGoTo => "Go to",
    HintGoTo => "Type a screen's name",
    MsgGoToNothing => "No screen by that name.",
    LoginHeading => "Who is posting?",
    LoginFirstOwner => "Add the owner",
    LoginPin => "PIN",
    LoginConfirm => "PIN again",
    LoginSignIn => "Sign in",
    MsgSignedIn => "Signed in as",
    MsgPinMismatch => "The two PINs are not the same.",
    MsgNotAllowed => "Only the owner can do that.",
    MsgPersonAdded => "Added",
    ActionSwitchUser => "Switch user",
    MsgSignOutNotSaved => "Signed out here, but the books file still names the last person.",
    ActionPeople => "People",
    RoleOwner => "Owner",
    RoleAccountant => "Accountant",
    RoleOperator => "Operator",
    ColumnWho => "Who",
    ReportStatistics => "Statistics",
    StatMasters => "Masters",
    StatBusiest => "Busiest day",
    ColumnCount => "Count",
    ReportRegisterSale => "Sales register",
    ReportRegisterSaleByParty => "Sales register (party wise)",
    ReportRegisterPurchaseByParty => "Purchase register (party wise)",
    ReportRegisterPurchase => "Purchase register",
    ReportRegisterPayment => "Payment register",
    ReportRegisterReceipt => "Receipt register",
    ReportRegisterContra => "Contra register",
    ReportRegisterJournal => "Journal register",
    ReportRegisterCreditNote => "Credit note register",
    ReportRegisterDebitNote => "Debit note register",
    ColumnParticulars => "Particulars",
    ReportGroupVouchers => "Group vouchers",
    HintGroupName => "Sundry Debtors",
    HeadingUpdate => "Bookself update",
    MsgUpdateWhatsNew => "What is new",
    MsgUpdateReady => "The new version is downloaded and checked. Bookself restarts by itself in a moment.",
    ActionUpdateRestart => "Restart now",
    ActionUpdateLater => "Later",
    MsgUpdateKeepWork => "Press Later if a bill is open: it is installed the next time Bookself starts.",
    ActionUpdateRetry => "Try again",
    FieldPaper => "Paper",
    PaperA5 => "A5 (half sheet)",
    ActionPrintAllBills => "Print all bills on screen",
    MsgPrintAllNote => "one file, one bill to a page",
    MsgPrintAllWritten => "All bills written to",
    NavStockJournal => "Stock journal",
    MsgStockJournalHint => "written off, found, taken for the shop",
    FieldJournalQty => "Quantity (+ in, - out)",
    HintJournalQty => "e.g. -2.5",
    MsgStockJournalSign => "2.5 brings goods in, -2.5 takes them out. The rate is the shelf's own average.",
    MsgStockJournalNote => "A stock journal moves goods and no money: it posts no ledger line, so it never reaches the GST returns, the trial balance or the profit & loss.",
}

// The Hindi table, in the same order as the English one.
//
// Devanagari only: the window draws it with a Devanagari font loaded from the machine
// (`fonts.rs`), never through an English console, which is why the ASCII rule applies to
// `Lang::En` alone. Technical names -- GST, GSTIN, CSV, JSON, the key names -- stay in
// Latin letters, the way a shopkeeper says them.
hindi! {
    AppName => "Bookself",
    PreviewHeading => "बुकसेल्फ - बहीखाता पूर्वावलोकन",
    Company => "कंपनी",
    BooksFile => "बहीखाता फ़ाइल:",
    FirstRun => "डेमो बहीखाता बन गया। अब अपनी एंट्री पोस्ट करें।",
    Reopened => "पिछली बार वाला डेमो बहीखाता इस्तेमाल हो रहा है।",
    CsvWritten => "CSV यहाँ लिखी गई:",
    AmountInInr => "सभी राशियाँ INR में",
    ReportTrialBalance => "तलपट",
    ReportDayBook => "रोज़नामचा",
    ReportLedgerStatement => "खाता विवरण",
    ReportProfitAndLoss => "लाभ-हानि खाता",
    ReportBalanceSheet => "चिट्ठा",
    ReportGstSummary => "GST सारांश",
    ReportRatios => "अनुपात",
    RatioGrossMargin => "सकल मार्जिन",
    RatioNetMargin => "शुद्ध मार्जिन",
    RatioCurrentRatio => "चालू अनुपात",
    RatioQuickRatio => "तरल अनुपात",
    RatioDebtorDays => "देनदार दिन",
    RatioCreditorDays => "लेनदार दिन",
    ColumnRatio => "अनुपात",
    ColumnValue => "मान",
    ColumnFigures => "आँकड़े",
    ReportCashFlow => "नकदी प्रवाह",
    CashOperating => "परिचालन गतिविधियाँ",
    CashInvesting => "निवेश गतिविधियाँ",
    CashFinancing => "वित्तीय गतिविधियाँ",
    CashOpening => "शुरू में नकद और बैंक",
    CashNetChange => "शुद्ध परिवर्तन",
    CashClosing => "अंत में नकद और बैंक",
    CashTotal => "कुल",
    ReportFundsFlow => "निधि प्रवाह",
    FundsOpening => "शुरू में कार्यशील पूँजी",
    FundsClosing => "अंत में कार्यशील पूँजी",
    FundsProfit => "अवधि का लाभ",
    FundsSources => "स्रोत",
    FundsApplications => "उपयोग",
    FundsTotalSources => "कुल स्रोत",
    FundsTotalApplications => "कुल उपयोग",
    FundsNetChange => "स्रोत घटा उपयोग",
    ReportUnknown => "रिपोर्ट",
    ColumnDate => "दिनांक",
    ColumnVoucher => "वाउचर",
    ColumnType => "प्रकार",
    ColumnLedger => "खाता",
    ColumnParty => "पक्ष",
    ColumnBills => "बिल",
    ColumnGroup => "समूह",
    ColumnNature => "प्रकृति",
    ColumnDebit => "नामे",
    ColumnCredit => "जमा",
    ColumnBalance => "शेष",
    ColumnAmount => "राशि",
    ColumnSection => "खंड",
    ColumnNarration => "विवरण",
    ColumnStatus => "स्थिति",
    RowTotal => "कुल",
    RowTotalIncome => "कुल आय",
    RowTotalExpense => "कुल व्यय",
    RowNetProfit => "शुद्ध लाभ",
    RowNetLoss => "शुद्ध हानि",
    RowTotalAssets => "कुल संपत्ति",
    RowTotalLiabilities => "कुल देनदारी",
    RowProfitForPeriod => "अवधि का लाभ",
    RowTotalOutput => "कुल निर्गत कर",
    RowTotalInput => "कुल इनपुट कर",
    RowNetPayable => "देय शुद्ध GST",
    RowCreditCarriedForward => "आगे ले जाया इनपुट क्रेडिट",
    SectionIncome => "आय",
    SectionExpense => "व्यय",
    SectionOutput => "निर्गत",
    SectionInput => "इनपुट",
    SideDebit => "नामे",
    SideCredit => "जमा",
    StatusReady => "तैयार।",
    NavDashboard => "डैशबोर्ड",
    NavLedgers => "खाते",
    NavGroupBooks => "किताबें",
    NavGroupMasters => "मास्टर",
    NavGroupSetup => "सेटअप",

    ActionPickDay => "दिन चुनें",
    MonthJan => "जनवरी",
    MonthFeb => "फ़रवरी",
    MonthMar => "मार्च",
    MonthApr => "अप्रैल",
    MonthMay => "मई",
    MonthJun => "जून",
    MonthJul => "जुलाई",
    MonthAug => "अगस्त",
    MonthSep => "सितंबर",
    MonthOct => "अक्टूबर",
    MonthNov => "नवंबर",
    MonthDec => "दिसंबर",
    WeekMon => "सो",
    WeekTue => "मं",
    WeekWed => "बु",
    WeekThu => "गु",
    WeekFri => "शु",
    WeekSat => "श",
    WeekSun => "र",
    NewCompanyHeading => "अपनी पहली कंपनी बनाएँ",
    FieldCompanyName => "कंपनी का नाम",
    FieldStateCode => "राज्य कोड",
    FieldFiscalYearStart => "वित्त वर्ष शुरू",
    FieldLedgerName => "नया खाता",
    FieldGroup => "समूह",
    HintLedgerName => "जैसे शर्मा ट्रेडर्स",
    ActionCreate => "कंपनी बनाएँ",
    ActionAdd => "खाता जोड़ें",
    ActionRefresh => "रीफ़्रेश",
    NoLedgerYet => "अभी कोई खाता नहीं। नीचे एक जोड़ें।",
    MsgCompanyCreated => "कंपनी बन गई:",
    MsgLedgerCreated => "खाता जुड़ गया:",
    HeadingMasters => "खाता मास्टर",
    HeadingLedgerForm => "खाता संपादित करें",
    ActionNewLedger => "नया खाता",
    ActionExportMasters => "मास्टर निर्यात (JSON)",
    ActionExportVouchers => "वाउचर निर्यात (JSON)",
    ActionImportFile => "चुनी हुई JSON आयात करें",
    FieldImportFile => "आयात फ़ाइल",
    MsgNoImportFile => "exports फ़ोल्डर में कोई JSON फ़ाइल नहीं",
    ActionEdit => "संपादित करें",
    ActionDelete => "हटाएँ",
    ActionSave => "सहेजें",
    FieldOpening => "प्रारंभिक शेष",
    FieldGstin => "GSTIN",
    HintOpening => "0.00",
    HintGstin => "27AAPFU0939F1ZV (वैकल्पिक)",
    HintFiscalYear => "2026-04-01",
    MsgWizardIntro => "अपने व्यापार का नाम लिखें। कुछ भी इस मशीन से बाहर नहीं जाता।",
    MsgChartReady => "कंपनी के साथ मानक खाता-सूची आती है: नकद, बैंक, देनदार, लेनदार, GST और आम खर्च।",
    MsgLedgerSaved => "खाता सहेजा गया:",
    MsgLedgerDeleted => "खाता हट गया।",
    MsgCannotDelete => "नहीं हटा:",
    MsgNameRequired => "पहले नाम लिखें।",
    NavSale => "बिक्री",
    NavPurchase => "खरीद",
    NavVouchers => "वाउचर",
    NavReports => "रिपोर्ट",
    NavSafety => "बैकअप",
    NavSettings => "सेटिंग्स",
    NavCreditNote => "क्रेडिट नोट",
    NavDebitNote => "डेबिट नोट",
    NavPurchaseOrder => "खरीद ऑर्डर",
    NavSalesOrder => "बिक्री ऑर्डर",
    NavDeliveryChallan => "डिलीवरी चालान",
    NavDocuments => "ऑर्डर और चालान",
    DocTabOrders => "ऑर्डर",
    DocTabChallans => "चालान",
    FieldDocDate => "दिनांक",
    MsgOrderPosted => "ऑर्डर लिखा गया",
    MsgChallanPosted => "चालान लिखा गया",
    DocWaiting => "बिल बाकी",
    DocBilledAs => "बिल",
    MsgDocumentNoMoney => "चालान/ऑर्डर में माल होता है, पैसा नहीं: बही में कुछ नहीं जाता।",
    NavReceipt => "रसीद",
    NavPayment => "भुगतान",
    NavContra => "कॉन्ट्रा",
    NavJournal => "जर्नल",
    FieldFrom => "किससे मिला",
    FieldTo => "कहाँ जमा",
    FieldPaidFrom => "कहाँ से दिया",
    FieldPaidTo => "किसे दिया",
    FieldFromAccount => "किस खाते से",
    FieldToAccount => "किस खाते में",
    FieldDebitAccount => "नामे खाता",
    FieldCreditAccount => "जमा खाता",
    HeadingPreview => "वाउचर पूर्वावलोकन",
    FieldParty => "पार्टी",
    FieldSupplier => "आपूर्तिकर्ता",
    FieldPlaceOfSupply => "आपूर्ति का स्थान",
    FieldGstRate => "GST दर",
    FieldTaxable => "कर योग्य राशि",
    FieldNarration => "विवरण",
    HintParty => "जैसे शर्मा ट्रेडर्स",
    HintStateCode => "जैसे 27",
    HintAmount => "जैसे 12500.50",
    HintNarration => "वैकल्पिक",
    ActionChoose => "चुनें",
    ActionPost => "वाउचर पोस्ट करें",
    ActionBack => "पीछे",
    ActionClear => "खाली करें",
    RowNextNumber => "अगला नंबर",
    RowTaxable => "कर योग्य मूल्य",
    RowGst => "GST",
    RowGrandTotal => "कुल",
    BillBilledIn => "बिल इस मुद्रा में",
    BillAtRate => "दर",
    ColumnCurrency => "मुद्रा",
    FieldCurrency => "बिल की मुद्रा",
    FieldBooksCurrency => "बही की मुद्रा",
    HintRate => "प्रति यूनिट रुपये, जैसे 83.25",
    MsgAllAmountsInr => "सभी राशियाँ INR में",
    FieldForexGainLoss => "विदेशी मुद्रा लाभ / हानि",
    RowGross => "सकल मूल्य",
    RowLessDiscount => "घटाओ: छूट",
    RowRoundOff => "राउंड ऑफ",
    RowTransportCharges => "ढुलाई का खर्च",
    RowPackingCharges => "पैकिंग / अन्य खर्च",
    RowTestingCharges => "जाँच का खर्च",
    RowTcs => "टीसीएस",
    FieldTransportCharges => "ढुलाई का खर्च",
    FieldPackingCharges => "पैकिंग / अन्य खर्च",
    FieldTestingCharges => "जाँच का खर्च",
    FieldTcsRate => "टीसीएस दर",
    FieldDiscount => "छूट",
    DiscountNone => "कोई छूट नहीं",
    DiscountPercent => "प्रतिशत",
    DiscountAmount => "रुपये",
    FieldRoundOff => "कुल राशि राउंड करें",
    MsgRoundOffHint => "पूरे रुपये में",
    MsgQuoteWaiting => "कुल देखने के लिए पार्टी और राशि भरें।",
    FieldDateFrom => "से",
    FieldDateTo => "तक",
    ActionShowCancelled => "रद्द दिखाएँ",
    ActionCancelVoucher => "वाउचर रद्द करें",
    FieldCancelReason => "कारण",
    HintCancelReason => "जैसे गलत पार्टी",
    MsgCancelled => "रद्द",
    MsgNoVoucherSelected => "रद्द करने के लिए ऊपर से वाउचर चुनें।",
    FieldSearch => "खोजें",
    HintSearch => "नंबर, विवरण या प्रकार",
    FieldRegister => "रजिस्टर",
    FieldGroupSummary => "समूह सारांश",
    FieldCashBank => "केवल नकद और बैंक",
    FieldCashInBank => "नकद और बैंक",
    FieldReceivables => "प्राप्य",
    FieldPayables => "देय",
    FieldTodaySales => "आज की बिक्री",
    HeadingExceptions => "गड़बड़ियाँ",
    MsgRunCheck => "जाँच चलाने के लिए रीफ़्रेश दबाएँ।",
    OptionAllTypes => "सभी वाउचर",
    MsgNoRegister => "इस अवधि में इस प्रकार का कोई वाउचर नहीं।",
    MsgNoMatch => "खोज से कुछ नहीं मिला।",
    MsgNoVouchers => "इस अवधि में कोई वाउचर नहीं।",
    MsgPartyRegisterNoParty => "बिल पर देनदार या लेनदार की पंक्ति नहीं है, इसलिए वे किसी पक्ष की पंक्ति में नहीं हैं",
    RowLiveTotal => "लाइव कुल",
    BadgeCancelled => "रद्द",
    FieldLedger => "खाता",
    ActionRun => "दिखाएँ",
    ActionExportCsv => "CSV निर्यात",
    ActionExportJson => "JSON निर्यात",
    MsgRunFirst => "पहले कोई रिपोर्ट दिखाएँ।",
    MsgExported => "यहाँ लिखा गया",
    MsgNoRows => "इस अवधि में दिखाने के लिए कुछ नहीं।",
    MsgDrillHint => "पीछे का हिसाब देखने के लिए नाम पर दबाएँ।",
    FieldFind => "खोजें",
    HintFind => "खाता, वस्तु या वाउचर नंबर",
    MsgNoHits => "इस नाम से कुछ नहीं मिला",
    ActionConfigure => "कॉन्फ़िगर",
    ActionReset => "रीसेट",
    MsgConfigureHint => "F12 - इस तालिका के कॉलम चुनें और उनका क्रम बदलें।",
    MsgNoColumns => "इस स्क्रीन में बदलने के लिए कॉलम नहीं हैं",
    NavEditLog => "बदलाव बही",
    MsgEditLogHint => "पुस्तकों में हुआ हर बदलाव, नया पहले।",
    MsgNoChanges => "इस अवधि में कुछ नहीं बदला",
    ColumnWhen => "कब",
    ColumnWhat => "क्या",
    ColumnAction => "कार्रवाई",
    ColumnName => "नाम",
    ColumnDetail => "विवरण",
    LogCreated => "बनाया",
    LogAltered => "बदला",
    LogDeleted => "हटाया",
    MsgInBalance => "संतुलित",
    MsgOutOfBalance => "असंतुलित",
    RowOpening => "प्रारंभिक",
    RowClosing => "अंतिम",
    SectionAssets => "संपत्ति",
    SectionLiabilities => "देनदारी",
    HeadingDoctor => "बहीखाता जाँचें",
    FieldFolder => "फ़ोल्डर",
    FieldKeep => "कितने रखें",
    FieldAutoBackup => "शुरू होते समय बैकअप",
    ActionBackUpNow => "अभी बैकअप लें",
    ActionRestore => "चुना हुआ वापस लाएँ",
    ActionCheckNow => "अभी जाँचें",
    ActionSaveSettings => "सेटिंग्स सहेजें",
    MsgNoBackups => "अभी कोई बैकअप नहीं। ऐप शुरू होते ही एक बनता है।",
    MsgSelectBackup => "सूची से बैकअप चुनें।",
    MsgBackupDone => "बैकअप बन गया:",
    MsgRestored => "वापस आ गया। सुरक्षा प्रति:",
    MsgSettingsSaved => "सेटिंग्स सहेजी गईं।",
    MsgLanguageNotSaved => "भाषा इस सत्र के लिए बदल गई, पर बही-फ़ाइल में सहेजी नहीं जा सकी।",
    HeadingSettings => "सेटिंग्स",
    FieldAppVersion => "ऐप संस्करण",
    FieldLanguage => "भाषा",
    FieldDataFolder => "डेटा फ़ोल्डर",
    FieldBackupsFolder => "बैकअप फ़ोल्डर",
    FieldExportsFolder => "exports फ़ोल्डर",
    FieldCrashLogs => "क्रैश लॉग फ़ोल्डर",
    FieldCrashFiles => "क्रैश फ़ाइलें:",
    ActionOpenFolder => "खोलें",
    ActionTestNote => "एक टेस्ट नोट लिखें",
    MsgLanguageNote => "अंग्रेज़ी या हिंदी।",
    FieldTheme => "थीम",
    ThemeSystem => "इस कंप्यूटर जैसा",
    ThemeLight => "हल्का",
    ThemeDark => "गहरा",
    MsgThemeNote => "पूरी विंडो का रंग बदलता है। बिल जिस काग़ज़ पर छपता है, वह नहीं।",
    FieldUpdates => "अपडेट",
    FieldCheckByItself => "अपने आप जाँचे",
    ActionUpdate => "अपडेट",
    MsgUpdateChecking => "GitHub से पूछ रहे हैं...",
    MsgUpdateLatest => "यह सबसे नया संस्करण है।",
    MsgUpdateAvailable => "नया संस्करण आ गया है:",
    MsgUpdateUnreachable => "GitHub तक नहीं पहुँच सके। किताबों पर कोई असर नहीं।",
    MsgUpdateNever => "अभी जाँचा नहीं गया।",
    MsgUpdatePrivacy => "जाँच GitHub से एक फ़ाइल माँगती है, तुम्हारी किताबों की कोई बात नहीं भेजती। नया संस्करण मिलने पर उसका प्रोग्राम और उसकी सूची भी उतारी जाती है।",
    ActionUpdatePage => "पेज खोलें",
    MsgUpdateDownloading => "डाउनलोड हो रहा है",
    MsgUpdateRestarting => "नया संस्करण शुरू हो रहा है",
    MsgUpdateFailedDown => "डाउनलोड पूरा नहीं हुआ। कुछ नहीं बदला गया; दोबारा कोशिश करें।",
    MsgUpdateFailedSum => "जो फ़ाइल आई वह प्रकाशित फ़ाइल नहीं है। कुछ नहीं बदला गया।",
    MsgUpdateFailedPlace => "इस कंप्यूटर ने बुकसेल्फ को अपनी ही फ़ाइल बदलने नहीं दी। पेज से इंस्टॉल करें।",
    MsgUpdateTestBuild => "डाउनलोड होकर जाँच लिया गया। यह टेस्ट बिल्ड है, इसलिए कुछ बदला नहीं गया। फ़ाइल यहाँ है",
    MsgUpdatedTo => "अपडेट हो गया:",
    MsgCrashNote => "अगर विंडो अपने आप बंद हो जाए, तो यहाँ एक टेक्स्ट फ़ाइल बनती है। कहीं कुछ नहीं भेजा जाता।",
    MsgBackupSettingsNote => "कितने बैकअप रखें और शुरू में बैकअप लेना है या नहीं, यह बैकअप टैब पर है।",
    MsgNoCrashLogs => "अभी कोई नहीं",
    MsgNoteWritten => "नोट लिखा गया:",
    MsgFolderNotOpened => "फ़ोल्डर नहीं खुल सका:",
    HeadingShortcuts => "कीबोर्ड शॉर्टकट",
    KeysF1 => "F1",
    KeysCtrlDigits => "Ctrl+1 से Ctrl+8",
    KeysCtrlN => "Ctrl+N",
    KeysAltS => "Alt+S",
    KeysEsc => "Esc",
    ShortcutHelp => "यह सूची दिखाएँ या छिपाएँ।",
    ShortcutScreens => "डैशबोर्ड, बहीखाता, वाउचर, रिपोर्ट, बैकअप, सेटिंग्स, बैंक।",
    ShortcutNew => "नया वाउचर शुरू करें।",
    ShortcutPost => "वाउचर पोस्ट करें (एंट्री स्क्रीन)।",
    ShortcutFillScreen => "विंडो को इसी स्क्रीन पर फैला दें।",
    ShortcutClose => "यह सूची बंद करें।",
    MsgVoucherPosted => "पोस्ट हुआ",
    NavBank => "बैंक",
    HeadingBankStatement => "बैंक विवरण",
    FieldStatementFile => "स्टेटमेंट फ़ाइल:",
    ActionReadFile => "फ़ाइल पढ़ें",
    FieldWindowDays => "दिनों की छूट:",
    ActionReconcile => "मिलान करें",
    HeadingMatched => "मिले हुए",
    HeadingOnlyStatement => "केवल स्टेटमेंट में",
    HeadingOnlyBooks => "केवल बहीखाते में",
    ColumnGapDays => "दिन का अंतर",
    FieldStatementClosing => "बैंक कहता है",
    FieldBookClosing => "बहीखाता कहता है",
    MsgStatementFirst => "स्टेटमेंट फ़ाइल पढ़ें, बैंक खाता चुनें, फिर मिलान करें।",
    MsgWindowDays => "दिनों की छूट 0 से 90 के बीच पूरा नंबर हो।",
    MsgNothingOnSide => "इस तरफ़ कुछ नहीं।",
    MsgLanguageNeedsFont => "हिंदी के लिए देवनागरी फ़ॉन्ट चाहिए: BOOKSELF_FONT में कोई .ttf फ़ाइल दें, या Nirmala UI इंस्टॉल करें।",
    FieldHindiFont => "हिंदी फ़ॉन्ट",
    NavReturns => "GSTR-1 / 3B",
    HeadingReturns => "GST रिटर्न",
    FieldReturnPeriod => "रिटर्न अवधि",
    HintReturnPeriod => "2026-12 या 122026",
    ActionBuildReturn => "रिटर्न बनाएँ",
    FieldGstr1 => "GSTR-1, बिक्री",
    FieldGstr3b => "GSTR-3B, सारांश और क्रेडिट",
    RowInvoices => "चालान",
    RowTax => "कर",
    RowItc => "इनपुट क्रेडिट",
    RowNil => "शून्य दर",
    MsgNoGstin => "इस कंपनी का GSTIN नहीं है: रिटर्न बनाने से पहले उसे भरें।",
    MsgReturnBuilt => "बन गया, अवधि",
    MsgReturnNothingSent => "कहीं भेजा नहीं गया: फ़ाइलें आपकी हैं, आप अपलोड करें।",

    NavItems => "वस्तुएँ",
    HeadingItems => "वस्तु मास्टर",
    HeadingItemForm => "वस्तु संपादित करें",
    ActionNewItem => "नई वस्तु",
    ActionAddItem => "वस्तु जोड़ें",
    ActionRetire => "हटाओ",
    ActionUnretire => "वापस जोड़ो",
    ColumnItem => "वस्तु",
    ColumnUnit => "इकाई",
    ColumnHsn => "HSN",
    ColumnGstRate => "जीएसटी दर",
    ColumnOpening => "प्रारंभिक",
    ColumnIn => "आया",
    ColumnOut => "गया",
    ColumnClosing => "शेष",
    ColumnRate => "दर",
    ColumnQty => "मात्रा",
    FieldItem => "वस्तु",
    FieldItemName => "वस्तु का नाम",
    FieldUnit => "इकाई",
    FieldHsn => "HSN कोड",
    FieldOpeningQty => "प्रारंभिक मात्रा",
    FieldOpeningRate => "प्रारंभिक दर",
    HintItemName => "जैसे उड़द दाल",
    HintUnit => "pcs, kg, बोरी",
    HintHsn => "4, 6 या 8 अंक",
    HintOpeningQty => "जैसे 2.5",
    HintOpeningRate => "जैसे 120.00",
    NoItemYet => "अभी कोई वस्तु नहीं। नीचे एक जोड़ें।",
    MsgItemCreated => "वस्तु जोड़ी गई:",
    MsgItemSaved => "वस्तु सहेजी गई:",
    MsgItemRetired => "वस्तु हटाई गई:",
    MsgItemUnretired => "वस्तु फिर से चुनने योग्य:",
    MsgItemDeleted => "वस्तु मिटाई गई:",
    HeadingStock => "शेल्फ पर स्टॉक",
    RowTotalValue => "कुल स्टॉक मूल्य",
    ReportStockSummary => "स्टॉक सारांश",
    ReportItemLedger => "वस्तु बही",
    ReportOutstanding => "बकाया / आयु विश्लेषण",
    FieldAsOn => "इस तारीख को बकाया",
    MsgNoOutstanding => "इस ओर कुछ बकाया नहीं है",
    ReportBillWise => "बिलवार बकाया",
    BillLate => "देरी",
    BillOnAccount => "खाते में",
    BillAdvance => "अग्रिम",
    RowOverdue => "बकाया",
    RowDueNextWeek => "अगले सात दिन देय",
    NavShop => "मेरी दुकान",
    HeadingShop => "मेरी दुकान",
    MsgShopNote => "ये पंक्तियाँ हर बिल के ऊपर और नीचे छपती हैं।",
    FieldAddress => "पता",
    FieldPhone => "फ़ोन",
    FieldEmail => "ईमेल",
    FieldBillFooter => "बिल का पाद",
    HintAddress => "जैसे 12, जोहरी बाज़ार, जयपुर 302003",
    HintPhone => "जैसे 98290 12345",
    HintEmail => "जैसे shop@example.com",
    HintBillFooter => "जैसे बिका हुआ माल वापस नहीं लिया जाएगा।",
    ActionSaveDetails => "ये विवरण सहेजें",
    MsgDetailsSaved => "सहेज दिया: अगले बिल पर ये पंक्तियाँ छपेंगी।",
    BillTitleSale => "कर बीजक",
    BillTitlePurchase => "खरीद बिल",
    BillTitleCreditNote => "वापसी पर्ची",
    BillTitleDebitNote => "डेबिट पर्ची",
    BillTo => "बिल किसके नाम",
    BillNumber => "बिल संख्या",
    FieldCgst => "सीजीएसटी",
    FieldSgst => "एसजीएसटी",
    FieldIgst => "आईजीएसटी",
    RowInWords => "शब्दों में",
    MsgCheckBeforePrinting => "छापने से पहले देख लें",
    ActionPrintBill => "यह बिल छापें",
    BillCopyOriginal => "मूल प्रति - खरीदार के लिए",
    BillCopyDuplicate => "द्वितीय प्रति - आपूर्तिकर्ता या ट्रांसपोर्टर के लिए",
    BillCopyTriplicate => "तृतीय प्रति - आपूर्तिकर्ता के लिए",
    BillMobile => "मोबाइल नं.",
    BillEmail => "ईमेल आईडी",
    BillPoNo => "पी.ओ. नं.",
    BillPoDate => "पी.ओ. दिनांक",
    BillChallanNo => "चालान नं.",
    BillChallanDate => "चालान दिनांक",
    BillTransport => "ट्रांसपोर्ट का नाम",
    BillLrNo => "एल.आर. नं.",
    BillLrDate => "एल.आर. दिनांक",
    BillVehicle => "वाहन नं.",
    BillEway => "ई-वे बिल नं.",
    BillPaymentTerm => "भुगतान की अवधि",
    BillDue => "देय तिथि",
    BillDays => "दिन",
    BillBuyerBox => "(खरीदार) बिल किसके नाम",
    BillShipTo => "माल किसे भेजना है",
    BillPan => "पैन नं.",
    BillSr => "क्र.",
    BillGstColumn => "जीएसटी",
    BillPer => "इकाई",
    BillEoe => "त्रुटि एवं भूल के अधीन",
    BillTotalQty => "कुल मात्रा",
    BillTaxableAmount => "कर योग्य राशि",
    BillCgstAmount => "सीजीएसटी राशि",
    BillSgstAmount => "एसजीएसटी राशि",
    BillIgstAmount => "आईजीएसटी राशि",
    BillGrandTotal => "कुल योग",
    BillBankDetails => "कंपनी के बैंक विवरण",
    BillAccountNo => "खाता सं.",
    BillIfsc => "आईएफएससी कोड",
    BillBranch => "शाखा",
    BillAmountInWords => "राशि शब्दों में",
    BillNote => "टिप्पणी",
    BillTerms => "नियम एवं शर्तें",
    BillForShop => "के लिए",
    BillProprietor => "प्रोप्राइटर या अधिकृत हस्ताक्षर",
    HeadingLetterhead => "बिल के ऊपर और नीचे क्या छपे",
    FieldTagline => "टैगलाइन",
    HintTagline => "दुकान क्या बेचती है, एक पंक्ति में",
    FieldShopPan => "पैन",
    FieldBankName => "बैंक",
    FieldBankAccount => "खाता संख्या",
    FieldBankIfsc => "आईएफएससी",
    FieldBankBranch => "शाखा",
    FieldTerms => "नियम और शर्तें, एक पंक्ति में एक",
    HintTerms => "बिका हुआ माल वापस नहीं लिया जाएगा।",
    MsgLetterheadSaved => "लेटरहेड सहेजा गया",
    HeadingPartyPaper => "इस पार्टी के बारे में क्या छपे",
    FieldPartyAddress => "पता",
    HintPartyAddress => "पंक्ति दर पंक्ति, जैसे बिल पर छपना चाहिए",
    FieldShipTo => "माल कहाँ भेजें",
    HintShipTo => "अगर माल ऊपर के पते पर जाता है तो खाली छोड़ें",
    FieldPartyPan => "पैन",
    HintPan => "पाँच अक्षर, चार अंक और एक अक्षर",
    HintBankName => "जिस बैंक में पैसा आता है",
    HintBankAccount => "खाता संख्या, जैसे चेक पर छपी है",
    HintBankIfsc => "ग्यारह अक्षर, जैसे HDFC0001234",
    HintBankBranch => "शाखा, जैसे बैंक लिखता है",
    MsgPartyPaperSaved => "इस पार्टी के लिए सहेजा गया",
    HeadingBillDetails => "कागज़ के ऊपर वाला खंड",
    MsgBillDetailsNote => "पीओ, चालान, ट्रांसपोर्टर, एलआर, ई-वे और उधार के दिन। इनसे कोई रुपया नहीं हिलता, ये सिर्फ़ छपते हैं।",
    FieldCreditDays => "उधार के दिन",
    HintCreditDays => "नकद के लिए खाली छोड़ें",
    ActionSaveBillDetails => "बिल का विवरण सहेजें",
    MsgBillDetailsSaved => "बिल का विवरण सहेजा गया",
    FieldCopy => "कौन सी प्रति",
    ActionPrintThermal => "58 मिमी रोल",
    ActionMakeBill => "बिल बनाएं",
    ActionMakeChallan => "चालान बनाएं",
    MsgChallanBilled => "चालान बिल हो गया",
    PaperA4 => "A4",
    PaperRoll => "58 मिमी",
    PaperText => "टेक्स्ट",
    PaperSalesOrder => "बिक्री आर्डर",
    PaperPurchaseOrder => "खरीद आर्डर",
    PaperChallan => "डिलीवरी चालान",
    PaperTo => "प्रति",
    PaperGoodsValue => "माल का मूल्य",
    PaperNotABill => "यह बिल नहीं है: इस कागज़ पर कोई कर नहीं लगा।",
    PaperCancelled => "रद्द",
    PaperPrint => "यह कागज़ छापें",
    MsgPaperWritten => "कागज़ यहाँ लिखा गया",
    MsgLinesFromDocument => "लाइनें यहाँ से ली",
    ActionSaveText => "टेक्स्ट कॉपी",
    MsgThermalWritten => "58 मिमी शीट यहाँ लिखी",
    MsgTextWritten => "टेक्स्ट कॉपी यहाँ लिखी",
    ActionPrintSelected => "बिल छापें",
    MsgBillWritten => "बिल यहाँ लिखा गया",
    MsgBillRefused => "कुछ नहीं छपा:",
    HeadingItemLines => "वस्तु पंक्तियाँ",
    ActionAddLine => "पंक्ति जोड़ें",
    ActionRemoveLine => "हटाएँ",
    RowLinesTotal => "पंक्तियों का कुल",
    MsgNoLines => "कोई वस्तु पंक्ति नहीं: यह बिल एकमुश्त राशि के रूप में दर्ज होगा।",
    MsgTaxableFromLines => "कर योग्य मूल्य पंक्तियों का कुल है",
    MsgLineItemRequired => "पंक्ति जोड़ने से पहले वस्तु चुनें।",
    MsgLineAlreadyThere => "यह वस्तु पहले से इस बिल पर है। मात्राएँ एक ही पंक्ति में जोड़ें।",
    HintLineQty => "जैसे 2.5",
    HintLineRate => "प्रति इकाई",
    NavRecurring => "आवर्ती",
    HeadingRecurring => "वाउचर जो बार-बार आते हैं",
    HeadingRecurringForm => "नया टेम्पलेट",
    ActionPostDue => "जो देय है वह दर्ज करें",
    ActionPause => "रोकें",
    ActionResume => "फिर शुरू करें",
    FieldRecurringLabel => "नाम",
    FieldEveryDays => "हर (दिन)",
    FieldNextDue => "अगली तारीख़",
    HintRecurringLabel => "दुकान का किराया",
    MsgNothingDue => "आज कुछ देय नहीं है",
    MsgNoRecurring => "अभी कोई टेम्पलेट नहीं। नीचे से जोड़ें: किराया, दूध का बिल, हर महीने का चेक।",
    MsgRecurringDeleted => "टेम्पलेट हट गया। इससे बने वाउचर बही में बने रहते हैं।",
    NavChart => "खाता-शीर्षक चार्ट",
    FieldChartAsOn => "इस तारीख़ तक",
    MsgChartHint => "बही के सारे समूह, और उनके नीचे दर्ज खाते। किसी खाते पर दबाएँ तो उसका विवरण खुलता है।",
    MsgChartEmpty => "अभी कोई समूह नहीं: हर कंपनी मानक चार्ट के साथ बनती है, तो यह ऐसी बही है जिसके मास्टर खो गए।",
    NavExchange => "आयात / निर्यात",
    HeadingExchangeExport => "बही से बाहर",
    HeadingExchangeImport => "बही में",
    ActionCheckFile => "फ़ाइल जाँचें",
    MsgExchangeHint => "मास्टर में चार्ट, खाते और वस्तुएँ होती हैं; वाउचर में लेन-देन। दोनों निर्यात फ़ोल्डर में JSON फ़ाइलें हैं, और कोई भी अपने आप इस मशीन से बाहर नहीं जाती।",
    MsgCheckFirst => "पहले फ़ाइल जाँचें: जो यहाँ पढ़कर दिखेगा, वही आयात होगा।",
    NavClarify => "जाँच",
    MsgClarifyHint => "वाउचर चुनिए और कागज़ देख लेने पर निशान लगाइए। निशान कोई आँकड़ा नहीं बदलता: वह बताता है कि किसने क्या जाँचा, और चेक क्लियर होने की तारीख भी।",
    FieldClearedOn => "क्लियर तारीख",
    FieldNote => "टिप्पणी",
    ActionMarkClarified => "जाँचा हुआ अंकित करें",
    ActionUnmark => "निशान हटाएँ",
    FilterAll => "सभी",
    FilterMarked => "जाँचे हुए",
    FilterUnmarked => "अभी बाकी",
    ColumnLookedAt => "जाँचा",
    MsgNotLookedAt => "अभी नहीं",
    MsgNoMark => "उस वाउचर पर कोई निशान नहीं था।",
    MsgExceptionsHint => "डॉक्टर बही पढ़ता है और जो नहीं मिलता वह गिनकर दिखाता है। किसी पंक्ति पर दबाने से वह दिन या खाता खुल जाता है जिसकी बात है।",
    MsgNoExceptions => "कुछ नहीं मिला: सारी जाँच पास।",
    HeadingChecks => "जाँचें",
    MsgCheckOk => "ठीक",
    MsgCheckFailed => "फेल",
    FaultReference => "टूटा हुआ संदर्भ",
    FaultOrphanEntry => "बिना सिरे वाली एंट्री",
    FaultUnbalanced => "असंतुलित वाउचर",
    FaultStub => "बहुत कम पंक्तियों वाला वाउचर",
    FaultDuplicate => "एक ही नंबर के वाउचर",
    FaultTrialBalance => "ट्रायल बैलेंस",
    NavEntry => "नया वाउचर",
    KeysCtrlK => "Ctrl+K",
    ShortcutGoTo => "किसी भी स्क्रीन पर जाएँ",
    KeysTab => "Tab / Shift+Tab",
    KeysF11 => "F11",
    KeysCtrlPlus => "Ctrl +",
    KeysCtrlMinus => "Ctrl -",
    KeysCtrlZero => "Ctrl 0",
    ShortcutZoomIn => "बड़े अक्षर",
    ShortcutZoomOut => "छोटे अक्षर",
    ShortcutZoomReset => "अक्षर सामान्य आकार में",
    KeysF12 => "F12",
    ShortcutTab => "फ़ील्ड के बीच चलें",
    ReportStatistics => "आँकड़े",
    StatMasters => "मास्टर",
    StatBusiest => "सबसे व्यस्त दिन",
    ColumnCount => "संख्या",
    HeadingGoTo => "कहाँ जाएँ",
    HintGoTo => "स्क्रीन का नाम लिखिए",
    MsgGoToNothing => "इस नाम की कोई स्क्रीन नहीं।",
    LoginHeading => "कौन पोस्ट कर रहा है?",
    LoginFirstOwner => "मालिक जोड़िए",
    LoginPin => "पिन",
    LoginConfirm => "पिन दोबारा",
    LoginSignIn => "साइन इन",
    MsgSignedIn => "साइन इन:",
    MsgPinMismatch => "दोनों पिन एक नहीं हैं।",
    MsgNotAllowed => "यह सिर्फ़ मालिक कर सकता है।",
    MsgPersonAdded => "जोड़ दिया",
    ActionSwitchUser => "उपयोगकर्ता बदलें",
    MsgSignOutNotSaved => "यहाँ साइन आउट हो गया, पर बही-फ़ाइल में पिछला नाम अभी भी दर्ज है।",
    ActionPeople => "लोग",
    RoleOwner => "मालिक",
    RoleAccountant => "मुनीम",
    RoleOperator => "ऑपरेटर",
    ColumnWho => "किसने",
    ReportRegisterSale => "बिक्री रजिस्टर",
    ReportRegisterSaleByParty => "बिक्री रजिस्टर — पक्ष के हिसाब से",
    ReportRegisterPurchaseByParty => "खरीद रजिस्टर — पक्ष के हिसाब से",
    ReportRegisterPurchase => "खरीद रजिस्टर",
    ReportRegisterPayment => "भुगतान रजिस्टर",
    ReportRegisterReceipt => "प्राप्ति रजिस्टर",
    ReportRegisterContra => "कॉन्ट्रा रजिस्टर",
    ReportRegisterJournal => "जर्नल रजिस्टर",
    ReportRegisterCreditNote => "क्रेडिट नोट रजिस्टर",
    ReportRegisterDebitNote => "डेबिट नोट रजिस्टर",
    ColumnParticulars => "विवरण",
    ReportGroupVouchers => "समूह वाउचर",
    HintGroupName => "Sundry Debtors",
    HeadingUpdate => "बुकसेल्फ अपडेट",
    MsgUpdateWhatsNew => "नया क्या है",
    MsgUpdateReady => "नया संस्करण उतर गया और जाँच लिया गया। बुकसेल्फ थोड़ी देर में अपने आप restart होगा।",
    ActionUpdateRestart => "अभी restart करें",
    ActionUpdateLater => "बाद में",
    MsgUpdateKeepWork => "बिल खुला है तो बाद में दबाएँ: अगली बार बुकसेल्फ खुलते ही यह लग जाएगा।",
    ActionUpdateRetry => "फिर कोशिश करें",
    FieldPaper => "कागज़",
    PaperA5 => "A5 (आधा पन्ना)",
    ActionPrintAllBills => "स्क्रीन के सारे बिल छापें",
    MsgPrintAllNote => "एक फ़ाइल, हर बिल एक पन्ने पर",
    MsgPrintAllWritten => "सारे बिल यहाँ लिखे गए",
    NavStockJournal => "स्टॉक जर्नल",
    MsgStockJournalHint => "खराब हुआ, मिला, दुकान के काम में लिया",
    FieldJournalQty => "मात्रा (+ अंदर, - बाहर)",
    HintJournalQty => "जैसे -2.5",
    MsgStockJournalSign => "2.5 से माल अंदर, -2.5 से माल बाहर। भाव शेल्फ का औसत ही रहेगा।",
    MsgStockJournalNote => "स्टॉक जर्नल में माल हिलता है, पैसा नहीं: कोई बही नहीं बनती, इसलिए यह GST रिटर्न, trial balance या profit & loss में कभी नहीं आता।",
}

impl Lang {
    /// How long the popup has left, in the language's own word order.
    ///
    /// A sentence with a number in it is a method and not a table entry: Hindi puts the number
    /// and the "mein" in a different order from English, and neither reads right in the other's
    /// shape.
    pub fn restarting_in(self, seconds: u64) -> String {
        match self {
            Lang::En => format!("Restarting in {seconds} s"),
            Lang::Hi => format!("{seconds} सेकंड में restart"),
        }
    }

    /// The text for `key` in this language.
    pub fn t(self, key: Key) -> &'static str {
        match self {
            Lang::En => english_text(key),
            Lang::Hi => hindi_text(key),
        }
    }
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
    "stock_summary",
    "item_ledger",
    "outstanding",
    "bill_wise",
    "statistics",
    // The eight registers (m77).
    "sale_register",
    "purchase_register",
    "payment_register",
    "receipt_register",
    "contra_register",
    "journal_register",
    "credit_note_register",
    "debit_note_register",
    // One group's vouchers (m80).
    "group_vouchers",
];

impl Lang {
    /// "Masters imported: 1 new, 12 already here".
    ///
    /// A sentence with numbers in it lives here rather than in the table: the words and
    /// the order of the numbers are the language's business, and a `{}` in a table entry
    /// would force every future language to keep English's word order.
    /// "Masters imported: 12 new, 3 already here, 5 items new."
    ///
    /// The items are counted apart from the ledgers on purpose: a shop that imported its
    /// chart and its stock in one press should be able to see that both arrived.
    pub fn masters_imported(
        self,
        added: usize,
        unchanged: usize,
        items_added: usize,
        items_unchanged: usize,
    ) -> String {
        match self {
            Lang::En => format!(
                "Masters imported: {added} ledgers new, {unchanged} already here; \
                 {items_added} items new, {items_unchanged} already here"
            ),
            Lang::Hi => format!(
                "मास्टर आयात हुए: {added} खाते नए, {unchanged} पहले से मौजूद; \
                 {items_added} वस्तुएँ नई, {items_unchanged} पहले से मौजूद"
            ),
        }
    }

    /// "2 due today" -- the count beside the Post button.
    pub fn recurring_due(self, due: usize) -> String {
        match self {
            Lang::En => format!("{due} due today"),
            Lang::Hi => format!("आज {due} देय"),
        }
    }

    /// "Posted 2 vouchers, nothing refused" -- what the button did, refusals and all.
    pub fn recurring_posted(self, posted: usize, refused: usize) -> String {
        if refused == 0 {
            return match self {
                Lang::En => format!("Posted {posted} voucher(s), nothing refused"),
                Lang::Hi => format!("{posted} वाउचर दर्ज हुए, कुछ भी नामंज़ूर नहीं"),
            };
        }
        match self {
            Lang::En => format!("Posted {posted}; {refused} refused, and they keep their date"),
            Lang::Hi => format!("{posted} दर्ज हुए; {refused} नामंज़ूर, उनकी तारीख़ वही रहती है"),
        }
    }

    /// "{label} is paused; its date and history stay" -- what the pause button did.
    pub fn recurring_paused(self, label: &str, active: bool) -> String {
        match (self, active) {
            (Lang::En, true) => format!("{label} will post again"),
            (Lang::En, false) => format!("{label} is paused; its date and history stay"),
            (Lang::Hi, true) => format!("{label} फिर से दर्ज होगा"),
            (Lang::Hi, false) => format!("{label} रुका हुआ है; तारीख़ और इतिहास वही रहते हैं"),
        }
    }

    /// "Template added: Shop rent".
    pub fn recurring_created(self, label: &str) -> String {
        match self {
            Lang::En => format!("Template added: {label}"),
            Lang::Hi => format!("टेम्पलेट जुड़ा: {label}"),
        }
    }

    /// "Vouchers imported: 12 posted, 1 cancelled; 2 documents left behind."
    ///
    /// The documents are named out loud rather than hidden: they hold no money, but a shop
    /// that expected its challans to arrive should hear that they did not.
    pub fn vouchers_imported(
        self,
        posted: usize,
        cancelled: usize,
        documents_left: usize,
    ) -> String {
        let mut text = match self {
            Lang::En => format!("Vouchers imported: {posted} posted, {cancelled} cancelled"),
            Lang::Hi => format!("वाउचर आयात हुए: {posted} दर्ज, {cancelled} रद्द"),
        };
        if documents_left > 0 {
            text.push_str(&match self {
                Lang::En => format!("; {documents_left} documents left behind (paper in flight)"),
                Lang::Hi => format!("; {documents_left} दस्तावेज़ यहीं रह गए (कागज़, पैसा नहीं)"),
            });
        }
        text
    }

    /// "2 of 7 checks failed", or "All 7 checks passed".
    ///
    /// One line above the list, the same sentence the engine's own summary says, in the
    /// shop's language.
    pub fn doctor_summary(self, failed: usize, total: usize) -> String {
        match self {
            Lang::En => {
                if failed == 0 {
                    format!("All {total} checks passed")
                } else {
                    format!("{failed} of {total} checks failed")
                }
            }
            Lang::Hi => {
                if failed == 0 {
                    format!("सभी {total} जाँच पास")
                } else {
                    format!("{total} में से {failed} जाँच फेल")
                }
            }
        }
    }

    /// "3 vouchers; 1 cancelled and out of the total".
    pub fn register_line(self, lines: usize, cancelled: usize) -> String {
        match self {
            Lang::En => {
                if cancelled == 0 {
                    format!("{lines} voucher(s), all of them in the total")
                } else {
                    format!("{lines} voucher(s); {cancelled} cancelled and out of the total")
                }
            }
            Lang::Hi => {
                if cancelled == 0 {
                    format!("{lines} वाउचर, सब जोड़ में")
                } else {
                    format!("{lines} वाउचर; {cancelled} रद्द और जोड़ से बाहर")
                }
            }
        }
    }

    /// The role a person holds, in the shop's own language.
    pub fn role(self, role: Role) -> &'static str {
        match role {
            Role::Owner => self.t(Key::RoleOwner),
            Role::Accountant => self.t(Key::RoleAccountant),
            Role::Operator => self.t(Key::RoleOperator),
        }
    }

    /// "12 ledgers, 24 groups, 7 items (1 retired)": what the shop's masters are.
    pub fn stat_masters(
        self,
        ledgers: usize,
        groups: usize,
        items: usize,
        retired: usize,
    ) -> String {
        let body = match self {
            Lang::En => format!("{ledgers} ledgers, {groups} groups, {items} items"),
            Lang::Hi => format!("{ledgers} खाते, {groups} समूह, {items} वस्तुएँ"),
        };
        if retired == 0 {
            body
        } else {
            match self {
                Lang::En => format!("{body} ({retired} retired)"),
                Lang::Hi => format!("{body} ({retired} हटाई गईं)"),
            }
        }
    }

    /// "14 ledger lines on 4 days": how much was written, and over how long.
    pub fn stat_work(self, lines: usize, days: usize) -> String {
        match self {
            Lang::En => format!("{lines} ledger lines on {days} days"),
            Lang::Hi => format!("{days} दिनों में {lines} खाता पंक्तियाँ"),
        }
    }

    /// "2 vouchers, 1,180.00" beside a pressed busiest day.
    pub fn stat_busiest(self, vouchers: usize, amount: &str) -> String {
        match self {
            Lang::En => format!("{vouchers} vouchers, {amount}"),
            Lang::Hi => format!("{vouchers} वाउचर, {amount}"),
        }
    }

    /// "First voucher 2026-04-01, last 2026-12-15": the span the window actually held.
    pub fn stat_span(self, first: &str, last: &str) -> String {
        let first = if first.trim().is_empty() {
            "..."
        } else {
            first
        };
        let last = if last.trim().is_empty() { "..." } else { last };
        match self {
            Lang::En => format!("First voucher {first}, last {last}"),
            Lang::Hi => format!("पहला वाउचर {first}, आखिरी {last}"),
        }
    }

    /// The window a register was read over, as it goes above the table.
    pub fn register_window(self, from: &str, to: &str) -> String {
        let from = if from.trim().is_empty() { "..." } else { from };
        let to = if to.trim().is_empty() { "..." } else { to };
        match self {
            Lang::En => format!("{from} to {to}"),
            Lang::Hi => format!("{from} से {to} तक"),
        }
    }

    /// "3 ledger(s) under 6 group(s)".
    ///
    /// A group's vouchers are read off a branch of the chart and not off one account, so the
    /// line says how big the branch is: a shopkeeper who asked about Current Assets and got six
    /// lines wants to know that the cash box, the bank and every debtor are in them.
    pub fn group_scope(self, ledgers: usize, groups: usize) -> String {
        match self {
            Lang::En => format!("{ledgers} ledger(s) under {groups} group(s)"),
            Lang::Hi => format!("{groups} समूह के तहत {ledgers} खाते"),
        }
    }

    /// "38 of 52 vouchers looked at; 14 still to check."
    ///
    /// The working list in one line, above the table: a shop that wants to know how much paper
    /// is left reads this and nothing else.
    pub fn clarified_line(self, marked: usize, unmarked: usize) -> String {
        let total = marked + unmarked;
        match self {
            Lang::En => {
                format!("{marked} of {total} vouchers looked at; {unmarked} still to check")
            }
            Lang::Hi => format!("{total} में से {marked} वाउचर जाँचे; {unmarked} अभी बाकी"),
        }
    }

    /// What the mark column says for a voucher somebody has looked at.
    ///
    /// The clearing day is named only when the mark carries one: a cash voucher has no day,
    /// and "looked at, cleared " with nothing after it would be worse than not saying it.
    pub fn looked_at(self, cleared_on: &str) -> String {
        match self {
            Lang::En => {
                if cleared_on.is_empty() {
                    "looked at".to_string()
                } else {
                    format!("looked at, cleared {cleared_on}")
                }
            }
            Lang::Hi => {
                if cleared_on.is_empty() {
                    "जाँचा हुआ".to_string()
                } else {
                    format!("जाँचा, {cleared_on} को क्लियर")
                }
            }
        }
    }

    /// "Voucher 12 is marked as looked at."
    pub fn marked_clarified(self, number: &str) -> String {
        match self {
            Lang::En => format!("Voucher {number} is marked as looked at."),
            Lang::Hi => format!("वाउचर {number} जाँचा हुआ अंकित हो गया।"),
        }
    }

    /// "The mark on voucher 12 was taken off."
    pub fn mark_taken_off(self, number: &str) -> String {
        match self {
            Lang::En => format!("The mark on voucher {number} was taken off."),
            Lang::Hi => format!("वाउचर {number} का निशान हटा दिया।"),
        }
    }

    /// "Masters in the file: 21 groups, 34 ledgers, 12 items."
    ///
    /// One line, because a shopkeeper reads it once before pressing a button: the three
    /// counts are the whole of a masters file that matters here.
    pub fn exchange_masters_line(self, groups: usize, ledgers: usize, items: usize) -> String {
        match self {
            Lang::En => {
                format!("Masters in the file: {groups} groups, {ledgers} ledgers, {items} items")
            }
            Lang::Hi => format!("फ़ाइल में मास्टर: {groups} समूह, {ledgers} खाते, {items} वस्तुएँ"),
        }
    }

    /// "Vouchers in the file: 120 to arrive, 3 cancelled, 2 documents left behind."
    ///
    /// The paper is named out loud: a shop that expects its challans to arrive should hear
    /// that they will not, before it presses the button rather than after.
    pub fn exchange_vouchers_line(self, live: usize, cancelled: usize, documents: usize) -> String {
        match self {
            Lang::En => format!(
                "Vouchers in the file: {live} to arrive, {cancelled} cancelled, \
                 {documents} documents left behind"
            ),
            Lang::Hi => format!(
                "फ़ाइल में वाउचर: {live} आएँगे, {cancelled} रद्द, \
                 {documents} दस्तावेज़ यहीं रह जाएँगे"
            ),
        }
    }

    /// "Statement read: 3 lines, 5,000.00 in, 1,259.00 out."
    ///
    /// The amounts arrive already formatted: the table stays a table, and the money
    /// formatting stays in `money.rs` where every other figure comes from.
    pub fn statement_read(self, lines: usize, money_in: &str, money_out: &str) -> String {
        match self {
            Lang::En => format!("Statement read: {lines} lines, {money_in} in, {money_out} out."),
            Lang::Hi => format!("स्टेटमेंट पढ़ा गया: {lines} पंक्तियाँ, {money_in} मिले, {money_out} गए।"),
        }
    }

    /// "3 matched, 1 only in the statement, 0 only in the books."
    pub fn reconciled(self, matched: usize, only_statement: usize, only_books: usize) -> String {
        match self {
            Lang::En => format!(
                "{matched} matched, {only_statement} only in the statement, {only_books} only in the books."
            ),
            Lang::Hi => format!(
                "{matched} मिले, {only_statement} केवल स्टेटमेंट में, {only_books} केवल बहीखाते में।"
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
            Lang::Hi if difference.is_empty() => {
                "फ़ाइल में अंतिम शेष नहीं है, इसलिए दोनों तरफ़ की तुलना नहीं हो सकती।".to_string()
            }
            Lang::Hi => format!("स्टेटमेंट का अंतिम शेष घटा बहीखाते का: {difference}।"),
        }
    }

    /// "2 items are short", or nothing at all when the shelf is fine.
    pub fn short_items(self, count: usize) -> String {
        match self {
            Lang::En if count == 1 => "1 item is short of stock.".to_string(),
            Lang::En => format!("{count} items are short of stock."),
            Lang::Hi => format!("{count} वस्तुओं का स्टॉक शून्य से नीचे है।"),
        }
    }

    /// Label for a report kind, e.g. `"gst_summary"` -> `"GST summary"`.
    ///
    /// An unknown kind falls back to [`Key::ReportUnknown`] rather than showing a
    /// machine identifier on screen.
    /// The name of a month, 1 to 12, for the calendar's heading and its grid.
    pub fn month_name(self, month: u32) -> &'static str {
        self.t(match month {
            1 => Key::MonthJan,
            2 => Key::MonthFeb,
            3 => Key::MonthMar,
            4 => Key::MonthApr,
            5 => Key::MonthMay,
            6 => Key::MonthJun,
            7 => Key::MonthJul,
            8 => Key::MonthAug,
            9 => Key::MonthSep,
            10 => Key::MonthOct,
            11 => Key::MonthNov,
            _ => Key::MonthDec,
        })
    }

    /// The heading over a month's grid: "April 2026".
    ///
    /// A sentence with a number in it, so it is a method and not a table entry: the word order
    /// belongs to the language, not to the window that draws it.
    pub fn month_and_year(self, month: u32, year: i64) -> String {
        format!("{} {year}", self.month_name(month))
    }

    /// A weekday's initial over the grid, 0 being Monday. The week starts on Monday, which is
    /// how a shop in India reads a calendar.
    pub fn weekday_short(self, day: u32) -> &'static str {
        self.t(match day {
            0 => Key::WeekMon,
            1 => Key::WeekTue,
            2 => Key::WeekWed,
            3 => Key::WeekThu,
            4 => Key::WeekFri,
            5 => Key::WeekSat,
            _ => Key::WeekSun,
        })
    }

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
            "stock_summary" => self.t(Key::ReportStockSummary),
            "item_ledger" => self.t(Key::ReportItemLedger),
            "outstanding" => self.t(Key::ReportOutstanding),
            "bill_wise" => self.t(Key::ReportBillWise),
            "statistics" => self.t(Key::ReportStatistics),
            "group_vouchers" => self.t(Key::ReportGroupVouchers),
            "sale_register" => self.t(Key::ReportRegisterSale),
            "sale_register_by_party" => self.t(Key::ReportRegisterSaleByParty),
            "purchase_register_by_party" => self.t(Key::ReportRegisterPurchaseByParty),
            "purchase_register" => self.t(Key::ReportRegisterPurchase),
            "payment_register" => self.t(Key::ReportRegisterPayment),
            "receipt_register" => self.t(Key::ReportRegisterReceipt),
            "contra_register" => self.t(Key::ReportRegisterContra),
            "journal_register" => self.t(Key::ReportRegisterJournal),
            "credit_note_register" => self.t(Key::ReportRegisterCreditNote),
            "debit_note_register" => self.t(Key::ReportRegisterDebitNote),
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
