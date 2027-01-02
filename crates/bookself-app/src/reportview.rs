//! The reports screen: pick a report, read it, write it to a file.
//!
//! Every figure comes from `export::build` — the same call the terminal preview and the
//! CSV use — and each section shows its amount the way the CSV writes it, so a number
//! read on screen and the same number in the file cannot disagree. Exporting writes the
//! bytes `Report::to_csv` / `Report::to_json` produced: the engine owns the format, the
//! window only owns the folder.
//!
//! No figure on this screen is a dead end. A ledger opens its own account, an item opens its
//! ledger, a movement opens the day it was entered on -- the rule that decides that is
//! [`crate::drill`], and the trail underneath the toolbar is the way back.
//!
//! The box at the top is **SmartFind**: one search over the ledgers, the items and the voucher
//! numbers, because everything a shopkeeper might type here is the name of a report he wants.
//!
//! **F12** opens the column chooser: the three tables with optional columns (trial balance, day
//! book, stock summary) draw whatever [`crate::columns::ColumnSet`] says, in its order, and the
//! choice is kept with the books.

use crate::calendar;
use crate::columns::{ColumnSet, Screen};
use crate::drill::{self, Place, Target, Trail};
use crate::i18n::{Key, Lang};
use crate::vouchers::type_label;
use bookself_core::export::{self, Report, ReportKind, ReportRequest};
use bookself_core::gst_recon::GstReconciliation;
use bookself_core::interest::{self, Interest};
use bookself_core::models::{Company, LedgerBalance};
use bookself_core::reports::{
    ActualVsBilled, BalanceSheet, CashFlow, FundsFlow, GroupVouchers, GstSummary, ItemLedger,
    ItemProfitability, LedgerStatement, MovementAnalysis, Outstanding, PartyRegister,
    PeriodColumns, PeriodRow, ProfitAndLoss, RatioUnit, Ratios, Register, RegisterRow, Statistics,
    StockAgeing, StockJournalRegister, StockSummary, TrialBalance,
};
use bookself_core::search::{self, Hit, HitKind};
use bookself_core::{appdirs, dates, items, ledger, money};
use eframe::egui;
use rusqlite::Connection;

/// How many SmartFind hits the box shows: enough to choose from, few enough to read.
const FIND_LIMIT: usize = 12;

pub struct ReportView {
    /// Where the screen stands: the report, the window, and the one thing it is about.
    place: Place,
    /// What was typed into SmartFind, and what it found.
    find: String,
    hits: Vec<Hit>,
    /// One column choice per configurable table, in [`Screen::ALL`] order.
    columns: Vec<ColumnSet>,
    /// Whether the F12 column chooser is open.
    configure: bool,
    /// How it got here, newest last -- what Back walks.
    trail: Trail,
    /// Only offer cash and bank ledgers: that is the Cash / Bank Book.
    cash_only: bool,
    report: Option<Report>,
    /// The last thing that happened: a written file, or the engine's complaint.
    outcome: Option<String>,
    /// The interest sheet waiting for its second press: the as-on day of the sheet the button
    /// was pressed on. `Some` only while the question is on the screen, so a stray click on a
    /// report can never put a charge on a party's account.
    interest_ask: Option<String>,
    /// The portal file for the reconciliation: the path as typed, and the text read
    /// from it. Kept until another file replaces it, like the bank screen keeps its
    /// statement.
    portal_path: String,
    portal_text: Option<String>,
    loaded_for: Option<i64>,
    dirty: bool,
}

impl ReportView {
    pub fn new() -> Self {
        Self {
            place: Place::new(ReportKind::TrialBalance),
            find: String::new(),
            hits: Vec::new(),
            columns: Screen::ALL
                .iter()
                .map(|screen| ColumnSet::new(*screen))
                .collect(),
            configure: false,
            trail: Trail::default(),
            cash_only: false,
            report: None,
            outcome: None,
            interest_ask: None,
            portal_path: String::new(),
            portal_text: None,
            loaded_for: None,
            dirty: true,
        }
    }

    /// Draw the screen. Reports only read, so there is nothing for the caller to reload.
    pub fn ui(&mut self, ui: &mut egui::Ui, conn: &Connection, company: &Company, lang: Lang) {
        if self.loaded_for != Some(company.id) {
            self.loaded_for = Some(company.id);
            self.place = Place::new(self.place.kind);
            self.find.clear();
            self.hits.clear();
            self.columns = Screen::ALL
                .iter()
                .map(|screen| ColumnSet::load(conn, *screen))
                .collect();
            self.configure = false;
            self.trail.clear();
            self.report = None;
            self.outcome = None;
            self.portal_path.clear();
            self.portal_text = None;
            self.dirty = true;
        }
        // A blank range means "the year so far", which is what someone opening the
        // reports tab almost always wants: the financial year start to today.
        if self.place.from.trim().is_empty() {
            self.place.from = company.fiscal_year_start.clone();
        }
        if self.place.to.trim().is_empty() {
            self.place.to = dates::today();
        }

        let mut run = false;
        let mut export_csv = false;
        let mut export_json = false;
        let mut configure_clicked = false;

        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::NavReports));
            ui.separator();
            let mut chosen = self.place.kind;
            egui::ComboBox::from_id_salt("report-picker")
                .selected_text(lang.report(self.place.kind.name()))
                .show_ui(ui, |ui| {
                    for kind in ReportKind::ALL {
                        ui.selectable_value(&mut chosen, kind, lang.report(kind.name()));
                    }
                });
            if chosen != self.place.kind {
                self.place.kind = chosen;
                self.dirty = true;
            }
            ui.separator();
            ui.label(lang.t(Key::FieldDateFrom));
            if calendar::date_field(
                ui,
                "report-from",
                lang,
                &mut self.place.from,
                "2026-04-01",
                100.0,
            )
            .changed()
            {
                self.dirty = true;
            }
            ui.label(lang.t(Key::FieldDateTo));
            if calendar::date_field(
                ui,
                "report-to",
                lang,
                &mut self.place.to,
                "2027-03-31",
                100.0,
            )
            .changed()
            {
                self.dirty = true;
            }
            if ui.button(lang.t(Key::ActionRun)).clicked() {
                run = true;
            }
            ui.separator();
            if ui.button(lang.t(Key::ActionConfigure)).clicked() {
                configure_clicked = true;
            }
        });

        // F12 is the key Tally taught a whole country to press, so it opens the same thing a
        // button does: the columns of the table in front of you.
        if ui.input(|i| i.key_pressed(egui::Key::F12)) {
            configure_clicked = true;
        }
        if configure_clicked {
            self.configure = !self.configure;
        }
        if self.configure {
            self.column_chooser(ui, conn, lang);
        }

        // SmartFind: the same box for a ledger, an item and a voucher number, because the
        // shopkeeper remembers a word and not which screen the word lives on.
        let mut search_now = false;
        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldFind));
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.find)
                        .hint_text(lang.t(Key::HintFind))
                        .desired_width(280.0),
                )
                .changed()
            {
                search_now = true;
            }
            if !self.find.is_empty() && ui.button(lang.t(Key::ActionClear)).clicked() {
                self.find.clear();
                self.hits.clear();
            }
        });
        if search_now {
            self.hits = search::find(conn, company.id, &self.find, FIND_LIMIT).unwrap_or_default();
        }
        let mut found: Option<Target> = None;
        if !self.find.trim().is_empty() {
            if self.hits.is_empty() {
                ui.weak(lang.t(Key::MsgNoHits));
            } else {
                ui.horizontal_wrapped(|ui| {
                    for hit in &self.hits {
                        let text = format!("{} · {}", hit_kind_label(hit.kind, lang), hit.label);
                        if ui.link(text).on_hover_text(hit.detail.as_str()).clicked() {
                            found = drill::target_for(hit);
                        }
                    }
                });
            }
        }
        if let Some(target) = found {
            self.drill(target);
            self.rebuild(conn, company);
        }

        if self.place.kind == ReportKind::LedgerStatement {
            let choices = self.ledger_choices(conn, company);
            ui.horizontal(|ui| {
                ui.label(lang.t(Key::FieldLedger));
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.place.ledger)
                            .hint_text(lang.t(Key::HintLedgerName))
                            .desired_width(240.0),
                    )
                    .changed()
                {
                    self.dirty = true;
                }
                egui::ComboBox::from_id_salt("report-ledger")
                    .selected_text(lang.t(Key::ActionChoose))
                    .show_ui(ui, |ui| {
                        for name in &choices {
                            if ui
                                .selectable_value(
                                    &mut self.place.ledger,
                                    name.clone(),
                                    name.as_str(),
                                )
                                .clicked()
                            {
                                self.dirty = true;
                            }
                        }
                    });
                if ui
                    .checkbox(&mut self.cash_only, lang.t(Key::FieldCashBank))
                    .changed()
                {
                    self.dirty = true;
                }
            });
        }

        if self.place.kind == ReportKind::ItemLedger {
            let choices = self.item_choices(conn, company);
            ui.horizontal(|ui| {
                ui.label(lang.t(Key::FieldItem));
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.place.item)
                            .hint_text(lang.t(Key::HintItemName))
                            .desired_width(240.0),
                    )
                    .changed()
                {
                    self.dirty = true;
                }
                egui::ComboBox::from_id_salt("report-item")
                    .selected_text(lang.t(Key::ActionChoose))
                    .show_ui(ui, |ui| {
                        for name in &choices {
                            if ui
                                .selectable_value(&mut self.place.item, name.clone(), name.as_str())
                                .clicked()
                            {
                                self.dirty = true;
                            }
                        }
                    });
            });
        }

        if self.place.kind == ReportKind::GroupVouchers {
            let choices = self.group_choices(conn, company);
            ui.horizontal(|ui| {
                ui.label(lang.t(Key::ColumnGroup));
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.place.group)
                            .hint_text(lang.t(Key::HintGroupName))
                            .desired_width(240.0),
                    )
                    .changed()
                {
                    self.dirty = true;
                }
                egui::ComboBox::from_id_salt("report-group")
                    .selected_text(lang.t(Key::ActionChoose))
                    .show_ui(ui, |ui| {
                        for name in &choices {
                            if ui
                                .selectable_value(
                                    &mut self.place.group,
                                    name.clone(),
                                    name.as_str(),
                                )
                                .clicked()
                            {
                                self.dirty = true;
                            }
                        }
                    });
            });
        }

        if self.place.kind == ReportKind::GstReconciliation {
            ui.horizontal(|ui| {
                ui.label(lang.t(Key::FieldPortalFile));
                ui.add(
                    egui::TextEdit::singleline(&mut self.portal_path)
                        .hint_text("GSTR2B.json")
                        .desired_width(360.0),
                );
                if ui.button(lang.t(Key::ActionReadFile)).clicked() {
                    self.load_portal_file(lang);
                }
            });
        }

        // The way back, and where the screen actually is: after two presses the report on
        // screen is rarely the one the picker says, so the line says both.
        let mut back = false;
        if !self.trail.is_empty() || self.place.narrowed_to().is_some() {
            ui.horizontal(|ui| {
                if !self.trail.is_empty() {
                    back = ui.button(lang.t(Key::ActionBack)).clicked();
                }
                for step in self.trail.steps() {
                    ui.weak(lang.report(step.kind.name()));
                    ui.weak("\u{203a}");
                }
                ui.strong(lang.report(self.place.kind.name()));
                if let Some(narrowed) = self.place.narrowed_to() {
                    ui.monospace(narrowed);
                }
            });
        }
        if back {
            self.back();
        }

        if self.dirty || run {
            self.rebuild(conn, company);
        }

        ui.horizontal(|ui| {
            if ui.button(lang.t(Key::ActionExportCsv)).clicked() {
                export_csv = true;
            }
            if ui.button(lang.t(Key::ActionExportJson)).clicked() {
                export_json = true;
            }
        });
        if export_csv {
            self.save("csv", lang);
        }
        if export_json {
            self.save("json", lang);
        }

        ui.separator();
        ui.weak(lang.t(Key::MsgDrillHint));
        // Pressing a row is a request for another report, so it is collected here and taken
        // after the borrow of `self.report` is over.
        let mut target: Option<Target> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.report.as_ref() {
                Some(report) => target = body(ui, report, lang, &self.columns),
                None => {
                    ui.label(lang.t(Key::MsgNoRows));
                }
            });
        if let Some(target) = target {
            self.drill(target);
            self.rebuild(conn, company);
        }

        // The one report in this window that can write (m133): the interest sheet. The press is
        // two presses -- the button, then the sentence that says what it will do -- because a
        // report that turns a stray click into a charge on a party is a report nobody trusts.
        self.interest_press(ui, conn, company, lang);

        // At the foot, where a printed statement says it: every figure on every report is
        // in rupees, and a voucher written in another currency says so in its own column,
        // beside the rupees it became (docs/forex-scope.md, F2).
        ui.add_space(2.0);
        ui.weak(lang.t(Key::MsgAllAmountsInr));

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
    }

    /// Open one ledger's account from another screen -- the chart of accounts, where a
    /// ledger row is a door.
    ///
    /// It is the same walk a pressed figure makes on this screen, so the trail has the place
    /// that was left behind in it and Back returns to it. A blank name opens nothing.
    pub fn open_ledger(&mut self, ledger: &str) {
        let Some(next) = self.place.drilled(Target::Ledger(ledger.to_string())) else {
            return;
        };
        self.trail.walk(&self.place, next.clone());
        self.place = next;
        self.dirty = true;
    }

    /// Open one day's book from another screen -- the exceptions list, where a row about a
    /// voucher is a door onto the day it was written on.
    ///
    /// The same walk a pressed movement makes on this screen, so the trail keeps the place
    /// that was left behind and Back returns to it. A blank day opens nothing.
    pub fn open_day(&mut self, day: &str) {
        let Some(next) = self.place.drilled(Target::Day(day.to_string())) else {
            return;
        };
        self.trail.walk(&self.place, next.clone());
        self.place = next;
        self.dirty = true;
    }

    /// Read the portal file the path box names, and rebuild against it.
    ///
    /// The text is kept rather than the path alone: the shop downloads a fresh file
    /// each month, and the sheet on screen should keep showing the file it was loaded
    /// against, not whatever the path holds by the time it is read again.
    fn load_portal_file(&mut self, lang: Lang) {
        let path = self.portal_path.trim().to_string();
        if path.is_empty() {
            self.portal_text = None;
            self.outcome = Some(lang.t(Key::MsgPortalFileFirst).to_string());
            return;
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                self.portal_text = Some(text);
                self.outcome = None;
                self.dirty = true;
            }
            Err(error) => {
                self.portal_text = None;
                self.outcome = Some(format!("{} {error}", lang.t(Key::FieldPortalFile)));
            }
        }
    }

    /// Ask the engine for the report the picker names.
    fn rebuild(&mut self, conn: &Connection, company: &Company) {
        let from = optional(&self.place.from);
        let to = optional(&self.place.to);
        let ledger = optional(&self.place.ledger);
        let item = optional(&self.place.item);
        let group = optional(&self.place.group);
        let request = ReportRequest {
            kind: self.place.kind,
            date_from: from.as_deref(),
            date_to: to.as_deref(),
            ledger: ledger.as_deref(),
            item: item.as_deref(),
            group: group.as_deref(),
            portal_json: self.portal_text.as_deref(),
        };
        match export::build(conn, company, &request) {
            Ok(report) => self.report = Some(report),
            Err(error) => {
                self.report = None;
                self.outcome = Some(error.to_string());
            }
        }
        self.dirty = false;
    }

    /// F12: the columns of the table on screen, in the order they are drawn. Ticking a box
    /// hides or shows a column, the arrows move one, and every change is written to the books
    /// at once -- a table somebody arranged and lost on the next start would be worse than no
    /// table at all.
    fn column_chooser(&mut self, ui: &mut egui::Ui, conn: &Connection, lang: Lang) {
        let Some(screen) = screen_for(self.place.kind) else {
            ui.label(lang.t(Key::MsgNoColumns));
            return;
        };
        let mut set = self.set(screen).clone();
        let mut changed = false;
        ui.group(|ui| {
            ui.strong(lang.t(Key::ActionConfigure));
            ui.weak(lang.t(Key::MsgConfigureHint));
            for key in screen.columns() {
                ui.horizontal(|ui| {
                    let mut visible = set.shows(key);
                    if ui.checkbox(&mut visible, column_label(key, lang)).changed() {
                        changed |= set.toggle(key);
                    }
                    if ui.small_button("\u{2191}").clicked() {
                        changed |= set.move_up(key);
                    }
                    if ui.small_button("\u{2193}").clicked() {
                        changed |= set.move_down(key);
                    }
                });
            }
            if ui.button(lang.t(Key::ActionReset)).clicked() {
                set.reset();
                changed = true;
            }
        });
        if changed {
            if let Err(error) = set.save(conn) {
                self.outcome = Some(error.to_string());
            }
            let index = Screen::ALL
                .iter()
                .position(|have| *have == screen)
                .unwrap_or(0);
            if let Some(slot) = self.columns.get_mut(index) {
                *slot = set;
            }
        }
    }

    /// The column choice for one table. [`Screen::ALL`] and `columns` are kept in step, so a
    /// lookup can never fall off the end.
    fn set(&self, screen: Screen) -> &ColumnSet {
        let index = Screen::ALL
            .iter()
            .position(|have| *have == screen)
            .unwrap_or(0);
        self.columns.get(index).unwrap_or(&self.columns[0])
    }

    /// Press a row: walk to the report behind it, remembering how to come back.
    fn drill(&mut self, target: Target) {
        if let Some(next) = self.place.drilled(target) {
            self.trail.walk(&self.place, next.clone());
            self.place = next;
            self.outcome = None;
            self.dirty = true;
        }
    }

    /// One step back along the trail.
    fn back(&mut self) {
        if let Some(previous) = self.trail.back() {
            self.place = previous;
            self.outcome = None;
            self.dirty = true;
        }
    }

    /// Write the report as `csv` or `json` into the exports folder beside the books.
    fn save(&mut self, extension: &str, lang: Lang) {
        let Some(report) = self.report.as_ref() else {
            self.outcome = Some(lang.t(Key::MsgRunFirst).to_string());
            return;
        };
        let body = if extension == "csv" {
            report.to_csv()
        } else {
            match report.to_json() {
                Ok(text) => text,
                Err(error) => {
                    self.outcome = Some(error.to_string());
                    return;
                }
            }
        };
        let folder = appdirs::exports_dir();
        if let Err(error) = std::fs::create_dir_all(&folder) {
            self.outcome = Some(error.to_string());
            return;
        }
        let path = folder.join(report.file_name(&dates::today(), extension));
        match std::fs::write(&path, body) {
            Ok(()) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::MsgExported), path.display()))
            }
            Err(error) => self.outcome = Some(error.to_string()),
        }
    }

    /// Every group on the chart, for the group vouchers choose button. A parent is offered as
    /// well as a leaf: a shopkeeper asking about Current Assets is asking about a branch.
    fn group_choices(&self, conn: &Connection, company: &Company) -> Vec<String> {
        bookself_core::coa::groups(conn, company.id)
            .map(|list| list.into_iter().map(|group| group.name).collect())
            .unwrap_or_default()
    }

    /// Every item still on the picker, for the item ledger's choose button.
    fn item_choices(&self, conn: &Connection, company: &Company) -> Vec<String> {
        items::list(conn, company.id, true)
            .map(|list| list.into_iter().map(|item| item.name).collect())
            .unwrap_or_default()
    }

    /// Every ledger, or only the cash and bank ones when the box is ticked. This picker
    /// is Tally's "Cash / Bank Book": choose the account, read its statement.
    fn ledger_choices(&self, conn: &Connection, company: &Company) -> Vec<String> {
        let cash_only = self.cash_only;
        ledger::list(conn, company.id, None)
            .map(|list| {
                list.into_iter()
                    .filter(|ledger| !cash_only || crate::books::is_cash_or_bank(ledger))
                    .map(|ledger| ledger.name)
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The interest sheet's own two presses, and the write behind them (m133).
impl ReportView {
    /// Ask, then post: the journals that take this sheet into the books.
    ///
    /// Nothing here is a new figure. The amount on each journal is the amount on the row the
    /// shop just read, the date is the sheet's own as-on day, and the parties are the rows
    /// themselves -- so the sheet on the screen and the vouchers in the ledger cannot disagree.
    /// A party already charged for that day is left alone and counted, which is what makes a
    /// double-click harmless; the engine does that, not this screen.
    fn interest_press(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
    ) {
        if self.place.kind != ReportKind::Interest {
            self.interest_ask = None;
            return;
        }
        let Some(Report::Interest(sheet)) = self.report.as_ref() else {
            self.interest_ask = None;
            return;
        };
        if sheet.is_empty() {
            self.interest_ask = None;
            return;
        }
        // What the question is asked in, copied out before `self` is borrowed again below.
        let as_on = sheet.as_on.clone();
        let journals = sheet.receivable.lines.len() + sheet.payable.lines.len();
        let asking = self.interest_ask.as_deref() == Some(as_on.as_str());

        ui.separator();
        if !asking {
            if ui.button(lang.t(Key::ButtonPostInterest)).clicked() {
                self.interest_ask = Some(as_on);
            } else {
                ui.weak(lang.t(Key::HintPostInterest));
            }
            return;
        }

        ui.label(lang.interest_ask(journals, as_on.as_str()));
        let mut post = false;
        let mut later = false;
        ui.horizontal(|ui| {
            post = ui.button(lang.t(Key::ActionPostInterestNow)).clicked();
            later = ui.button(lang.t(Key::ActionNotNow)).clicked();
        });
        if later {
            self.interest_ask = None;
            return;
        }
        if !post {
            return;
        }

        self.interest_ask = None;
        match interest::post(conn, company, Some(as_on.as_str())) {
            Ok(charged) if charged.is_empty() => {
                self.outcome = Some(lang.t(Key::MsgInterestNothingToPost).to_string());
            }
            Ok(charged) => {
                let mut line = lang.interest_posted(
                    charged.count(),
                    &money::format_amount(charged.receivable()),
                    &money::format_amount(charged.payable()),
                );
                if charged.skipped > 0 {
                    line.push(' ');
                    line.push_str(&lang.interest_skipped(charged.skipped));
                }
                self.outcome = Some(line);
                // The books moved, so the next frame reads them again.
                self.dirty = true;
            }
            Err(err) => self.outcome = Some(err.to_string()),
        }
    }
}

impl Default for ReportView {
    fn default() -> Self {
        Self::new()
    }
}

/// Draw the report, and say where a pressed row leads. Every table returns at most one
/// target: the row a person actually pressed this frame.
fn body(ui: &mut egui::Ui, report: &Report, lang: Lang, columns: &[ColumnSet]) -> Option<Target> {
    match report {
        Report::TrialBalance(trial_balance) => {
            trial_balance_table(ui, trial_balance, lang, set(columns, Screen::TrialBalance))
        }
        Report::DayBook(vouchers) => {
            day_book_table(ui, vouchers, lang, set(columns, Screen::DayBook))
        }
        Report::LedgerStatement(statement) => statement_table(ui, statement, lang),
        Report::ProfitAndLoss(pnl) => pnl_table(ui, pnl, lang),
        Report::ProfitAndLossByPeriod(report) => period_columns_table(ui, report, lang),
        Report::BalanceSheet(sheet) => balance_sheet_table(ui, sheet, lang),
        Report::GstSummary(gst) => gst_table(ui, gst, lang),
        Report::GstReconciliation(report) => gst_reconciliation_table(ui, report, lang),
        Report::Ratios(ratios) => ratios_table(ui, ratios, lang),
        Report::CashFlow(flow) => cash_flow_table(ui, flow, lang),
        Report::FundsFlow(flow) => funds_flow_table(ui, flow, lang),
        Report::StockSummary(summary) => {
            stock_summary_table(ui, summary, lang, set(columns, Screen::StockSummary))
        }
        Report::ItemLedger(ledger) => item_ledger_table(ui, ledger, lang),
        Report::Outstanding(outstanding) => outstanding_table(ui, outstanding, lang),
        Report::BillWise(both) => billwise_table(ui, both, lang),
        Report::Register(register) => register_table(ui, register, lang),
        Report::PartyRegister(register) => party_register_table(ui, register, lang),
        Report::Interest(report) => interest_table(ui, report, lang),
        Report::StockAgeing(report) => stock_ageing_table(ui, report, lang),
        Report::MovementAnalysis(report) => movement_table(ui, report, lang),
        Report::ItemProfitability(report) => profit_table(ui, report, lang),
        Report::ActualVsBilled(report) => billed_table(ui, report, lang),
        Report::StockJournalRegister(report) => stock_journal_table(ui, report, lang),
        Report::Statistics(statistics) => statistics_table(ui, statistics, lang),
        Report::GroupVouchers(report) => group_vouchers_table(ui, report, lang),
    }
}

/// The shop, counted: what the masters are, what each kind of voucher did, and the days
/// underneath it all.
///
/// Not one figure here is new arithmetic -- every count is of something the other reports
/// already add up -- and the busiest day is a door, because a month that looks wrong is
/// usually a day that looks wrong, and the day book is where that is read.
fn statistics_table(ui: &mut egui::Ui, statistics: &Statistics, lang: Lang) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.t(Key::StatMasters));
        ui.separator();
        ui.weak(lang.stat_masters(
            statistics.ledgers,
            statistics.groups,
            statistics.items,
            statistics.retired_items,
        ));
    });
    ui.add_space(4.0);

    if statistics.is_empty() {
        ui.label(lang.t(Key::MsgNoVouchers));
        return None;
    }

    egui::Grid::new("report-statistics")
        .num_columns(4)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnType));
            ui.strong(lang.t(Key::ColumnCount));
            ui.strong(lang.t(Key::BadgeCancelled));
            ui.strong(lang.t(Key::ColumnAmount));
            ui.end_row();

            for tally in &statistics.kinds {
                ui.label(type_label(tally.kind, lang));
                ui.monospace(tally.live.to_string());
                if tally.cancelled > 0 {
                    ui.monospace(tally.cancelled.to_string());
                } else {
                    ui.label("");
                }
                ui.monospace(money::format_amount(tally.amount));
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowTotal));
            ui.monospace(statistics.live.to_string());
            ui.monospace(statistics.cancelled.to_string());
            ui.strong(money::format_amount(statistics.amount()));
            ui.end_row();
        });

    ui.add_space(2.0);
    ui.weak(lang.stat_work(statistics.entries, statistics.days_worked));
    ui.weak(lang.stat_span(
        statistics.first_day.as_deref().unwrap_or(""),
        statistics.last_day.as_deref().unwrap_or(""),
    ));

    let mut target = None;
    if let Some(day) = &statistics.busiest {
        ui.horizontal(|ui| {
            ui.strong(lang.t(Key::StatBusiest));
            if ui.selectable_label(false, day.date.as_str()).clicked() {
                target = Some(Target::Day(day.date.clone()));
            }
            ui.weak(lang.stat_busiest(day.vouchers, &money::format_amount(day.amount)));
        });
    }
    target
}

/// One register: every voucher of one kind in the window, with the total at the foot.
///
/// The line is a door onto the day the voucher was written on -- the same press a day book
/// line makes -- so a figure in a register can always be followed back to the paper.
///
/// Cancelled vouchers are on the list and out of the total, and the foot says so in words:
/// a struck-through line that nobody explains is a line somebody will add up by hand.
fn register_table(ui: &mut egui::Ui, register: &Register, lang: Lang) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.report(register.name()));
        ui.separator();
        ui.weak(lang.register_window(
            register.from.as_deref().unwrap_or(""),
            register.to.as_deref().unwrap_or(""),
        ));
    });
    ui.add_space(4.0);

    if register.is_empty() {
        ui.label(lang.t(Key::MsgNoVouchers));
        return None;
    }

    let target = voucher_list_grid(ui, &register.rows, register.total, "report-register", lang);
    ui.add_space(2.0);
    ui.weak(lang.register_line(register.count(), register.cancelled_count));
    target
}
/// The stock journal register: every journal, line by line -- the goods in, the goods out,
/// and what they were worth at the shelf's own rate.
///
/// A money register's foot is one total, because a voucher's legs add up to its money. A
/// journal has no money to add up, so the foot here separates the two directions -- what
/// came in, what went out -- and the net between them: the three figures a stock-take is
/// checked against. The journal's number opens the day it was written on, as on a register,
/// and the item's name opens its ledger, as on every stock sheet; cancelled journals are on
/// the list, marked, and out of all three foot figures.
fn stock_journal_table(
    ui: &mut egui::Ui,
    register: &StockJournalRegister,
    lang: Lang,
) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.report(register.name()));
        ui.separator();
        ui.weak(lang.register_window(
            register.from.as_deref().unwrap_or(""),
            register.to.as_deref().unwrap_or(""),
        ));
    });
    ui.add_space(4.0);

    if register.is_empty() {
        ui.label(lang.t(Key::MsgNoVouchers));
        return None;
    }

    let mut wanted = None;
    egui::Grid::new("report-stock-journal-register")
        .num_columns(8)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for heading in [
                Key::ColumnDate,
                Key::ColumnVoucher,
                Key::ColumnItem,
                Key::ColumnQty,
                Key::ColumnRate,
                Key::ColumnValue,
                Key::ColumnNarration,
                Key::ColumnStatus,
            ] {
                ui.strong(lang.t(heading));
            }
            ui.end_row();

            for line in &register.rows {
                ui.monospace(line.date.as_str());
                if ui.selectable_label(false, line.number.as_str()).clicked() {
                    wanted = Some(Target::Day(line.date.clone()));
                }
                if ui.link(line.item.as_str()).clicked() {
                    wanted = Some(Target::Item(line.item.clone()));
                }
                let quantity = format!("{} {}", items::quantity_text(line.quantity), line.unit);
                ui.monospace(quantity.trim_end());
                ui.monospace(money::format_amount(line.rate));
                ui.monospace(money::format_amount(line.amount));
                ui.weak(line.narration.as_str());
                if line.cancelled {
                    let dark = ui.visuals().dark_mode;
                    ui.colored_label(crate::gui::bad_colour(dark), lang.t(Key::BadgeCancelled));
                } else {
                    ui.label("");
                }
                ui.end_row();
            }

            for (label, value) in [
                (Key::RowTotalIn, register.total_in_value),
                (Key::RowTotalOut, register.total_out_value),
                (Key::RowNet, register.net_value()),
            ] {
                ui.strong(lang.t(label));
                ui.label("");
                ui.label("");
                ui.label("");
                ui.label("");
                ui.strong(money::format_amount(value));
                ui.label("");
                ui.label("");
                ui.end_row();
            }
        });

    ui.add_space(2.0);
    ui.weak(lang.register_line(register.journals, register.cancelled_count));
    wanted
}

/// A register read party by party (m115): who bought, how many bills, and how much.
///
/// The party's name opens their own account, the rule this screen keeps everywhere else: a row
/// that names somebody is a door onto the account that has the bills behind it. The foot says
/// what the rows add up to, and how many bills of this kind named no party at all, so a figure
/// that does not match the kind's own register has its reason on the screen instead of a silence.
/// Interest on what is overdue: the two sides of the book on one page, the customers who owe
/// the shop above and the suppliers it owes under them.
///
/// The figure is simple interest on the open part of each late bill, from the day it was due --
/// bill-wise's own walk, read with the rate on the party's ledger. A party the shop charges
/// nothing (no rate on the ledger) has no row at all: a page of zeroes would say the rate is
/// working when nobody set one.
fn interest_table(ui: &mut egui::Ui, report: &Interest, lang: Lang) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.report("interest"));
        ui.separator();
        ui.strong(lang.t(Key::FieldAsOn));
        ui.label(report.as_on.as_str());
    });
    ui.add_space(4.0);

    if report.is_empty() {
        ui.label(lang.t(Key::MsgInterestNone));
        return None;
    }

    let mut wanted: Option<Target> = None;
    for book in [&report.receivable, &report.payable] {
        let heading = if matches!(book.side, bookself_core::reports::AgeingSide::Payable) {
            lang.t(Key::FieldPayables)
        } else {
            lang.t(Key::FieldReceivables)
        };
        ui.strong(heading);
        if book.is_empty() {
            ui.label(lang.t(Key::MsgInterestNone));
            ui.add_space(6.0);
            continue;
        }
        egui::Grid::new(format!("report-interest-{:?}", book.side))
            .num_columns(6)
            .striped(true)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.strong(lang.t(Key::ColumnParty));
                ui.strong(lang.t(Key::ColumnRate));
                ui.strong(lang.t(Key::ColumnBills));
                ui.strong(lang.t(Key::RowOverdue));
                ui.strong(lang.t(Key::ColumnAmount));
                ui.strong(lang.t(Key::ColumnInterest));
                ui.end_row();

                for line in &book.lines {
                    if ui.link(line.party.as_str()).clicked() {
                        wanted = Some(Target::Ledger(line.party.clone()));
                    }
                    ui.monospace(money::format_amount(line.rate_bp));
                    ui.monospace(line.bills.to_string());
                    ui.monospace(line.oldest_overdue.to_string());
                    ui.monospace(money::format_amount(line.principal));
                    ui.monospace(money::format_amount(line.interest));
                    ui.end_row();
                }

                ui.strong(lang.t(Key::RowTotal));
                ui.label("");
                ui.label("");
                ui.label("");
                ui.strong(money::format_amount(book.principal));
                ui.strong(money::format_amount(book.interest));
                ui.end_row();
            });
        ui.add_space(6.0);
    }

    wanted
}

/// How long the goods on the shelf have been sitting there (m130).
///
/// A shop reads this sheet for one question: what is the old stock. So the bands are the
/// quantities, the money on the row is what that item is worth on the shelf, and the item's
/// name is a door onto its ledger -- the moves behind the age. Nothing here is a new figure:
/// the quantities come from the same first-in-first-out walk an ageing sheet does to a
/// party's bills.
fn stock_ageing_table(ui: &mut egui::Ui, report: &StockAgeing, lang: Lang) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.report("stock_ageing"));
        ui.separator();
        ui.strong(lang.t(Key::FieldAsOn));
        ui.label(report.as_on.as_str());
    });
    ui.add_space(4.0);

    if report.is_empty() {
        ui.label(lang.t(Key::MsgStockAgeingNone));
        return None;
    }

    let mut wanted: Option<Target> = None;
    egui::Grid::new("report-stock-ageing")
        .num_columns(4 + report.buckets.len())
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnItem));
            ui.strong(lang.t(Key::ColumnQty));
            ui.strong(lang.t(Key::ColumnValue));
            ui.strong(lang.t(Key::ColumnOldestDays));
            for band in &report.buckets {
                ui.strong(band.as_str());
            }
            ui.end_row();

            for line in &report.rows {
                if ui.link(line.item.as_str()).clicked() {
                    wanted = Some(Target::Item(line.item.clone()));
                }
                ui.monospace(items::quantity_text(line.qty));
                ui.monospace(money::format_amount(line.value));
                ui.monospace(line.oldest_days.to_string());
                for qty in &line.buckets {
                    ui.monospace(items::quantity_text(*qty));
                }
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowTotal));
            ui.strong(items::quantity_text(report.total_qty));
            ui.strong(money::format_amount(report.total_value));
            ui.label("");
            for qty in &report.totals {
                ui.strong(items::quantity_text(*qty));
            }
            ui.end_row();
        });

    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.weak(lang.t(Key::MsgOldestIsBooksOpen));
        ui.weak(report.books_open.as_str());
    });
    wanted
}

/// What moved between two days (m130): the shelf at the start, the goods in, the goods out,
/// the shelf at the end, and how much of what the shop had actually left the door.
///
/// The money column pairs are the books' own -- opening + in - out = closing, to the paisa --
/// so a shop can read a month's trade off one sheet without opening the item ledger for each
/// item on it.
fn movement_table(ui: &mut egui::Ui, report: &MovementAnalysis, lang: Lang) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.report("movement_analysis"));
        ui.separator();
        ui.weak(format!(
            "{}  ..  {}",
            report.period_start.as_deref().unwrap_or("-"),
            report.period_end.as_deref().unwrap_or("-")
        ));
    });
    ui.add_space(4.0);

    if report.is_empty() {
        ui.label(lang.t(Key::MsgMovementNone));
        return None;
    }

    let mut wanted: Option<Target> = None;
    egui::Grid::new("report-movement")
        .num_columns(7)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnItem));
            ui.strong(lang.t(Key::ColumnOpening));
            ui.strong(lang.t(Key::ColumnIn));
            ui.strong(lang.t(Key::ColumnOut));
            ui.strong(lang.t(Key::ColumnClosing));
            ui.strong(lang.t(Key::ColumnValue));
            ui.strong(lang.t(Key::ColumnMoved));
            ui.end_row();

            for line in &report.rows {
                if ui.link(line.item.as_str()).clicked() {
                    wanted = Some(Target::Item(line.item.clone()));
                }
                ui.monospace(items::quantity_text(line.opening_qty));
                ui.monospace(items::quantity_text(line.in_qty));
                ui.monospace(items::quantity_text(line.out_qty));
                ui.monospace(items::quantity_text(line.closing_qty));
                ui.monospace(money::format_amount(line.closing_value));
                ui.monospace(money::rate_text(line.moved_bp));
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowTotal));
            ui.label("");
            ui.label("");
            ui.label("");
            ui.strong(money::format_amount(report.total_closing_value));
            ui.label("");
            ui.end_row();
        });

    ui.add_space(2.0);
    if report.idle_items > 0 {
        ui.weak(format!(
            "{} {}",
            lang.t(Key::MsgIdleItems),
            report.idle_items
        ));
    }
    wanted
}

/// What each item earned (m131): the price it sold at against the cost it left the shelf at.
///
/// The cost column is the shelf's own money -- the same figure the movement sheet calls its
/// out value -- so this page and that one cannot tell different stories about the same goods.
/// The item's name is a door onto its ledger, where the moves behind the figure are.
fn profit_table(ui: &mut egui::Ui, report: &ItemProfitability, lang: Lang) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.report("item_profitability"));
        ui.separator();
        ui.weak(format!(
            "{}  ..  {}",
            report.period_start.as_deref().unwrap_or("-"),
            report.period_end.as_deref().unwrap_or("-")
        ));
    });
    ui.add_space(4.0);

    if report.is_empty() {
        ui.label(lang.t(Key::MsgProfitNone));
        return None;
    }

    let mut wanted: Option<Target> = None;
    egui::Grid::new("report-item-profitability")
        .num_columns(6)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnItem));
            ui.strong(lang.t(Key::ColumnQty));
            ui.strong(lang.t(Key::ColumnSaleValue));
            ui.strong(lang.t(Key::ColumnCost));
            ui.strong(lang.t(Key::ColumnMargin));
            ui.strong(lang.t(Key::ColumnMarginPct));
            ui.end_row();

            for line in &report.rows {
                if ui.link(line.item.as_str()).clicked() {
                    wanted = Some(Target::Item(line.item.clone()));
                }
                ui.monospace(items::quantity_text(line.qty));
                ui.monospace(money::format_amount(line.sale_value));
                ui.monospace(money::format_amount(line.cost_value));
                ui.monospace(money::format_amount(line.margin));
                ui.monospace(money::rate_text(line.margin_bp));
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowTotal));
            ui.label("");
            ui.strong(money::format_amount(report.total_sale_value));
            ui.strong(money::format_amount(report.total_cost_value));
            ui.strong(money::format_amount(report.total_margin));
            ui.strong(money::rate_text(report.total_margin_bp));
            ui.end_row();
        });

    ui.add_space(2.0);
    if report.below_cost > 0 {
        ui.weak(format!(
            "{} {}",
            lang.t(Key::MsgBelowCost),
            report.below_cost
        ));
    }
    wanted
}

/// What left the shop and what has a bill against it (m131).
///
/// The difference is the shop's question and the waiting column is its answer: a difference
/// can also be a bill that billed last month's challan, and only a challan nobody has billed
/// is real money owed a paper.
fn billed_table(ui: &mut egui::Ui, report: &ActualVsBilled, lang: Lang) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.report("actual_vs_billed"));
        ui.separator();
        ui.weak(format!(
            "{}  ..  {}",
            report.period_start.as_deref().unwrap_or("-"),
            report.period_end.as_deref().unwrap_or("-")
        ));
    });
    ui.add_space(4.0);

    if report.is_empty() {
        ui.label(lang.t(Key::MsgNothingBilled));
        return None;
    }

    let mut wanted: Option<Target> = None;
    egui::Grid::new("report-actual-vs-billed")
        .num_columns(5)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnItem));
            ui.strong(lang.t(Key::ColumnSent));
            ui.strong(lang.t(Key::ColumnBilled));
            ui.strong(lang.t(Key::ColumnDifference));
            ui.strong(lang.t(Key::ColumnWaiting));
            ui.end_row();

            for line in &report.rows {
                if ui.link(line.item.as_str()).clicked() {
                    wanted = Some(Target::Item(line.item.clone()));
                }
                ui.monospace(items::quantity_text(line.sent_qty));
                ui.monospace(items::quantity_text(line.billed_qty));
                ui.monospace(items::quantity_text(line.difference));
                ui.monospace(items::quantity_text(line.waiting_qty));
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowTotal));
            ui.strong(items::quantity_text(report.total_sent_qty));
            ui.strong(items::quantity_text(report.total_billed_qty));
            ui.strong(items::quantity_text(report.total_difference));
            ui.strong(items::quantity_text(report.total_waiting_qty));
            ui.end_row();
        });

    ui.add_space(2.0);
    if report.open_items > 0 {
        ui.weak(format!(
            "{} {}",
            lang.t(Key::MsgGoodsOutNoBill),
            report.open_items
        ));
    }
    wanted
}

fn party_register_table(ui: &mut egui::Ui, register: &PartyRegister, lang: Lang) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.report(register.name()));
        ui.separator();
        ui.weak(lang.register_window(
            register.from.as_deref().unwrap_or(""),
            register.to.as_deref().unwrap_or(""),
        ));
    });
    ui.add_space(4.0);

    if register.is_empty() {
        ui.label(lang.t(Key::MsgNoVouchers));
        return None;
    }

    let mut target = None;
    egui::Grid::new("party-register-grid")
        .num_columns(3)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnParty));
            ui.strong(lang.t(Key::ColumnBills));
            ui.strong(lang.t(Key::ColumnAmount));
            ui.end_row();

            for line in &register.rows {
                if ui.link(line.party.as_str()).clicked() {
                    target = Some(Target::Ledger(line.party.clone()));
                }
                // A cancelled bill is on the list and out of the total, the rule every report keeps.
                let bills = if line.cancelled > 0 {
                    format!("{} (+{})", line.vouchers, line.cancelled)
                } else {
                    line.vouchers.to_string()
                };
                ui.monospace(bills);
                ui.monospace(money::format_amount(line.amount));
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowTotal));
            ui.monospace(register.count().to_string());
            ui.strong(money::format_amount(register.total));
            ui.end_row();
        });

    if register.unattributed > 0 {
        ui.add_space(2.0);
        ui.weak(format!(
            "{} {}",
            register.unattributed,
            lang.t(Key::MsgPartyRegisterNoParty)
        ));
    }
    target
}

/// One group's vouchers: which branch of the chart was counted, and every voucher whose legs
/// landed anywhere on it.
///
/// The same six columns a register draws, because it is the same question asked of a group --
/// which paper, when, about whom, for how much -- with a cancelled one struck through and out of
/// the total. The header adds what a register does not need: the branch, its nature, and how many
/// ledgers hang under how many groups, so a figure at the foot can be checked against the scope
/// it was read over.
fn group_vouchers_table(ui: &mut egui::Ui, report: &GroupVouchers, lang: Lang) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.report(report.name()));
        ui.separator();
        ui.monospace(report.group.as_str());
        ui.weak(report.nature.as_str());
    });
    ui.horizontal(|ui| {
        ui.weak(lang.group_scope(report.ledgers, report.groups));
        ui.separator();
        ui.weak(lang.register_window(
            report.from.as_deref().unwrap_or(""),
            report.to.as_deref().unwrap_or(""),
        ));
    });
    ui.add_space(4.0);

    if report.is_empty() {
        ui.label(lang.t(Key::MsgNoVouchers));
        return None;
    }

    let target = voucher_list_grid(
        ui,
        &report.rows,
        report.total,
        "report-group-vouchers",
        lang,
    );
    ui.add_space(2.0);
    ui.weak(lang.register_line(report.count(), report.cancelled_count));
    target
}

/// The six columns a register and a group report both draw -- date, number, particulars,
/// narration, amount, status -- with the total at the foot.
///
/// One function rather than two, so the group's list cannot drift from the register's: they are
/// the same rows read off the same engine, and a shopkeeper who has learned one has learned both.
/// The voucher number is the door, as it is on a register: it opens the day the voucher was
/// written on.
fn voucher_list_grid(
    ui: &mut egui::Ui,
    rows: &[RegisterRow],
    total: i64,
    id: &str,
    lang: Lang,
) -> Option<Target> {
    let mut target = None;
    egui::Grid::new(id)
        .num_columns(6)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for heading in [
                Key::ColumnDate,
                Key::ColumnVoucher,
                Key::ColumnParticulars,
                Key::ColumnNarration,
                Key::ColumnAmount,
                Key::ColumnStatus,
            ] {
                ui.strong(lang.t(heading));
            }
            ui.end_row();

            for row in rows {
                ui.monospace(row.date.as_str());
                if ui.selectable_label(false, row.number.as_str()).clicked() {
                    target = Some(Target::Day(row.date.clone()));
                }
                ui.label(row.particulars.as_str());
                ui.weak(row.narration.as_str());
                ui.monospace(money::format_amount(row.amount));
                if row.cancelled {
                    let dark = ui.visuals().dark_mode;
                    ui.colored_label(crate::gui::bad_colour(dark), lang.t(Key::BadgeCancelled));
                } else {
                    ui.label("");
                }
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowTotal));
            ui.label("");
            ui.label("");
            ui.label("");
            ui.strong(money::format_amount(total));
            ui.label("");
            ui.end_row();
        });
    target
}

/// What is owed, in both directions: one grid per side, with the age of every rupee and the
/// column totals underneath. The buckets are numbers, so they read the same in every language.
fn outstanding_table(ui: &mut egui::Ui, outstanding: &Outstanding, lang: Lang) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.t(Key::FieldAsOn));
        ui.label(outstanding.as_on.as_str());
    });
    ui.add_space(4.0);

    if outstanding.is_empty() {
        ui.label(lang.t(Key::MsgNoOutstanding));
        return None;
    }

    let receivable = ageing_grid(
        ui,
        "report-outstanding-receivable",
        lang.t(Key::FieldReceivables),
        &outstanding.receivable,
        lang,
    );
    ui.add_space(10.0);
    let payable = ageing_grid(
        ui,
        "report-outstanding-payable",
        lang.t(Key::FieldPayables),
        &outstanding.payable,
        lang,
    );
    receivable.or(payable)
}

/// One side's ageing: the party, its total, then a column per bucket.
fn ageing_grid(
    ui: &mut egui::Ui,
    id: &str,
    heading: &str,
    ageing: &bookself_core::reports::Ageing,
    lang: Lang,
) -> Option<Target> {
    ui.strong(heading);
    if ageing.is_empty() {
        ui.label(lang.t(Key::MsgNoOutstanding));
        return None;
    }
    // A party's name is the way into their account: the bill-by-bill detail lives there.
    let mut target = None;
    let columns = 2 + ageing.buckets.len();
    egui::Grid::new(id)
        .num_columns(columns)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::FieldParty));
            ui.strong(lang.t(Key::ColumnAmount));
            for bucket in &ageing.buckets {
                ui.strong(bucket.as_str());
            }
            ui.end_row();

            for line in &ageing.rows {
                if ui.link(line.party.as_str()).clicked() {
                    target = Some(Target::Ledger(line.party.clone()));
                }
                ui.monospace(money::format_amount(line.total));
                for value in &line.buckets {
                    ui.monospace(money::format_amount(*value));
                }
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowTotal));
            ui.strong(money::format_amount(ageing.total));
            for value in &ageing.totals {
                ui.strong(money::format_amount(*value));
            }
            ui.end_row();
        });
    target
}

/// Both sides of the bill-wise sheet, bill by bill, with the two figures a shop acts on
/// today: what is past its due date, and what falls due in the week ahead.
fn billwise_table(
    ui: &mut egui::Ui,
    both: &bookself_core::billwise::Both,
    lang: Lang,
) -> Option<Target> {
    ui.horizontal(|ui| {
        ui.strong(lang.t(Key::FieldAsOn));
        ui.label(both.as_on.as_str());
    });
    ui.add_space(4.0);

    if both.is_empty() {
        ui.label(lang.t(Key::MsgNoOutstanding));
        return None;
    }

    let receivable = billwise_grid(
        ui,
        "report-billwise-receivable",
        lang.t(Key::FieldReceivables),
        &both.receivable,
        lang,
    );
    ui.add_space(10.0);
    let payable = billwise_grid(
        ui,
        "report-billwise-payable",
        lang.t(Key::FieldPayables),
        &both.payable,
        lang,
    );
    receivable.or(payable)
}

/// One side, bill by bill: a line for the party, then that party's bills under it.
///
/// The party's name opens their account and the bill's number opens the day it was made --
/// the rule the rest of this screen keeps, that no figure here is a dead end.
fn billwise_grid(
    ui: &mut egui::Ui,
    id: &str,
    heading: &str,
    book: &bookself_core::billwise::BillWise,
    lang: Lang,
) -> Option<Target> {
    ui.strong(heading);
    if book.is_empty() {
        ui.label(lang.t(Key::MsgNoOutstanding));
        return None;
    }

    let mut target = None;
    egui::Grid::new(id)
        .num_columns(7)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::FieldParty));
            ui.strong(lang.t(Key::BillNumber));
            ui.strong(lang.t(Key::ColumnDate));
            ui.strong(lang.t(Key::BillDue));
            ui.strong(lang.t(Key::BillDays));
            ui.strong(lang.t(Key::BillLate));
            ui.strong(lang.t(Key::ColumnBalance));
            ui.end_row();

            for party in &book.parties {
                if ui.link(party.party.as_str()).clicked() {
                    target = Some(Target::Ledger(party.party.clone()));
                }
                ui.label("");
                ui.label("");
                ui.monospace(party.next_due.as_deref().unwrap_or(""));
                ui.label("");
                let oldest = if party.oldest_overdue > 0 {
                    party.oldest_overdue.to_string()
                } else {
                    String::new()
                };
                ui.monospace(oldest);
                ui.strong(money::format_amount(party.balance));
                ui.end_row();

                for bill in &party.bills {
                    ui.label("");
                    if bill.on_account {
                        ui.label(format!("({})", lang.t(Key::BillOnAccount)));
                    } else if ui.link(bill.number.as_str()).clicked() {
                        target = Some(Target::Day(bill.date.clone()));
                    }
                    ui.monospace(bill.date.as_str());
                    ui.monospace(bill.due_date.as_str());
                    ui.monospace(bill.days.to_string());
                    let late = if bill.overdue > 0 {
                        bill.overdue.to_string()
                    } else {
                        String::new()
                    };
                    ui.monospace(late);
                    ui.monospace(money::format_amount(bill.balance));
                    ui.end_row();
                }

                if party.advance > 0 {
                    ui.label("");
                    ui.label(format!("({})", lang.t(Key::BillAdvance)));
                    ui.monospace(book.as_on.as_str());
                    ui.label("");
                    ui.label("");
                    ui.label("");
                    ui.monospace(money::format_amount(-party.advance));
                    ui.end_row();
                }
            }

            ui.strong(lang.t(Key::RowTotal));
            ui.label("");
            ui.label("");
            ui.label("");
            ui.label("");
            ui.label("");
            ui.strong(money::format_amount(book.total));
            ui.end_row();
        });

    ui.horizontal(|ui| {
        ui.label(lang.t(Key::RowOverdue));
        ui.monospace(money::format_amount(book.overdue));
        ui.separator();
        ui.label(lang.t(Key::RowDueNextWeek));
        ui.monospace(money::format_amount(book.due_next_week));
    });

    target
}

/// The shelf in one page: what each item's closing quantity is, at what rate, worth how
/// much -- and the same total the CSV writes.
fn stock_summary_table(
    ui: &mut egui::Ui,
    summary: &StockSummary,
    lang: Lang,
    columns: &ColumnSet,
) -> Option<Target> {
    if summary.is_empty() {
        ui.label(lang.t(Key::NoItemYet));
        return None;
    }
    // The item's name opens its ledger: the summary says what is on the shelf, the ledger
    // says how it got there.
    let mut target = None;
    let keys = column_keys(columns);
    egui::Grid::new("report-stock")
        .num_columns(keys.len())
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for key in &keys {
                ui.strong(column_label(key, lang));
            }
            ui.end_row();

            for row in &summary.rows {
                for key in &keys {
                    match *key {
                        "item" => {
                            if ui.link(row.item.as_str()).clicked() {
                                target = Some(Target::Item(row.item.clone()));
                            }
                        }
                        "unit" => {
                            ui.label(row.unit.as_str());
                        }
                        "hsn" => {
                            ui.label(row.hsn.as_deref().unwrap_or("-"));
                        }
                        "closing" => {
                            ui.monospace(items::quantity_text(row.closing_qty));
                        }
                        "reorder" => {
                            // A dash, not a zero: the shop never set a level, and a level of
                            // zero would say it did.
                            if row.reorder_qty == 0 {
                                ui.label("-");
                            } else {
                                ui.monospace(items::quantity_text(row.reorder_qty));
                            }
                        }
                        "rate" => {
                            ui.monospace(money::format_amount(row.average_rate));
                        }
                        "value" => {
                            ui.monospace(money::format_amount(row.value));
                        }
                        _ => {
                            ui.label("");
                        }
                    }
                }
                ui.end_row();
            }
        });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.strong(lang.t(Key::RowTotalValue));
        ui.monospace(money::format_amount(summary.total_value));
        if summary.short_items > 0 {
            ui.label(lang.short_items(summary.short_items));
        }
        if summary.below_reorder > 0 {
            ui.label(lang.below_reorder(summary.below_reorder));
        }
    });
    target
}

/// One item's statement: the opening line, every move with the balance beside it, and the
/// closing line -- the same sheet the CSV writes.
fn item_ledger_table(ui: &mut egui::Ui, ledger: &ItemLedger, lang: Lang) -> Option<Target> {
    // A move opens the day it happened on: the day book has the voucher behind it.
    let mut target = None;
    let period = format!(
        "{}  ..  {}",
        ledger.period_start.as_deref().unwrap_or("-"),
        ledger.period_end.as_deref().unwrap_or("-")
    );
    ui.label(period);
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label(lang.t(Key::ColumnItem));
        ui.strong(ledger.item.as_str());
        ui.monospace(format!(
            "{} {}",
            lang.t(Key::ColumnOpening),
            items::quantity_text(ledger.opening_qty)
        ));
        ui.monospace(money::format_amount(ledger.opening_value));
    });

    egui::Grid::new("report-item-ledger")
        .num_columns(8)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnDate));
            ui.strong(lang.t(Key::ColumnVoucher));
            ui.strong(lang.t(Key::ColumnType));
            ui.strong(lang.t(Key::ColumnQty));
            ui.strong(lang.t(Key::ColumnRate));
            ui.strong(lang.t(Key::ColumnAmount));
            ui.strong(lang.t(Key::ColumnBalance));
            ui.strong(lang.t(Key::ColumnValue));
            ui.end_row();

            for movement in &ledger.rows {
                if ui.link(movement.date.as_str()).clicked() {
                    target = Some(Target::Day(movement.date.clone()));
                }
                ui.label(movement.number.as_str());
                let kind = bookself_core::models::VoucherType::parse(&movement.voucher_type)
                    .unwrap_or(bookself_core::models::VoucherType::Journal);
                ui.label(type_label(kind, lang));
                ui.monospace(items::quantity_text(movement.quantity));
                ui.monospace(money::format_amount(movement.rate));
                ui.monospace(money::format_amount(movement.amount));
                ui.monospace(items::quantity_text(movement.balance_qty));
                ui.monospace(money::format_amount(movement.balance_value));
                ui.end_row();
            }
        });

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.strong(lang.t(Key::ColumnClosing));
        ui.monospace(items::quantity_text(ledger.closing_qty));
        ui.monospace(money::format_amount(ledger.closing_value));
    });
    target
}

/// The six ratios, each with the two figures behind it so nobody has to trust a
/// percentage they cannot check. A ratio with no divisor shows a dash, not a zero.
/// The statement as an accountant reads it: two columns, one for what brought funds in
/// and one for what took them out, around the working capital they explain.
fn funds_flow_table(ui: &mut egui::Ui, flow: &FundsFlow, lang: Lang) -> Option<Target> {
    let mut target = None;
    ui.label(format!("{}  ..  {}", flow.period_start, flow.period_end));
    ui.add_space(4.0);
    total(ui, lang.t(Key::FundsOpening), flow.opening_working_capital);

    ui.strong(lang.t(Key::FundsSources));
    egui::Grid::new("report-funds-sources")
        .num_columns(3)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.label(lang.t(Key::FundsProfit));
            ui.label("");
            ui.monospace(money::format_amount(flow.profit));
            ui.end_row();
            for item in &flow.sources {
                if ui.link(item.ledger.as_str()).clicked() {
                    target = Some(Target::Ledger(item.ledger.clone()));
                }
                ui.label(item.group.as_str());
                ui.monospace(money::format_amount(item.amount));
                ui.end_row();
            }
        });
    total(ui, lang.t(Key::FundsTotalSources), flow.total_sources);
    ui.add_space(4.0);

    ui.strong(lang.t(Key::FundsApplications));
    if flow.applications.is_empty() {
        ui.label(lang.t(Key::MsgNoRows));
    } else {
        egui::Grid::new("report-funds-applications")
            .num_columns(3)
            .striped(true)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for item in &flow.applications {
                    if ui.link(item.ledger.as_str()).clicked() {
                        target = Some(Target::Ledger(item.ledger.clone()));
                    }
                    ui.label(item.group.as_str());
                    ui.monospace(money::format_amount(item.amount));
                    ui.end_row();
                }
            });
    }
    total(
        ui,
        lang.t(Key::FundsTotalApplications),
        flow.total_applications,
    );
    ui.add_space(4.0);

    total(ui, lang.t(Key::FundsNetChange), flow.net_change);
    ui.strong(format!(
        "{}  {}",
        lang.t(Key::FundsClosing),
        money::format_amount(flow.closing_working_capital)
    ));
    target
}

/// The statement as an accountant reads it: where the cash started, what each section
/// moved, and where it ended. The lines inside a section are the vouchers' other sides,
/// so every rupee on screen can be traced back to a voucher.
fn cash_flow_table(ui: &mut egui::Ui, flow: &CashFlow, lang: Lang) -> Option<Target> {
    let mut target = None;
    ui.label(format!("{}  ..  {}", flow.period_start, flow.period_end));
    ui.add_space(4.0);
    total(ui, lang.t(Key::CashOpening), flow.opening);
    for section in &flow.sections {
        ui.strong(lang.cash_class(section.class.name()));
        if section.items.is_empty() {
            ui.label(lang.t(Key::MsgNoRows));
        } else {
            egui::Grid::new(format!("report-cash-{}", section.class.name()))
                .num_columns(3)
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for item in &section.items {
                        if ui.link(item.ledger.as_str()).clicked() {
                            target = Some(Target::Ledger(item.ledger.clone()));
                        }
                        ui.label(item.group.as_str());
                        ui.monospace(money::format_amount(item.amount));
                        ui.end_row();
                    }
                });
        }
        total(ui, lang.t(Key::CashTotal), section.total);
        ui.add_space(4.0);
    }
    total(ui, lang.t(Key::CashNetChange), flow.net_change);
    ui.strong(format!(
        "{}  {}",
        lang.t(Key::CashClosing),
        money::format_amount(flow.closing)
    ));
    target
}

/// Six numbers with nothing of their own behind them to open: a ratio is read, not drilled.
fn ratios_table(ui: &mut egui::Ui, ratios: &Ratios, lang: Lang) -> Option<Target> {
    if ratios.items.is_empty() {
        empty(ui, lang);
        return None;
    }
    egui::Grid::new("report-ratios")
        .num_columns(3)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnRatio));
            ui.strong(lang.t(Key::ColumnValue));
            ui.strong(lang.t(Key::ColumnFigures));
            ui.end_row();

            for item in &ratios.items {
                ui.label(lang.ratio(item.key.name()));
                ui.monospace(match (item.unit, item.value) {
                    (_, None) => "-".to_string(),
                    (RatioUnit::Days, Some(days)) => format!("{days}"),
                    (RatioUnit::Percent, Some(bp)) => format!("{}%", money::format_plain(bp)),
                    (RatioUnit::Times, Some(hundredths)) => {
                        format!("{}x", money::format_plain(hundredths))
                    }
                });
                ui.label(format!(
                    "{} / {}",
                    money::format_amount(item.numerator.abs()),
                    money::format_amount(item.denominator.abs())
                ));
                ui.end_row();
            }
        });
    None
}

fn trial_balance_table(
    ui: &mut egui::Ui,
    trial_balance: &TrialBalance,
    lang: Lang,
    columns: &ColumnSet,
) -> Option<Target> {
    if trial_balance.rows.is_empty() {
        empty(ui, lang);
        return None;
    }
    // A ledger's name opens its account -- which is where the vouchers are. Hide the name and
    // the table stops being a door, which is the shopkeeper's choice to make.
    let mut target = None;
    let keys = column_keys(columns);
    egui::Grid::new("report-trial-balance")
        .num_columns(keys.len())
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for key in &keys {
                ui.strong(column_label(key, lang));
            }
            ui.end_row();

            for row in &trial_balance.rows {
                for key in &keys {
                    match *key {
                        "ledger" => {
                            if ui.link(row.name.as_str()).clicked() {
                                target = Some(Target::Ledger(row.name.clone()));
                            }
                        }
                        "group" => {
                            // A group is a branch, so its name opens every voucher that
                            // touched it or anything under it: the same press a ledger name
                            // makes, one level up the chart.
                            if ui.link(row.group_name.as_str()).clicked() {
                                target = Some(Target::Group(row.group_name.clone()));
                            }
                        }
                        "nature" => {
                            ui.label(row.nature.as_str());
                        }
                        "debit" => {
                            ui.monospace(money::format_amount(row.debit_balance()));
                        }
                        "credit" => {
                            ui.monospace(money::format_amount(row.credit_balance()));
                        }
                        _ => {
                            ui.label("");
                        }
                    }
                }
                ui.end_row();
            }

            for key in &keys {
                match *key {
                    "ledger" => {
                        ui.strong(lang.t(Key::RowTotal));
                    }
                    "debit" => {
                        ui.monospace(money::format_amount(trial_balance.total_debit));
                    }
                    "credit" => {
                        ui.monospace(money::format_amount(trial_balance.total_credit));
                    }
                    _ => {
                        ui.label("");
                    }
                }
            }
            ui.end_row();
        });

    if !trial_balance.balanced() {
        verdict(ui, false, lang.t(Key::MsgOutOfBalance).to_string());
    }
    target
}

/// The day book is the bottom of the trail: a voucher is the last thing these books hold,
/// so a row here opens nothing.
fn day_book_table(
    ui: &mut egui::Ui,
    vouchers: &[bookself_core::Voucher],
    lang: Lang,
    columns: &ColumnSet,
) -> Option<Target> {
    if vouchers.is_empty() {
        empty(ui, lang);
        return None;
    }
    let keys = column_keys(columns);
    egui::Grid::new("report-day-book")
        .num_columns(keys.len())
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for key in &keys {
                ui.strong(column_label(key, lang));
            }
            ui.end_row();

            for voucher in vouchers {
                for key in &keys {
                    match *key {
                        "date" => {
                            ui.label(voucher.date.as_str());
                        }
                        "voucher" => {
                            ui.label(voucher.number.as_str());
                        }
                        "type" => {
                            ui.label(type_label(voucher.voucher_type, lang));
                        }
                        "narration" => {
                            ui.label(voucher.narration.as_str());
                        }
                        "amount" => {
                            ui.monospace(money::format_amount(voucher.total()));
                        }
                        // A bill written in another currency says which and at what rate; the
                        // amount beside it is the rupees it posted. A rupee voucher leaves the
                        // cell empty.
                        "currency" => {
                            ui.label(
                                bookself_core::fx::stamp(
                                    voucher.currency.as_deref(),
                                    voucher.fx_rate_micro,
                                )
                                .unwrap_or_default(),
                            );
                        }
                        _ => {
                            ui.label("");
                        }
                    }
                }
                ui.end_row();
            }
        });
    None
}

fn statement_table(ui: &mut egui::Ui, statement: &LedgerStatement, lang: Lang) -> Option<Target> {
    // A movement opens the day it was entered on: that is the last door there is.
    let mut target = None;
    ui.strong(statement.ledger_name.as_str());
    ui.horizontal(|ui| {
        if let Some(start) = statement.period_start.as_deref() {
            ui.label(start);
            ui.label("..");
        }
        if let Some(end) = statement.period_end.as_deref() {
            ui.label(end);
        }
    });
    ui.add_space(4.0);

    egui::Grid::new("report-statement")
        .num_columns(7)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.strong(lang.t(Key::RowOpening));
            ui.label("");
            ui.label("");
            ui.label("");
            ui.label("");
            ui.label("");
            ui.monospace(money::format_amount(statement.opening));
            ui.end_row();

            for row in &statement.rows {
                if ui.link(row.date.as_str()).clicked() {
                    target = Some(Target::Day(row.date.clone()));
                }
                ui.label(row.number.as_str());
                ui.label(row.particulars.as_str());
                // Which currency the voucher was written in, beside the rupees it became.
                ui.label(row.currency.as_str());
                ui.monospace(money::format_amount(row.debit));
                ui.monospace(money::format_amount(row.credit));
                ui.monospace(money::format_amount(row.running));
                ui.end_row();
            }

            ui.strong(lang.t(Key::RowClosing));
            ui.label("");
            ui.label("");
            ui.label("");
            ui.label("");
            ui.label("");
            ui.strong(money::format_amount(statement.closing));
            ui.end_row();
        });
    target
}

fn pnl_table(ui: &mut egui::Ui, pnl: &ProfitAndLoss, lang: Lang) -> Option<Target> {
    ui.label(format!("{}  ..  {}", pnl.period_start, pnl.period_end));
    ui.add_space(4.0);
    let income = section(
        ui,
        "report-pnl-income",
        lang.t(Key::SectionIncome),
        &pnl.income,
        Amount::CreditMovement,
        lang,
    );
    total(ui, lang.t(Key::RowTotalIncome), pnl.total_income);
    let expense = section(
        ui,
        "report-pnl-expense",
        lang.t(Key::SectionExpense),
        &pnl.expense,
        Amount::DebitMovement,
        lang,
    );
    total(ui, lang.t(Key::RowTotalExpense), pnl.total_expense);
    ui.add_space(4.0);
    if pnl.profit() >= 0 {
        ui.strong(format!(
            "{} {}",
            lang.t(Key::RowNetProfit),
            money::format_amount(pnl.profit())
        ));
    } else {
        ui.strong(format!(
            "{} {}",
            lang.t(Key::RowNetLoss),
            money::format_amount(-pnl.profit())
        ));
    }
    income.or(expense)
}

/// The profit and loss with a column per month: the same statement [`pnl_table`] draws,
/// at a narrower width, so a shop can read March against April without running the
/// statement twice. A month a ledger never touched stays blank rather than printing a
/// row of zeroes across the page.
fn period_columns_table(ui: &mut egui::Ui, report: &PeriodColumns, lang: Lang) -> Option<Target> {
    ui.strong(lang.report("profit_and_loss_by_period"));
    ui.label(format!(
        "{}  ..  {}",
        report.period_start, report.period_end
    ));
    ui.add_space(4.0);
    let columns = report.periods.len() + 2;
    egui::Grid::new("report-pnl-by-period")
        .num_columns(columns)
        .striped(true)
        .show(ui, |ui| {
            ui.strong(lang.t(Key::ColumnLedger));
            for span in &report.periods {
                ui.strong(&span.label);
            }
            ui.strong(lang.t(Key::RowTotal));
            ui.end_row();
            period_section(ui, lang.t(Key::SectionIncome), columns);
            period_rows(ui, &report.income);
            period_total_row(
                ui,
                lang.t(Key::RowTotalIncome),
                &report.total_income,
                report.grand_income,
            );
            period_section(ui, lang.t(Key::SectionExpense), columns);
            period_rows(ui, &report.expense);
            period_total_row(
                ui,
                lang.t(Key::RowTotalExpense),
                &report.total_expense,
                report.grand_expense,
            );
            let label = if report.is_profit() {
                lang.t(Key::RowNetProfit)
            } else {
                lang.t(Key::RowNetLoss)
            };
            ui.strong(label);
            for index in 0..report.periods.len() {
                ui.strong(money::format_amount(report.period_profit(index)));
            }
            ui.strong(money::format_amount(report.profit()));
            ui.end_row();
        });
    None
}

/// A section heading across the columnar table: the words in the ledger column, and the
/// period columns left blank under it.
fn period_section(ui: &mut egui::Ui, title: &str, columns: usize) {
    ui.strong(title);
    for _ in 1..columns {
        ui.label("");
    }
    ui.end_row();
}

fn period_rows(ui: &mut egui::Ui, rows: &[PeriodRow]) {
    for row in rows {
        ui.label(&row.name);
        for amount in &row.amounts {
            if *amount == 0 {
                ui.label("");
            } else {
                ui.label(money::format_amount(*amount));
            }
        }
        ui.label(money::format_amount(row.total));
        ui.end_row();
    }
}

fn period_total_row(ui: &mut egui::Ui, label: &str, amounts: &[i64], total: i64) {
    ui.strong(label);
    for amount in amounts {
        ui.strong(money::format_amount(*amount));
    }
    ui.strong(money::format_amount(total));
    ui.end_row();
}

/// One month's inward supplies as the portal tells it against the books: matched to
/// the paisa, apart in figures, or seen from one side only. The tax in the books with
/// no portal invoice under it stands in the heading, because that is the figure a
/// shop reads first.
fn gst_reconciliation_table(
    ui: &mut egui::Ui,
    report: &GstReconciliation,
    lang: Lang,
) -> Option<Target> {
    ui.strong(lang.report("gst_reconciliation"));
    ui.label(format!("{}  {}", report.period, report.gstin));
    ui.add_space(4.0);
    let summary = &report.summary;
    ui.horizontal(|ui| {
        ui.label(format!("{} {}", lang.t(Key::ReconMatched), summary.matched));
        ui.separator();
        ui.label(format!(
            "{} {}",
            lang.t(Key::ReconMismatch),
            summary.amount_mismatches
        ));
        ui.separator();
        ui.label(format!(
            "{} {}",
            lang.t(Key::ReconOnlyPortal),
            summary.only_in_portal
        ));
        ui.separator();
        ui.label(format!(
            "{} {}",
            lang.t(Key::ReconOnlyBooks),
            summary.only_in_books
        ));
        ui.separator();
        ui.strong(format!(
            "{} {}",
            lang.t(Key::ReconAtRisk),
            money::format_amount(summary.at_risk_tax)
        ));
    });
    ui.add_space(4.0);
    egui::Grid::new("report-gst-reconciliation")
        .striped(true)
        .show(ui, |ui| {
            ui.strong(lang.t(Key::FieldStatus));
            ui.strong(lang.t(Key::FieldParty));
            ui.strong(lang.t(Key::FieldPortalInvoice));
            ui.strong(lang.t(Key::ColumnDate));
            ui.strong(lang.t(Key::ColumnVoucher));
            ui.strong(lang.t(Key::FieldPortalTaxable));
            ui.strong(lang.t(Key::FieldBooksTaxable));
            ui.strong(lang.t(Key::FieldTaxDifference));
            ui.end_row();
            for row in &report.rows {
                ui.label(lang.recon_status(row.status.name()));
                let supplier = match (&row.supplier, &row.gstin) {
                    (name, Some(gstin)) if !name.is_empty() => format!("{name} ({gstin})"),
                    (name, _) if !name.is_empty() => name.clone(),
                    (_, Some(gstin)) => gstin.clone(),
                    _ => "-".to_string(),
                };
                ui.label(supplier);
                ui.label(row.portal_invoice.as_deref().unwrap_or("-"));
                ui.label(&row.date);
                ui.label(row.books_voucher.as_deref().unwrap_or("-"));
                recon_amount(ui, row.portal_taxable);
                recon_amount(ui, row.books_taxable);
                recon_amount(ui, row.diff_tax());
                ui.end_row();
            }
        });
    for note in &report.notes {
        ui.add_space(4.0);
        ui.label(note);
    }
    None
}

/// A money cell of the reconciliation: blank when nothing moved on that side, so a
/// one-sided row reads as one-sided instead of as a row of zeroes.
fn recon_amount(ui: &mut egui::Ui, amount: i64) {
    if amount == 0 {
        ui.label("");
    } else {
        ui.label(money::format_amount(amount));
    }
}

fn balance_sheet_table(ui: &mut egui::Ui, sheet: &BalanceSheet, lang: Lang) -> Option<Target> {
    ui.label(format!("{} {}", lang.t(Key::ColumnDate), sheet.as_of));
    ui.add_space(4.0);
    let assets = section(
        ui,
        "report-bs-assets",
        lang.t(Key::SectionAssets),
        &sheet.assets,
        Amount::Net,
        lang,
    );
    total(ui, lang.t(Key::RowTotalAssets), sheet.total_assets);
    let liabilities = section(
        ui,
        "report-bs-liabilities",
        lang.t(Key::SectionLiabilities),
        &sheet.liabilities,
        Amount::CreditNet,
        lang,
    );
    total(
        ui,
        lang.t(Key::RowTotalLiabilities),
        sheet.total_liabilities_with_profit(),
    );
    ui.add_space(4.0);
    if sheet.balanced() {
        verdict(ui, true, lang.t(Key::MsgInBalance).to_string());
    } else {
        verdict(ui, false, lang.t(Key::MsgOutOfBalance).to_string());
    }
    assets.or(liabilities)
}

fn gst_table(ui: &mut egui::Ui, gst: &GstSummary, lang: Lang) -> Option<Target> {
    ui.label(format!("{}  ..  {}", gst.period_start, gst.period_end));
    ui.add_space(4.0);
    let output = section(
        ui,
        "report-gst-output",
        lang.t(Key::SectionOutput),
        &gst.output,
        Amount::CreditNet,
        lang,
    );
    total(ui, lang.t(Key::RowTotalOutput), gst.total_output);
    let input = section(
        ui,
        "report-gst-input",
        lang.t(Key::SectionInput),
        &gst.input,
        Amount::Net,
        lang,
    );
    total(ui, lang.t(Key::RowTotalInput), gst.total_input);
    ui.add_space(4.0);
    if gst.net_payable() >= 0 {
        ui.strong(format!(
            "{} {}",
            lang.t(Key::RowNetPayable),
            money::format_amount(gst.net_payable())
        ));
    } else {
        ui.strong(format!(
            "{} {}",
            lang.t(Key::RowCreditCarriedForward),
            money::format_amount(-gst.net_payable())
        ));
    }
    output.or(input)
}

/// Which figure a section presents, matching what the CSV writes for the same row.
#[derive(Clone, Copy)]
enum Amount {
    /// Income: credits minus debits.
    CreditMovement,
    /// Expense: debits minus credits.
    DebitMovement,
    /// Assets and input tax: the closing balance as it stands.
    Net,
    /// Liabilities and output tax: the balance read the other way round.
    CreditNet,
}

impl Amount {
    fn of(self, row: &LedgerBalance) -> i64 {
        match self {
            Self::CreditMovement => row.credit_movement(),
            Self::DebitMovement => row.debit_movement(),
            Self::Net => row.net(),
            Self::CreditNet => -row.net(),
        }
    }
}

/// A titled list of ledger balances, each name a door into that ledger's account.
fn section(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    rows: &[LedgerBalance],
    amount: Amount,
    lang: Lang,
) -> Option<Target> {
    ui.strong(title);
    if rows.is_empty() {
        ui.label(lang.t(Key::MsgNoRows));
        return None;
    }
    let mut target = None;
    egui::Grid::new(id)
        .num_columns(3)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for row in rows {
                if ui.link(row.name.as_str()).clicked() {
                    target = Some(Target::Ledger(row.name.clone()));
                }
                ui.label(row.group_name.as_str());
                ui.monospace(money::format_amount(amount.of(row)));
                ui.end_row();
            }
        });
    ui.add_space(4.0);
    target
}

fn total(ui: &mut egui::Ui, label: &str, amount: i64) {
    ui.horizontal(|ui| {
        ui.strong(label);
        ui.monospace(money::format_amount(amount));
    });
}

fn verdict(ui: &mut egui::Ui, fine: bool, text: String) {
    let dark = ui.visuals().dark_mode;
    let colour = if fine {
        crate::gui::ok_colour(dark)
    } else {
        crate::gui::bad_colour(dark)
    };
    ui.colored_label(colour, text);
}

fn empty(ui: &mut egui::Ui, lang: Lang) {
    ui.label(lang.t(Key::MsgNoRows));
}

/// The columns one table draws, left to right, as the keys the cells are matched on.
fn column_keys(columns: &ColumnSet) -> Vec<&str> {
    columns.visible().iter().map(String::as_str).collect()
}

/// The column choice for one table, from the loaded sets.
fn set(columns: &[ColumnSet], screen: Screen) -> &ColumnSet {
    let index = Screen::ALL
        .iter()
        .position(|have| *have == screen)
        .unwrap_or(0);
    columns.get(index).unwrap_or(&columns[0])
}

/// Which table a report is drawn with, if it is one the columns of which can be chosen.
fn screen_for(kind: ReportKind) -> Option<Screen> {
    match kind {
        ReportKind::TrialBalance => Some(Screen::TrialBalance),
        ReportKind::DayBook => Some(Screen::DayBook),
        ReportKind::StockSummary => Some(Screen::StockSummary),
        _ => None,
    }
}

/// A column's heading, in the shopkeeper's language.
fn column_label(key: &str, lang: Lang) -> &'static str {
    match key {
        "ledger" => lang.t(Key::ColumnLedger),
        "group" => lang.t(Key::ColumnGroup),
        "nature" => lang.t(Key::ColumnNature),
        "debit" => lang.t(Key::ColumnDebit),
        "credit" => lang.t(Key::ColumnCredit),
        "date" => lang.t(Key::ColumnDate),
        "voucher" => lang.t(Key::ColumnVoucher),
        "type" => lang.t(Key::ColumnType),
        "narration" => lang.t(Key::ColumnNarration),
        "amount" => lang.t(Key::ColumnAmount),
        "currency" => lang.t(Key::ColumnCurrency),
        "item" => lang.t(Key::ColumnItem),
        "unit" => lang.t(Key::ColumnUnit),
        "hsn" => lang.t(Key::ColumnHsn),
        "closing" => lang.t(Key::ColumnClosing),
        "reorder" => lang.t(Key::ColumnReorder),
        "rate" => lang.t(Key::ColumnRate),
        "value" => lang.t(Key::ColumnValue),
        _ => "",
    }
}

/// What a SmartFind hit is, in the shopkeeper's words: a ledger, an item or a voucher.
fn hit_kind_label(kind: HitKind, lang: Lang) -> &'static str {
    match kind {
        HitKind::Ledger => lang.t(Key::FieldLedger),
        HitKind::Item => lang.t(Key::FieldItem),
        HitKind::Voucher => lang.t(Key::ColumnVoucher),
    }
}

/// A trimmed optional field: blank means "not set", not `Some("")`.
fn optional(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}
