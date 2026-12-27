//! The window: the company and its ledgers on the left, the trial balance in the
//! middle, a small "add ledger" form underneath.
//!
//! Nothing here does arithmetic on money: every figure comes from `bookself-core`,
//! and every label comes from [`crate::i18n`], so the window is a view over the
//! engine rather than a second implementation of it.

use crate::diagnostics;
use crate::entry::{Entry, Kind};
use crate::i18n::{Key, Lang};
use crate::reportview::ReportView;
use crate::safety::{self, Safety};
use crate::settings::Settings;
use crate::vouchers::Vouchers;
use bookself_core::models::{Company, Group, Ledger};
use bookself_core::reports::TrialBalance;
use bookself_core::{appdirs, backup, company, db, ledger, money, reports, CompanyOptions};
use eframe::egui;
use rusqlite::Connection;
use std::path::PathBuf;

/// Open the window. Called by the `bookself` binary.
pub fn run() -> Result<(), eframe::Error> {
    // Before the window: a crash while the window is opening deserves a note too.
    diagnostics::install_hook();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1040.0, 720.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };
    let title = Lang::default().t(Key::AppName);
    eframe::run_native(title, options, Box::new(|_cc| Ok(Box::new(Books::start()))))
}

/// Which of the two screens the middle panel is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    /// The trial balance and the ledger list: what the books say.
    Books,
    /// The voucher form: what you are about to put in them.
    Entry,
    /// The voucher list: what is already in them, and the cancel box.
    Vouchers,
    /// The reports: what the books add up to, and the export buttons.
    Reports,
    /// Backups, restore and "check my books".
    Safety,
    /// Where the files are, what version this is, and the crash logs.
    Settings,
}

struct Books {
    lang: Lang,
    conn: Option<Connection>,
    path: PathBuf,
    companies: Vec<Company>,
    current: Option<Company>,
    ledgers: Vec<Ledger>,
    groups: Vec<Group>,
    group: String,
    trial_balance: Option<TrialBalance>,
    new_company: String,
    new_state: String,
    new_fy: String,
    new_ledger: String,
    status: String,
    screen: Screen,
    entry: Entry,
    vouchers: Vouchers,
    reports: ReportView,
    safety: Safety,
    settings: Settings,
    show_help: bool,
}

impl Books {
    fn start() -> Self {
        let lang = Lang::default();
        let path = database_path();
        let mut books = Self {
            lang,
            conn: None,
            path,
            companies: Vec::new(),
            current: None,
            ledgers: Vec::new(),
            groups: Vec::new(),
            group: String::new(),
            trial_balance: None,
            new_company: String::new(),
            new_state: String::new(),
            new_fy: String::new(),
            new_ledger: String::new(),
            status: lang.t(Key::StatusReady).to_string(),
            screen: Screen::Books,
            entry: Entry::new(),
            vouchers: Vouchers::new(),
            reports: ReportView::new(),
            safety: Safety::new(),
            settings: Settings::new(),
            show_help: false,
        };
        match db::init(&books.path) {
            Ok(conn) => {
                books.conn = Some(conn);
                books.auto_backup();
                books.reload();
            }
            Err(error) => books.status = error.to_string(),
        }
        books
    }

    /// Everything on screen is derived from the database, so a change just reloads.
    fn reload(&mut self) {
        let Some(conn) = self.conn.as_ref() else {
            return;
        };
        match company::list(conn) {
            Ok(companies) => self.companies = companies,
            Err(error) => {
                self.status = error.to_string();
                return;
            }
        }
        if self.current.is_none() {
            self.current = self.companies.first().cloned();
        }
        self.ledgers.clear();
        self.groups.clear();
        self.trial_balance = None;

        let Some(company) = self.current.clone() else {
            return;
        };
        self.entry.sync_date(&company);
        self.vouchers.invalidate();
        match ledger::list(conn, company.id, None) {
            Ok(list) => self.ledgers = list,
            Err(error) => {
                self.status = error.to_string();
                return;
            }
        }
        match ledger::list_groups(conn, company.id) {
            Ok(mut groups) => {
                groups.sort_by(|a, b| a.name.cmp(&b.name));
                if self.group.is_empty() {
                    self.group = groups
                        .iter()
                        .find(|group| group.name == "Sundry Debtors")
                        .or_else(|| groups.first())
                        .map(|group| group.name.clone())
                        .unwrap_or_default();
                }
                self.groups = groups;
            }
            Err(error) => self.status = error.to_string(),
        }
        match reports::trial_balance(conn, company.id, None) {
            Ok(trial_balance) => self.trial_balance = Some(trial_balance),
            Err(error) => self.status = error.to_string(),
        }
    }

    fn create_company(&mut self) {
        let name = self.new_company.trim().to_string();
        if name.is_empty() {
            self.status = self.lang.t(Key::MsgNameRequired).to_string();
            return;
        }
        let options = CompanyOptions {
            fiscal_year_start: optional(&self.new_fy),
            state_code: optional(&self.new_state),
            ..Default::default()
        };
        let result = match self.conn.as_ref() {
            Some(conn) => company::create(conn, &name, &options),
            None => return,
        };
        match result {
            Ok(company) => {
                self.status = format!("{} {}", self.lang.t(Key::MsgCompanyCreated), company.name);
                self.current = Some(company);
                self.new_company.clear();
                self.new_state.clear();
                self.new_fy.clear();
                self.reload();
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    fn add_ledger(&mut self) {
        let name = self.new_ledger.trim().to_string();
        if name.is_empty() {
            self.status = self.lang.t(Key::MsgNameRequired).to_string();
            return;
        }
        let Some(company) = self.current.clone() else {
            return;
        };
        let group = self.group.clone();
        let result = match self.conn.as_ref() {
            Some(conn) => ledger::create(conn, company.id, &ledger::NewLedger::new(&name, &group)),
            None => return,
        };
        match result {
            Ok(created) => {
                self.status = format!(
                    "{} {} ({})",
                    self.lang.t(Key::MsgLedgerCreated),
                    created.name,
                    group
                );
                self.new_ledger.clear();
                self.reload();
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::AppName));
            ui.separator();
            let showing = self
                .current
                .as_ref()
                .map(|company| company.name.clone())
                .unwrap_or_else(|| lang.t(Key::Company).to_string());
            let current_id = self.current.as_ref().map(|current| current.id);
            let mut chosen: Option<Company> = None;
            egui::ComboBox::from_id_salt("company-picker")
                .selected_text(showing)
                .show_ui(ui, |ui| {
                    for company in &self.companies {
                        let selected = current_id == Some(company.id);
                        if ui
                            .selectable_label(selected, company.name.as_str())
                            .clicked()
                        {
                            chosen = Some(company.clone());
                        }
                    }
                });
            if let Some(company) = chosen {
                self.current = Some(company);
                self.group.clear();
                self.reload();
            }
            if ui.button(lang.t(Key::ActionRefresh)).clicked() {
                self.reload();
            }
            ui.separator();
            ui.label(lang.t(Key::AmountInInr));
        });
    }

    /// The screen tabs: the books, then one tab per voucher type.
    fn nav_bar(&mut self, ui: &mut egui::Ui) {
        if self.companies.is_empty() {
            return;
        }
        let lang = self.lang;
        ui.horizontal(|ui| {
            if ui
                .selectable_label(
                    self.screen == Screen::Books,
                    lang.t(Key::ReportTrialBalance),
                )
                .clicked()
            {
                self.screen = Screen::Books;
            }
            if ui
                .selectable_label(self.screen == Screen::Vouchers, lang.t(Key::NavVouchers))
                .clicked()
            {
                self.screen = Screen::Vouchers;
            }
            if ui
                .selectable_label(self.screen == Screen::Reports, lang.t(Key::NavReports))
                .clicked()
            {
                self.screen = Screen::Reports;
            }
            if ui
                .selectable_label(self.screen == Screen::Safety, lang.t(Key::NavSafety))
                .clicked()
            {
                self.screen = Screen::Safety;
            }
            if ui
                .selectable_label(self.screen == Screen::Settings, lang.t(Key::NavSettings))
                .clicked()
            {
                self.screen = Screen::Settings;
            }
            ui.separator();
            for kind in Kind::ALL {
                let showing = self.screen == Screen::Entry && self.entry.kind() == kind;
                if ui.selectable_label(showing, kind.heading(lang)).clicked() {
                    self.entry.set_kind(kind);
                    self.screen = Screen::Entry;
                }
            }
        });
    }

    /// Keyboard: F1 for the list, Ctrl+1 to Ctrl+5 for the screens, Ctrl+N to start a
    /// voucher, Esc to close the list. Nothing here writes to the books.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        let (help, escape, ctrl, jump, new) = ctx.input(|input| {
            let ctrl = input.modifiers.command || input.modifiers.ctrl;
            let jump = [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
            ]
            .map(|key| input.key_pressed(key));
            (
                input.key_pressed(egui::Key::F1),
                input.key_pressed(egui::Key::Escape),
                ctrl,
                jump,
                input.key_pressed(egui::Key::N),
            )
        });

        if help {
            self.show_help = !self.show_help;
        }
        if escape {
            self.show_help = false;
        }
        if ctrl {
            let screens = [
                Screen::Books,
                Screen::Vouchers,
                Screen::Reports,
                Screen::Safety,
                Screen::Settings,
            ];
            for (pressed, screen) in jump.iter().zip(screens) {
                if *pressed {
                    self.screen = screen;
                }
            }
            if new {
                self.screen = Screen::Entry;
            }
        }
    }

    /// The list F1 brings up: the shortcuts that actually work, and nothing else.
    fn help_window(&mut self, ctx: &egui::Context) {
        if !self.show_help {
            return;
        }
        let lang = self.lang;
        let mut open = true;
        egui::Window::new(lang.t(Key::HeadingShortcuts))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                egui::Grid::new("shortcuts")
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        for (keys, what) in [
                            (lang.t(Key::KeysF1), lang.t(Key::ShortcutHelp)),
                            (lang.t(Key::KeysCtrlDigits), lang.t(Key::ShortcutScreens)),
                            (lang.t(Key::KeysCtrlN), lang.t(Key::ShortcutNew)),
                            (lang.t(Key::KeysEsc), lang.t(Key::ShortcutClose)),
                        ] {
                            ui.monospace(keys);
                            ui.label(what);
                            ui.end_row();
                        }
                    });
            });
        if !open {
            self.show_help = false;
        }
    }

    fn ledgers_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.heading(lang.t(Key::NavLedgers));
        ui.separator();
        if self.ledgers.is_empty() {
            ui.label(lang.t(Key::NoLedgerYet));
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for stored in &self.ledgers {
                    ui.label(format!("{}  ({})", stored.name, stored.group_name));
                }
            });
    }

    /// Write a backup as the app opens, unless that was turned off in Settings.
    fn auto_backup(&self) {
        let Some(conn) = self.conn.as_ref() else {
            return;
        };
        let on = db::meta_get(conn, "backup_auto")
            .ok()
            .flatten()
            .map(|value| value != "0")
            .unwrap_or(true);
        if !on {
            return;
        }
        let folder = safety::backup_dir();
        if backup::create(conn, &folder).is_err() {
            return;
        }
        let keep = db::meta_get(conn, "backup_keep")
            .ok()
            .flatten()
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(backup::DEFAULT_KEEP)
            .max(1);
        let _ = backup::rotate(&folder, keep);
    }

    /// Backup and restore touch the open connection and the books file, so they happen
    /// here rather than inside the screen.
    fn handle_safety(&mut self, action: safety::Action) {
        match action {
            safety::Action::BackUp { keep } => {
                let folder = safety::backup_dir();
                let created = match self.conn.as_ref() {
                    Some(conn) => backup::create(conn, &folder),
                    None => return,
                };
                match created {
                    Ok(path) => {
                        let removed = backup::rotate(&folder, keep).unwrap_or(0);
                        self.safety.report(format!(
                            "{} {}   (-{removed})",
                            self.lang.t(Key::MsgBackupDone),
                            path.display()
                        ));
                        self.safety.invalidate();
                    }
                    Err(error) => self.safety.report(error.to_string()),
                }
            }
            safety::Action::Restore(path) => {
                // Close the file before replacing it, then reopen the restored copy.
                self.conn = None;
                match backup::restore(&path, &self.path) {
                    Ok(safety_copy) => {
                        self.conn = db::init(&self.path).ok();
                        self.safety.report(format!(
                            "{} {}",
                            self.lang.t(Key::MsgRestored),
                            safety_copy.display()
                        ));
                        self.safety.invalidate();
                        self.reload();
                    }
                    Err(error) => {
                        self.conn = db::init(&self.path).ok();
                        self.safety.report(error.to_string());
                    }
                }
            }
        }
    }

    fn company_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.heading(lang.t(Key::NewCompanyHeading));
        ui.add_space(4.0);
        egui::Grid::new("new-company")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label(lang.t(Key::FieldCompanyName));
                ui.add(egui::TextEdit::singleline(&mut self.new_company).desired_width(260.0));
                ui.end_row();
                ui.label(lang.t(Key::FieldStateCode));
                ui.add(egui::TextEdit::singleline(&mut self.new_state).desired_width(80.0));
                ui.end_row();
                ui.label(lang.t(Key::FieldFiscalYearStart));
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_fy)
                        .hint_text("2026-04-01")
                        .desired_width(120.0),
                );
                ui.end_row();
            });
        if ui.button(lang.t(Key::ActionCreate)).clicked() {
            self.create_company();
        }
    }

    fn trial_balance_table(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let Some(trial_balance) = self.trial_balance.clone() else {
            ui.label(lang.t(Key::ReportTrialBalance));
            return;
        };
        egui::Grid::new("trial-balance")
            .num_columns(5)
            .striped(true)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.strong(lang.t(Key::ColumnLedger));
                ui.strong(lang.t(Key::ColumnGroup));
                ui.strong(lang.t(Key::ColumnNature));
                ui.strong(lang.t(Key::ColumnDebit));
                ui.strong(lang.t(Key::ColumnCredit));
                ui.end_row();

                for row in &trial_balance.rows {
                    ui.label(row.name.as_str());
                    ui.label(row.group_name.as_str());
                    ui.label(row.nature.as_str());
                    ui.monospace(money::format_amount(row.debit_balance()));
                    ui.monospace(money::format_amount(row.credit_balance()));
                    ui.end_row();
                }

                ui.strong(lang.t(Key::RowTotal));
                ui.label("");
                ui.label("");
                ui.monospace(money::format_amount(trial_balance.total_debit));
                ui.monospace(money::format_amount(trial_balance.total_credit));
                ui.end_row();
            });
    }

    fn add_ledger_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldLedgerName));
            ui.add(
                egui::TextEdit::singleline(&mut self.new_ledger)
                    .hint_text(lang.t(Key::HintLedgerName))
                    .desired_width(220.0),
            );
            ui.label(lang.t(Key::FieldGroup));
            egui::ComboBox::from_id_salt("ledger-group")
                .selected_text(self.group.clone())
                .show_ui(ui, |ui| {
                    for group in &self.groups {
                        ui.selectable_value(
                            &mut self.group,
                            group.name.clone(),
                            group.name.as_str(),
                        );
                    }
                });
            if ui.button(lang.t(Key::ActionAdd)).clicked() {
                self.add_ledger();
            }
        });
    }
}

impl eframe::App for Books {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.shortcuts(ctx);
        egui::TopBottomPanel::top("top").show(ctx, |ui| self.top_bar(ui));
        egui::TopBottomPanel::top("nav").show(ctx, |ui| self.nav_bar(ui));
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.label(self.status.as_str());
            ui.label(self.path.display().to_string());
        });
        egui::SidePanel::left("ledgers")
            .default_width(280.0)
            .show(ctx, |ui| self.ledgers_panel(ui));
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.companies.is_empty() {
                self.company_form(ui);
                return;
            }
            match self.screen {
                Screen::Entry => {
                    let posted = match self.current.clone() {
                        Some(company) => match self.conn.as_ref() {
                            Some(conn) => self.entry.ui(ui, conn, &company, self.lang),
                            None => false,
                        },
                        None => false,
                    };
                    if posted {
                        self.reload();
                    }
                }
                Screen::Vouchers => {
                    let cancelled = match self.current.clone() {
                        Some(company) => match self.conn.as_ref() {
                            Some(conn) => self.vouchers.ui(ui, conn, &company, self.lang),
                            None => false,
                        },
                        None => false,
                    };
                    if cancelled {
                        self.reload();
                    }
                }
                Screen::Safety => {
                    let action = match (self.current.clone(), self.conn.as_ref()) {
                        (Some(company), Some(conn)) => {
                            self.safety.ui(ui, conn, &company, self.lang)
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        self.handle_safety(action);
                    }
                }
                Screen::Settings => {
                    self.settings.ui(ui, self.lang, self.path.as_path());
                }
                Screen::Reports => {
                    if let (Some(company), Some(conn)) = (self.current.clone(), self.conn.as_ref())
                    {
                        self.reports.ui(ui, conn, &company, self.lang);
                    }
                }
                Screen::Books => {
                    ui.heading(self.lang.t(Key::ReportTrialBalance));
                    ui.add_space(4.0);
                    self.trial_balance_table(ui);
                    ui.add_space(8.0);
                    self.add_ledger_form(ui);
                }
            }
        });
        self.help_window(ctx);
    }
}

/// `BOOKSELF_DB` wins, so a test folder or a USB stick can be used without touching
/// the real books in the app data folder.
fn database_path() -> PathBuf {
    if let Some(custom) = std::env::var_os("BOOKSELF_DB") {
        return PathBuf::from(custom);
    }
    let _ = appdirs::ensure_dirs();
    appdirs::data_dir().join("books.db")
}

/// A trimmed optional text field: blank means "not set", not `Some("")`.
fn optional(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}
