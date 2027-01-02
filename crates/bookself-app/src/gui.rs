//! The window: the company and its ledgers on the left, the trial balance in the
//! middle, a small "add ledger" form underneath.
//!
//! Nothing here does arithmetic on money: every figure comes from `bookself-core`,
//! and every label comes from [`crate::i18n`], so the window is a view over the
//! engine rather than a second implementation of it.

use crate::bank::Bank;
use crate::books;
use crate::clarifyview::ClarifyView;
use crate::coaview::ChartView;
use crate::count::Count;
use crate::diagnostics;
use crate::documents::{DocRequest, Documents};
use crate::drill::Target;
use crate::editlogview::EditLogView;
use crate::entry::Entry;
use crate::exceptionsview::ExceptionsView;
use crate::exchange::Exchange;
use crate::fonts;
use crate::i18n::{Key, Lang};
use crate::items::Items;
use crate::keys::{self, Action};
use crate::masters::Masters;
use crate::nav;
use crate::pricelist::PriceList;
use crate::recurring::Recurring;
use crate::reportview::ReportView;
use crate::returns::Returns;
use crate::safety::{self, Safety};
use crate::settings::Settings;
use crate::shop::Shop;
use crate::theme::Theme;
use crate::update::{self, Popup, Updates};
use crate::vouchers::Vouchers;
use crate::wizard::Wizard;
use bookself_core::models::{Company, Group, Ledger, VoucherType};
use bookself_core::reports::{Snapshot, TrialBalance};
use bookself_core::users::{self, Need, Role, User};
use bookself_core::{
    appdirs, backup, company, dates, db, integrity, ledger, money, reports, voucher, CompanyOptions,
};
use eframe::egui;
use rusqlite::Connection;
use std::path::PathBuf;

/// The size the window asks for, in egui points, before the monitor is known.
const DEFAULT_WIDTH: f32 = 1040.0;
const DEFAULT_HEIGHT: f32 = 720.0;

/// The smallest window that still shows the bar and a table. Below this a window cannot be
/// dragged back into shape, so no screen size is allowed to shrink it further.
const MIN_WIDTH: f32 = 760.0;
const MIN_HEIGHT: f32 = 520.0;

/// Logo A (the navy tile) as raw 256x256 RGBA for the window icon, shipped beside
/// the code so no image decoder joins the app just to draw its title bar.
const WINDOW_ICON_RGBA: &[u8] = include_bytes!("../../../assets/window-icon.rgba");

/// Open the window. Called by the `bookself` binary.
pub fn run() -> Result<(), eframe::Error> {
    // First thing: an update that has just happened left its old program beside the new one,
    // and this run can finally delete it (m107).
    update::clean_up();
    // Before the window: a crash while the window is opening deserves a note too.
    diagnostics::install_hook();
    let window_icon = egui::IconData {
        rgba: WINDOW_ICON_RGBA.to_vec(),
        width: 256,
        height: 256,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([DEFAULT_WIDTH, DEFAULT_HEIGHT])
            .with_min_inner_size([MIN_WIDTH, MIN_HEIGHT])
            .with_icon(window_icon),
        // Centred on the primary monitor, in the middle of the screen: a window that opens
        // at the seam between two monitors is a window half on each, which is what a shop
        // with two screens used to get.
        centered: true,
        ..Default::default()
    };
    let title = Lang::default().t(Key::AppName);
    eframe::run_native(
        title,
        options,
        Box::new(|cc| {
            // Before the first frame: a font installed later would re-lay out every label.
            let font = fonts::install(&cc.egui_ctx);
            Ok(Box::new(Books::start(font)))
        }),
    )
}

/// Which of the two screens the middle panel is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    /// The dashboard: today's sales, cash and bank, receivables and payables, and the
    /// exceptions the doctor is worried about.
    Dashboard,
    /// The trial balance and the ledger list: what the books say.
    Books,
    /// The chart of accounts: the tree of groups with their ledgers, which is where a
    /// shopkeeper checks what is filed under what.
    Chart,
    /// The voucher form: what you are about to put in them.
    Entry,
    /// The voucher list: what is already in them, and the cancel box.
    Vouchers,
    /// The reports: what the books add up to, and the export buttons.
    Reports,
    /// The returns: one month of GSTR-1 and GSTR-3B, as files to upload.
    Returns,
    /// The bank statement: read a file, match it against one ledger, list the three sides.
    Bank,
    /// Backups, restore and "check my books".
    Safety,
    /// Import / export: the two documents that carry a shop from one machine to another,
    /// side by side, with a check before either of them comes in.
    Exchange,
    /// The clarification worksheet: which vouchers have been looked at against the paper, and
    /// which are still to check. A mark changes no figure.
    Clarify,
    /// The doctor's findings as a list: one row per hole, filtered by kind, each one a door
    /// onto the day or the account it is about.
    Exceptions,
    /// The edit log: what changed in the books, when, and by what.
    EditLog,
    /// Where the files are, what version this is, and the crash logs.
    Settings,
    /// The ledger masters: create, edit and delete a ledger.
    Masters,
    /// The item master, and what the stock book says is on the shelf.
    Items,
    /// The vouchers that come round again: the templates, and the button that posts them.
    Recurring,
    /// The orders and the delivery challans: goods on a paper, no money in the books.
    Documents,
    /// The physical count: the shelf as counted against the shelf as booked, posted as
    /// one stock journal of the differences.
    Count,
    /// The price list: cost, the last rates charged, and a suggested price, read off
    /// the books rather than typed and maintained by hand.
    PriceList,
    /// The shop's own details, the ones that print on a bill.
    Shop,
}

impl Screen {
    /// Every screen, in the order the bar draws them -- the voucher form beside the list it
    /// feeds -- which is the order the "go to" list shows and the order `Ctrl+1` .. counts in.
    pub(crate) const ALL: [Screen; 21] = [
        Screen::Dashboard,
        Screen::Books,
        Screen::Chart,
        Screen::Masters,
        Screen::Items,
        Screen::Recurring,
        Screen::Documents,
        Screen::Shop,
        Screen::Entry,
        Screen::Vouchers,
        Screen::Reports,
        Screen::Returns,
        Screen::Bank,
        Screen::Safety,
        Screen::Exchange,
        Screen::Clarify,
        Screen::Exceptions,
        Screen::EditLog,
        Screen::Settings,
        Screen::Count,
        Screen::PriceList,
    ];
}

/// The bar's own state, kept between frames because a menu has to survive the pointer
/// travelling from the button into the list under it.
#[derive(Default)]
struct NavBar {
    /// The open menu, as an index into [`nav::BAR`].
    open: Option<usize>,
    /// The button the pointer started resting on, and the moment it got there. The menu opens
    /// when the rest has lasted [`nav::DWELL`], so crossing the bar opens nothing.
    resting: Option<(usize, f64)>,
    /// The box the open menu drew in the last frame. The pointer is allowed to be in either
    /// the button or the menu; anywhere else shuts it.
    menu: Option<egui::Rect>,
}

/// Where the chosen language is remembered, beside the window size.
const LANG_KEY: &str = "lang";

/// Where the window's light/dark choice is remembered (m105), beside the language.
const THEME_KEY: &str = "theme";

/// Where the window's type size is remembered (m104), beside the language and the size of the
/// window itself. A shop that moves its books to another machine takes its type size with it,
/// which is what remembering it in the books file buys over remembering it on the machine.
const ZOOM_KEY: &str = "zoom";

/// The smallest and largest the type may be made, as a factor of the size it was laid out for.
///
/// Below three quarters the figures stop being readable at the width the tables give them, and
/// above double a table on a 1366-wide laptop starts to wrap into two lines per row, which is
/// worse than the problem the shop was trying to fix.
const MIN_ZOOM: f32 = 0.75;
const MAX_ZOOM: f32 = 2.0;

/// One press of a zoom chord moves the type by this much: `Ctrl +` five times is half as large
/// again, which is a step a person can feel without overshooting.
const ZOOM_STEP: f32 = 10.0;

pub struct Books {
    lang: Lang,
    /// Light, dark, or whatever this PC is set to (m105), kept with the books.
    theme: Theme,
    /// The Devanagari font the window borrowed from the machine, if it found one.
    font: Option<PathBuf>,
    conn: Option<Connection>,
    path: PathBuf,
    companies: Vec<Company>,
    current: Option<Company>,
    ledgers: Vec<Ledger>,
    groups: Vec<Group>,
    group: String,
    trial_balance: Option<TrialBalance>,
    /// Show the trial balance rolled up to its groups instead of ledger by ledger.
    group_view: bool,
    /// The dashboard figures, refreshed by `reload` so the screen never queries per frame.
    snapshot: Option<Snapshot>,
    /// The doctor's checks, run with the same reload.
    exceptions: Option<integrity::DoctorReport>,
    /// Sales posted today, in paise.
    today_sales: i64,
    wizard: Wizard,
    masters: Masters,
    items: Items,
    recurring: Recurring,
    documents: Documents,
    count: Count,
    pricelist: PriceList,
    shop: Shop,
    new_ledger: String,
    status: String,
    screen: Screen,
    /// The bar across the top: which menu is open, and where the pointer is resting.
    nav: NavBar,
    entry: Entry,
    vouchers: Vouchers,
    reports: ReportView,
    chart: ChartView,
    returns: Returns,
    bank: Bank,
    safety: Safety,
    exchange: Exchange,
    clarify: ClarifyView,
    exception_view: ExceptionsView,
    /// The "go to" list, open while `show_goto` is set.
    goto: keys::Palette,
    show_goto: bool,
    edit_log: EditLogView,
    /// Who is signed in. `None` means nobody: the window asks before it draws anything else.
    session: Option<User>,
    login: Login,
    people: People,
    settings: Settings,
    show_help: bool,
    /// The window remembers its size in the books file, like everything else.
    window: WindowSize,
    /// The window's type size, as a factor of the size it was laid out for (m104).
    zoom: f32,
    /// Is there a newer Bookself, does this shop want the window to ask, and how far has the
    /// download it asked for got (m106, m107).
    updates: Updates,
    /// The answer the check thread has not handed over yet.
    update_rx: Option<std::sync::mpsc::Receiver<update::Outcome>>,
    /// Set when the shop pressed "Check now", so the next frame asks even with the automatic
    /// check switched off.
    update_now: bool,
    /// What the download thread has said so far (m107).
    install_rx: Option<std::sync::mpsc::Receiver<update::Word>>,
    /// Set by the top bar or the Settings row. Neither of them holds the window handle the
    /// download thread needs to wake the window when it has something to say.
    install_wanted: bool,
    /// The popup's own clock, and whether the shop has asked it to wait (m110).
    popup: Popup,
    /// What the release says about itself, once its notes have come back (m110).
    notes: Option<Vec<String>>,
    /// The answer the notes thread has not handed over yet.
    notes_rx: Option<std::sync::mpsc::Receiver<Option<Vec<String>>>>,
    /// Which version's notes were asked for, in which language: one release is asked about
    /// once, and asked again only when the window's language changes (m110).
    notes_for: Option<String>,
    /// The version whose download this run started by itself. A failure is not retried on every
    /// frame -- a shop's line does not need a bar that keeps starting again (m110).
    auto_started: Option<String>,
    /// True once the window has been cut down to the monitor it opened on. Only the first
    /// frame can know the monitor, and the shopkeeper's own dragging must win afterwards.
    fitted: bool,
}

impl Books {
    /// The window on a books file, without a frame and without asking the environment.
    ///
    /// `start` below is this with [`database_path`], so what `tests/window.rs` drives is
    /// the same app the shop runs, not a stand-in for it: the harness only supplies the
    /// context and the events.
    pub fn open(path: PathBuf, font: Option<PathBuf>) -> Self {
        let lang = Lang::default();
        let mut books = Self {
            lang,
            theme: Theme::System,
            font,
            conn: None,
            path,
            companies: Vec::new(),
            current: None,
            ledgers: Vec::new(),
            groups: Vec::new(),
            group: String::new(),
            trial_balance: None,
            group_view: false,
            snapshot: None,
            exceptions: None,
            today_sales: 0,
            wizard: Wizard::new(),
            masters: Masters::new(),
            items: Items::new(),
            recurring: Recurring::new(),
            documents: Documents::new(),
            count: Count::new(),
            pricelist: PriceList::new(),
            shop: Shop::new(),
            new_ledger: String::new(),
            status: lang.t(Key::StatusReady).to_string(),
            screen: Screen::Dashboard,
            nav: NavBar::default(),
            entry: Entry::new(),
            vouchers: Vouchers::new(),
            reports: ReportView::new(),
            chart: ChartView::new(),
            returns: Returns::new(),
            bank: Bank::new(),
            safety: Safety::new(),
            exchange: Exchange::new(),
            clarify: ClarifyView::new(),
            exception_view: ExceptionsView::new(),
            goto: keys::Palette::new(),
            show_goto: false,
            edit_log: EditLogView::new(),
            session: None,
            login: Login::new(),
            people: People::new(),
            settings: Settings::new(),
            show_help: false,
            window: WindowSize::default(),
            zoom: 1.0,
            updates: Updates::default(),
            update_rx: None,
            update_now: false,
            install_rx: None,
            install_wanted: false,
            popup: Popup::default(),
            notes: None,
            notes_rx: None,
            notes_for: None,
            auto_started: None,
            fitted: false,
        };
        match db::init(&books.path) {
            Ok(conn) => {
                books.conn = Some(conn);
                books.auto_backup();
                if let Some(conn) = books.conn.as_ref() {
                    books.window.wanted = stored_window(conn);
                }
                books.load_language();
                books.load_theme();
                books.load_update();
                books.reload();
            }
            Err(error) => books.status = error.to_string(),
        }
        books
    }

    /// The window the desktop binary runs: the same app, told where the books are by the
    /// environment (`BOOKSELF_DB`, else the app data folder).
    fn start(font: Option<PathBuf>) -> Self {
        Self::open(database_path(), font)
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
        self.chart.invalidate();
        self.exchange.invalidate();
        self.clarify.invalidate();
        self.exception_view.invalidate();
        self.items.invalidate();
        self.documents.invalidate();
        self.count.invalidate();
        self.pricelist.invalidate();
        self.shop.invalidate();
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

        // The dashboard reads what the engine already knows: the snapshot, the doctor,
        // and the day's sales. One reload, no query per frame.
        match reports::snapshot(conn, &company) {
            Ok(snapshot) => self.snapshot = Some(snapshot),
            Err(error) => {
                self.snapshot = None;
                self.status = error.to_string();
            }
        }
        match integrity::doctor(conn, Some(company.id)) {
            Ok(report) => self.exceptions = Some(report),
            Err(error) => {
                self.exceptions = None;
                self.status = error.to_string();
            }
        }
        let today = dates::today();
        let filter = voucher::VoucherFilter {
            kind: Some(VoucherType::Sale),
            date_from: Some(today.as_str()),
            date_to: Some(today.as_str()),
            limit: None,
            include_cancelled: false,
        };
        self.today_sales = voucher::summaries(conn, company.id, &filter)
            .map(|rows| books::live_total(&rows))
            .unwrap_or(0);
    }

    fn create_company(&mut self, name: String, options: CompanyOptions) {
        let result = match self.conn.as_ref() {
            Some(conn) => company::create(conn, &name, &options),
            None => return,
        };
        match result {
            Ok(company) => {
                self.status = format!("{} {}", self.lang.t(Key::MsgCompanyCreated), company.name);
                self.current = Some(company);
                self.wizard = Wizard::new();
                self.masters.invalidate();
                self.reload();
            }
            Err(error) => self.wizard.say(error.to_string()),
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

    /// The bottom line: what just happened, and which file it happened in.
    ///
    /// The file is cut to its own name, with the whole path on hover, and the version sits at
    /// the right edge. A books file three folders deep used to push the message -- the part a
    /// shopkeeper actually reads -- off the line.
    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(self.status.as_str());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(format!("v{}", env!("CARGO_PKG_VERSION")));
                ui.separator();
                let name = self
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| self.path.display().to_string());
                ui.label(name)
                    .on_hover_text(self.path.display().to_string());
            });
        });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let mut switch = false;
        let mut show_people = false;
        let mut update_clicked = false;
        ui.horizontal(|ui| {
            // The window's own name is a wordmark, not a heading. It used to be a heading, and
            // every screen draws its own heading directly under it -- two headings of the same
            // size stacked read as a mistake, and the one a shopkeeper needs to find is the
            // screen's, not the program's (m104).
            ui.label(
                egui::RichText::new(lang.t(Key::AppName))
                    .strong()
                    .size(15.0),
            );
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
            if let Some(session) = self.session.as_ref() {
                ui.separator();
                ui.label(format!("{} ({})", session.name, lang.role(session.role)));
                if ui.button(lang.t(Key::ActionSwitchUser)).clicked() {
                    switch = true;
                }
                if session.may(Need::Users) && ui.button(lang.t(Key::ActionPeople)).clicked() {
                    show_people = true;
                }
            }
            // A newer Bookself says so here, once, in the corner: a button that is easy to
            // ignore and impossible to miss (m106).
            if let Some(newest) = self.updates.notice.available.as_ref() {
                ui.separator();
                // The same button is the progress bar while the file is coming down (m107), and
                // the restart once the file is here and checked (m110): one place to look, and
                // the words say which of the three things a press will do.
                let label = if self.updates.install.ready.is_some() {
                    format!("{} {}", lang.t(Key::ActionUpdateRestart), newest)
                } else if let (true, Some(share)) =
                    (self.updates.install.busy, self.updates.install.percent())
                {
                    format!("{} {share}%", lang.t(Key::ActionUpdate))
                } else {
                    format!("{} {}", lang.t(Key::ActionUpdate), newest)
                };
                ui.add_enabled_ui(!self.updates.install.busy, |ui| {
                    if ui.button(label).clicked() {
                        update_clicked = true;
                    }
                });
            }
        });
        if update_clicked {
            // The window handle is not here, and the download thread needs it to wake the
            // window. The press is remembered and acted on in `update`, which has one.
            self.install_wanted = true;
        }
        if switch {
            self.sign_out();
        }
        if show_people {
            self.people.open = true;
        }
    }

    /// The bar across the top: eight buttons, four of them menus.
    ///
    /// Which screen sits under which button is [`nav::BAR`], not this function -- nothing here
    /// knows what a screen is called, and nothing here decides where one lives. The menu opens
    /// when the pointer rests on its button for [`nav::DWELL`] and shuts when the pointer
    /// leaves it, which is the whole of the interaction: there is nothing to click to open.
    ///
    /// It stays open while the pointer is on the button or inside the list, and shuts when it
    /// is anywhere else, or on Escape. With no pointer at all -- a keyboard, or a harness
    /// driving the window -- nothing shuts it, because nothing has moved away.
    fn nav_bar(&mut self, ui: &mut egui::Ui) {
        if self.companies.is_empty() {
            return;
        }
        let lang = self.lang;
        let now = ui.input(|input| input.time);
        let pointer = ui.input(|input| input.pointer.hover_pos());
        // Where the open menu hangs, as drawn this frame; and what a press chose.
        let mut anchor: Option<egui::Rect> = None;
        let mut chosen: Option<nav::Item> = None;

        ui.horizontal(|ui| {
            for (index, group) in nav::BAR.iter().enumerate() {
                let mut text = lang.t(group.title).to_string();
                if group.is_menu() {
                    // The arrow is the promise that this button opens a list and does not go
                    // anywhere by itself.
                    text.push_str(nav::ARROW);
                }
                let response = ui.selectable_label(group.holds(self.screen), text);
                if !group.is_menu() {
                    if response.clicked() {
                        chosen = group.items.first().copied();
                    }
                    continue;
                }
                // Where the pointer rests, and since when.
                match self.nav.resting {
                    Some((resting, since)) if resting == index => {
                        if response.hovered() && now - since >= nav::DWELL {
                            self.nav.open = Some(index);
                        }
                    }
                    _ => {
                        if response.hovered() {
                            self.nav.resting = Some((index, now));
                        }
                    }
                }
                if self.nav.open == Some(index) {
                    anchor = Some(response.rect);
                }
                // Off the button, and its menu is not the open one: the rest is over.
                if !response.hovered()
                    && self.nav.open != Some(index)
                    && self.nav.resting.map(|(resting, _)| resting) == Some(index)
                {
                    self.nav.resting = None;
                }
            }
        });

        if self.nav.open.is_some() {
            let near_button = matches!((anchor, pointer), (Some(rect), Some(at)) if rect.expand(4.0).contains(at));
            let in_menu =
                matches!((self.nav.menu, pointer), (Some(rect), Some(at)) if rect.contains(at));
            let escaped = ui.input(|input| input.key_pressed(egui::Key::Escape));
            let moved_away = anchor.is_some() && pointer.is_some() && !near_button && !in_menu;
            if escaped || moved_away {
                self.shut_nav();
                anchor = None;
            }
        }

        if let (Some(index), Some(rect)) = (self.nav.open, anchor) {
            let group = &nav::BAR[index];
            let screen = self.screen;
            let kind = self.entry.kind();
            let mut picked: Option<nav::Item> = None;
            let area = egui::Area::new(egui::Id::new(("nav-menu", index)))
                .order(egui::Order::Foreground)
                .fixed_pos(egui::pos2(rect.left(), rect.bottom() + 2.0))
                .show(ui.ctx(), |ui| {
                    egui::Frame::menu(ui.style()).show(ui, |ui| {
                        ui.set_min_width(nav::MENU_WIDTH);
                        for item in group.items {
                            if ui
                                .selectable_label(item.is_here(screen, kind), item.label(lang))
                                .clicked()
                            {
                                picked = Some(*item);
                            }
                        }
                    });
                });
            self.nav.menu = Some(area.response.rect);
            if let Some(item) = picked {
                self.go(item);
                self.shut_nav();
            }
        }

        if let Some(item) = chosen {
            self.go(item);
        }
    }

    /// Shut the open menu and forget the rest that opened it.
    fn shut_nav(&mut self) {
        self.nav.open = None;
        self.nav.resting = None;
        self.nav.menu = None;
    }

    /// Go where a button or a row says: a screen, or the entry form set to one voucher kind.
    ///
    /// Every screen switch in the bar comes through here, so a screen that has to be told to
    /// read the books again is told once, in one place, and cannot be forgotten by a new
    /// button.
    fn go(&mut self, item: nav::Item) {
        match item {
            nav::Item::Screen(screen) => self.open_screen(screen),
            nav::Item::Kind(kind) => {
                self.entry.set_kind(kind);
                self.screen = Screen::Entry;
            }
        }
    }

    /// Show a screen, and tell the ones that cache what they read from the books to read it
    /// again. A screen not named here keeps what it had, which is why it is a `match` and not
    /// an `if`: adding a screen to `Screen::ALL` without a home on the bar fails
    /// `nav::tests` rather than quietly never refreshing.
    fn open_screen(&mut self, screen: Screen) {
        self.screen = screen;
        match screen {
            Screen::Chart => self.chart.invalidate(),
            Screen::Masters => self.masters.invalidate(),
            Screen::Items => self.items.invalidate(),
            Screen::Recurring => self.recurring.invalidate(),
            Screen::Documents => self.documents.invalidate(),
            Screen::Count => self.count.invalidate(),
            Screen::PriceList => self.pricelist.invalidate(),
            Screen::Shop => self.shop.invalidate(),
            Screen::Exchange => self.exchange.invalidate(),
            Screen::Clarify => self.clarify.invalidate(),
            Screen::Exceptions => self.exception_view.invalidate(),
            _ => {}
        }
    }

    /// Keyboard: the map in `keys` decides what a chord means, and this turns the answer
    /// into something the window does. Nothing here writes to the books.
    ///
    /// The whole of it is one table (`keys::MAP`), which is also what the help window draws --
    /// so a chord on screen is a chord that is wired.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        // Read the frame once: which of the keys the map listens for went down, with what
        // modifiers, and what the map says that means.
        let mut actions = Vec::new();
        ctx.input(|input| {
            let mods = keys::Mods::of(
                input.modifiers.command || input.modifiers.ctrl,
                input.modifiers.alt,
            );
            for key in keys::PROBED {
                if input.key_pressed(key) {
                    if let Some(action) = keys::action(mods, key) {
                        actions.push(action);
                    }
                }
            }
        });

        // While the "go to" list is open it owns the arrows and the Enter, because that is
        // what a list of screens is for.
        if self.show_goto {
            let (up, down, enter) = ctx.input(|input| {
                (
                    input.key_pressed(egui::Key::ArrowUp),
                    input.key_pressed(egui::Key::ArrowDown),
                    input.key_pressed(egui::Key::Enter),
                )
            });
            if up {
                self.goto.move_by(-1, self.lang);
            }
            if down {
                self.goto.move_by(1, self.lang);
            }
            if enter {
                if let Some(screen) = self.goto.chosen_screen(self.lang) {
                    self.screen = screen;
                    self.show_goto = false;
                }
            }
        }

        for action in actions {
            match action {
                Action::ToggleHelp => self.show_help = !self.show_help,
                Action::Close => {
                    self.show_help = false;
                    self.show_goto = false;
                }
                Action::OpenGoTo => {
                    self.show_goto = !self.show_goto;
                    self.goto.reset();
                }
                Action::Screen(screen) => self.screen = screen,
                // Maximise on the screen the window is on, or put it back. This is the way
                // out of a window stuck half on the seam between two monitors.
                Action::FillScreen => {
                    let filled = ctx
                        .input(|input| input.viewport().maximized)
                        .unwrap_or(false);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!filled));
                }
                // The type size (m104). One setting for the whole window, remembered with
                // the books beside the language.
                Action::Zoom(step) => self.zoom_by(step, ctx),
                Action::NewVoucher => self.screen = Screen::Entry,
                // The voucher form asks the same table itself: posting needs the form's own
                // state, which the window does not hold.
                Action::Post => {}
            }
        }
    }

    /// What the shop has said about updates, and when the window last asked (m106).
    fn load_update(&mut self) {
        let Some(conn) = self.conn.as_ref() else {
            return;
        };
        let automatic = db::meta_get(conn, update::KEY_AUTOMATIC).ok().flatten();
        self.updates.notice.automatic = update::automatic_from(automatic.as_deref());
        self.updates.notice.checked_at = db::meta_get(conn, update::KEY_CHECKED_AT)
            .ok()
            .flatten()
            .and_then(|text| text.trim().parse::<i64>().ok())
            .unwrap_or(0);
        let just_updated = db::meta_get(conn, update::KEY_JUST_UPDATED)
            .ok()
            .flatten()
            .unwrap_or_default();
        let just_updated = just_updated.trim().to_string();
        if just_updated == update::CURRENT {
            // This run is the new version the last run put in place: say so once, then forget
            // it, so the sentence belongs to the update and not to every start after it.
            self.updates.notice.updated_to = Some(just_updated);
            let _ = db::meta_set(conn, update::KEY_JUST_UPDATED, "");
        }
    }

    /// Keep the shop's answer about automatic checks, and put it on at once.
    fn set_update_automatic(&mut self, automatic: bool) {
        self.updates.notice.automatic = automatic;
        if let Some(conn) = self.conn.as_ref() {
            let _ = db::meta_set(
                conn,
                update::KEY_AUTOMATIC,
                if automatic { "on" } else { "off" },
            );
        }
    }

    /// Ask GitHub, on a thread of its own.
    ///
    /// The counter window must never freeze waiting for an answer that may not come: a shop with
    /// no internet would sit staring at a hang until `curl` gave up. The thread wakes the window
    /// when it has the answer, and the answer is read on the next frame.
    fn start_update_check(&mut self, ctx: &egui::Context) {
        if self.updates.notice.checking {
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let outcome = update::check();
            let _ = send.send(outcome);
            // The window sleeps between frames; this is what wakes it to read the answer.
            wake.request_repaint();
        });
        self.update_rx = Some(receive);
        self.updates.notice.checking = true;
        self.updates.notice.unreachable = false;
    }

    /// Read what the check thread said, if it has said anything (m106).
    fn poll_update(&mut self) {
        let outcome = match self.update_rx.as_ref().map(|receive| receive.try_recv()) {
            Some(Ok(outcome)) => outcome,
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => return,
            // The thread died without an answer -- a panic in a build without a panic hook, or
            // the process tearing down. Either way the window stops saying "asking".
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => update::Outcome::Unreachable,
        };
        self.update_rx = None;
        let now = update::now_seconds();
        self.updates.notice.settled(outcome, now);
        if let Some(conn) = self.conn.as_ref() {
            let _ = db::meta_set(conn, update::KEY_CHECKED_AT, &now.to_string());
        }
    }

    /// Fetch the new version, on a thread of its own (m107).
    ///
    /// A download is a minute of waiting on a shop's line, and the counter must stay usable
    /// while it happens: the thread reports through the channel and wakes the window, and the
    /// bytes on disk are what the progress line counts.
    fn start_update_install(&mut self, ctx: &egui::Context) {
        let Some(version) = self.updates.notice.available.clone() else {
            return;
        };
        if self.updates.install.busy {
            return;
        }
        self.updates.install.start();
        let folder = update::staging_dir();
        let (send, receive) = std::sync::mpsc::channel();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let mut tell = |word: update::Word| {
                let _ = send.send(word);
                wake.request_repaint();
            };
            match update::download(&version, &folder, &mut tell) {
                Ok(path) => tell(update::Word::Verified(path)),
                Err(failure) => tell(update::Word::Failed(failure)),
            }
        });
        self.install_rx = Some(receive);
    }

    /// Read what the download thread has said, if it has said anything (m107).
    ///
    /// Nothing is installed from here any more (m110): a checked file waits for the popup's
    /// clock or for a press, so this reads a word and writes it down, and the window handle
    /// stays with the two places that actually restart the shop.
    fn poll_install(&mut self) {
        let word = match self.install_rx.as_ref().map(|receive| receive.try_recv()) {
            Some(Ok(word)) => word,
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => return,
            // The thread died without a word: the shop is told the download failed rather than
            // watching a bar that never moves again.
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                update::Word::Failed(update::Failure::Unreachable)
            }
        };
        match word {
            update::Word::Progress { got, total } => self.updates.install.progress(got, total),
            update::Word::Failed(failure) => {
                self.updates.install.failed(failure);
                self.install_rx = None;
            }
            update::Word::Verified(path) => {
                // Checked, and then left alone until the popup's clock runs out or the shop
                // presses Restart (m110). Swapping the instant the last byte lands would close
                // a window in the middle of a bill, which is the one thing an update must not
                // do to a counter.
                self.updates.install.verified(path);
                self.install_rx = None;
            }
        }
    }

    /// Put the checked file where Bookself starts from, note it for the next run, and start
    /// that run. The window closes itself the moment the new copy is up: two windows on one
    /// books file would be two counters.
    fn take_the_new_one(&mut self, ctx: &egui::Context, checked: &std::path::Path) {
        if !update::installed_copy() {
            // A `cargo run` build lives under `target\`. Replacing that file would break the
            // next build and change nothing the shop ever starts, so the download is checked
            // and named and then left alone -- and the clock stops, because there is nothing
            // for it to restart into.
            self.popup.wait();
            self.status = format!(
                "{} ({})",
                self.lang.t(Key::MsgUpdateTestBuild),
                checked.display()
            );
            return;
        }
        let exe = match update::swap(checked) {
            Ok(exe) => exe,
            Err(error) => {
                self.updates
                    .install
                    .failed(update::Failure::Local(error.to_string()));
                return;
            }
        };
        if let Some(conn) = self.conn.as_ref() {
            let version = self.updates.notice.available.clone().unwrap_or_default();
            let _ = db::meta_set(conn, update::KEY_JUST_UPDATED, &version);
        }
        match std::process::Command::new(&exe).spawn() {
            Ok(_) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(error) => self
                .updates
                .install
                .failed(update::Failure::Local(error.to_string())),
        }
    }

    /// Start the download the shop did not have to ask for (m110).
    ///
    /// The version is known, the shop wants to hear about new ones, and a file that is not
    /// already in hand comes down in the background while the counter keeps working -- the way
    /// an editor does it. A failure waits for a press instead of trying again on every frame,
    /// and the same version is only started by itself once per run.
    fn start_automatic_download(&mut self, ctx: &egui::Context) {
        if !self.updates.notice.automatic {
            return;
        }
        let Some(version) = self.updates.notice.available.clone() else {
            return;
        };
        if self.updates.install.busy || self.updates.install.ready.is_some() {
            return;
        }
        if self.updates.install.failed.is_some() {
            return;
        }
        if self.auto_started.as_deref() == Some(version.as_str()) {
            return;
        }
        self.auto_started = Some(version);
        self.start_update_install(ctx);
    }

    /// Ask the release what it changed, on a thread of its own (m110).
    ///
    /// One small file beside the program, so the popup can say what is coming instead of only
    /// which number it is. A release that published no notes leaves the popup with the version
    /// alone, which is still true and still enough to press Restart on.
    fn start_notes_fetch(&mut self, ctx: &egui::Context) {
        let Some(version) = self.updates.notice.available.clone() else {
            return;
        };
        if self.notes_rx.is_some() {
            return;
        }
        let wanted = format!("{version}:{}", self.lang.code());
        if self.notes_for.as_deref() == Some(wanted.as_str()) {
            return;
        }
        self.notes_for = Some(wanted);
        self.notes = None;
        let (send, receive) = std::sync::mpsc::channel();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let lines = update::notes(&version);
            let _ = send.send(lines);
            wake.request_repaint();
        });
        self.notes_rx = Some(receive);
    }

    /// Read what the notes thread said, if it has said anything (m110).
    fn poll_notes(&mut self) {
        let Some(receive) = self.notes_rx.as_ref() else {
            return;
        };
        match receive.try_recv() {
            Ok(lines) => {
                self.notes = lines;
                self.notes_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            // The thread died without an answer: the popup shows the version and no notes.
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.notes_rx = None,
        }
    }

    /// The popup: what is new, how far the file has come, and the two answers a shop has time
    /// for (m110).
    ///
    /// It is a window and not a modal box on purpose: a shopkeeper half way through a bill can
    /// read it, press Later, and finish the bill. The countdown in `restart_when_due` is what
    /// makes "by itself" true without making it rude.
    fn update_window(&mut self, ctx: &egui::Context) {
        if self.popup.later {
            return;
        }
        let Some(version) = self.updates.notice.available.clone() else {
            return;
        };
        let lang = self.lang;
        let now = ctx.input(|input| input.time);
        let mut open = true;
        let mut restart_now = false;
        let mut later = false;
        let mut retry = false;
        let mut page = false;
        egui::Window::new(format!("{} {version}", lang.t(Key::HeadingUpdate)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 80.0))
            .default_width(430.0)
            .show(ctx, |ui| {
                ui.label(lang.t(Key::MsgUpdateAvailable));
                if let Some(lines) = self.notes.as_ref() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(lang.t(Key::MsgUpdateWhatsNew)).strong());
                    for line in lines {
                        ui.label(format!("- {line}"));
                    }
                }
                ui.add_space(6.0);
                if let Some(failure) = self.updates.install.failed.as_ref() {
                    ui.label(failure_text(failure, lang));
                    ui.horizontal(|ui| {
                        if ui.button(lang.t(Key::ActionUpdateRetry)).clicked() {
                            retry = true;
                        }
                        if ui.button(lang.t(Key::ActionUpdatePage)).clicked() {
                            page = true;
                        }
                    });
                } else if self.updates.install.ready.is_some() {
                    ui.label(lang.t(Key::MsgUpdateReady));
                    if let Some(left) = self.popup.left(now) {
                        ui.label(lang.restarting_in(left));
                    }
                    ui.horizontal(|ui| {
                        if ui.button(lang.t(Key::ActionUpdateRestart)).clicked() {
                            restart_now = true;
                        }
                        if ui.button(lang.t(Key::ActionUpdateLater)).clicked() {
                            later = true;
                        }
                    });
                    ui.label(lang.t(Key::MsgUpdateKeepWork));
                } else {
                    // Coming down, or about to: the bar is the same place either way, so the
                    // window does not jump about between two shapes.
                    let share = self
                        .updates
                        .install
                        .percent()
                        .map(|share| share as f32 / 100.0)
                        .unwrap_or(0.0);
                    let bar = if self.updates.install.busy {
                        egui::ProgressBar::new(share).show_percentage()
                    } else {
                        egui::ProgressBar::new(0.0).animate(true)
                    };
                    ui.add(bar.desired_width(380.0));
                    if self.updates.install.busy {
                        // Bytes on disk, not a promise: the bar and the number come from the
                        // same reading of the file.
                        ui.label(format!(
                            "{} {}",
                            lang.t(Key::MsgUpdateDownloading),
                            self.updates.install.so_far()
                        ));
                    }
                }
            });
        if !open || later {
            // The shop wants to finish the day first. The next start checks again at once
            // rather than a day later, so "later" means the next coffee break and not tomorrow.
            self.popup.wait();
            if let Some(conn) = self.conn.as_ref() {
                let _ = db::meta_set(conn, update::KEY_CHECKED_AT, "0");
            }
        }
        if restart_now {
            if let Some(path) = self.updates.install.ready.clone() {
                self.popup.restart_at = None;
                self.take_the_new_one(ctx, &path);
            }
        }
        if retry {
            // Back to nothing known: the same version is asked for again, and the press is
            // what starts it, not the frame loop.
            self.updates.install = update::Install::default();
            self.auto_started = None;
            self.install_wanted = true;
        }
        if page {
            if let Err(error) = update::open_release_page() {
                self.status = error.to_string();
            }
        }
    }

    /// The clock: once the file is checked, the window replaces itself in a few seconds unless
    /// the shop has said later (m110).
    ///
    /// Nothing here runs for a download still in flight or for a failure -- a countdown over a
    /// bar that is still moving would restart the shop into the version it already has.
    fn restart_when_due(&mut self, ctx: &egui::Context) {
        if self.updates.install.ready.is_none()
            || self.popup.later
            || self.updates.install.failed.is_some()
        {
            // Nothing to restart into, the shop said later, or the last try was refused by this
            // computer: in all three the clock stops rather than ticks towards a dead end.
            self.popup.restart_at = None;
            return;
        }
        let now = ctx.input(|input| input.time);
        if self.popup.restart_at.is_none() {
            self.popup.start(now);
        }
        // The window sleeps between frames: the last seconds are asked for one frame at a time,
        // so the number on the screen is the number that is left.
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
        if !self.popup.due(now) {
            return;
        }
        self.popup.restart_at = None;
        if let Some(path) = self.updates.install.ready.clone() {
            self.take_the_new_one(ctx, &path);
        }
    }

    /// The theme saved with these books, if the file says one this build knows.
    fn load_theme(&mut self) {
        let Some(conn) = self.conn.as_ref() else {
            return;
        };
        let saved = db::meta_get(conn, THEME_KEY).ok().flatten();
        if let Some(theme) = saved.as_deref().and_then(Theme::from_code) {
            self.theme = theme;
        }
    }

    /// Take the theme the Settings screen reports, keep it, and put it on.
    ///
    /// The window is repainted from `self.theme` at the top of every frame, so this only has to
    /// put the choice where the frame will read it -- and write it down, so the next morning
    /// opens in the same colour. A write that fails is not worth a red line: the window has
    /// already changed, and the shop can see that it did.
    fn set_theme(&mut self, theme: Theme) {
        if self.theme == theme {
            return;
        }
        self.theme = theme;
        if let Some(conn) = self.conn.as_ref() {
            let _ = db::meta_set(conn, THEME_KEY, theme.code());
        }
    }

    /// The type size saved with these books, clamped to what the layout can take.
    fn stored_zoom(&self) -> f32 {
        self.conn
            .as_ref()
            .and_then(|conn| db::meta_get(conn, ZOOM_KEY).ok().flatten())
            .and_then(|text| text.trim().parse::<f32>().ok())
            .map(|zoom| zoom.clamp(MIN_ZOOM, MAX_ZOOM))
            .filter(|zoom| zoom.is_finite())
            .unwrap_or(1.0)
    }

    /// Make the type bigger, smaller, or the size it was written for, and keep the choice.
    fn zoom_by(&mut self, step: keys::Zoom, ctx: &egui::Context) {
        let next = zoom_after(self.zoom, step);
        if (next - self.zoom).abs() < f32::EPSILON {
            return;
        }
        self.zoom = next;
        ctx.set_zoom_factor(next);
        if let Some(conn) = self.conn.as_ref() {
            let _ = db::meta_set(conn, ZOOM_KEY, &format!("{next:.2}"));
        }
    }

    /// The language saved with these books, if this machine can draw it.
    ///
    /// A `hi` in `app_meta` on a machine with no Devanagari font is not an error to
    /// shout about: the window stays in English and the reason sits on the status line,
    /// where the Settings screen repeats it next to the switched-off option.
    fn load_language(&mut self) {
        let Some(conn) = self.conn.as_ref() else {
            return;
        };
        let saved = db::meta_get(conn, LANG_KEY).ok().flatten();
        let Some(lang) = saved.as_deref().and_then(Lang::from_code) else {
            return;
        };
        if lang == Lang::En {
            self.lang = lang;
            return;
        }
        if self.font.is_none() {
            self.status = self.lang.t(Key::MsgLanguageNeedsFont).to_string();
            return;
        }
        self.lang = lang;
        self.status = self.lang.t(Key::StatusReady).to_string();
    }

    /// Switch the window's language and remember it with the books.
    fn set_language(&mut self, lang: Lang) {
        if lang == self.lang {
            return;
        }
        if lang != Lang::En && self.font.is_none() {
            self.status = self.lang.t(Key::MsgLanguageNeedsFont).to_string();
            return;
        }
        self.lang = lang;
        // The window changes language whether or not the file takes the note, so the
        // line under it has to say which of the two happened: "Settings saved" over a
        // write that failed is the kind of sentence that makes a shopkeeper stop
        // trusting the rest of them.
        let saved = self
            .conn
            .as_ref()
            .map(|conn| db::meta_set(conn, LANG_KEY, lang.code()).is_ok())
            .unwrap_or(false);
        self.status = if saved {
            lang.t(Key::MsgSettingsSaved).to_string()
        } else {
            lang.t(Key::MsgLanguageNotSaved).to_string()
        };
    }

    /// Keep the window size in `app_meta`, but not on every frame of a drag: one write
    /// at most every couple of seconds, and only when the size actually changed.
    /// The "go to" list: every screen, narrowed by what has been typed, opened by `Ctrl+K`.
    ///
    /// It exists because the bar has nineteen buttons and a keyboard has nine useful digits:
    /// `Ctrl+1` .. open the nine that were there first, and this opens the rest by name, in
    /// whatever language the window is in.
    fn go_to_window(&mut self, ctx: &egui::Context) {
        if !self.show_goto {
            return;
        }
        let lang = self.lang;
        let mut open = true;
        let mut jump: Option<Screen> = None;
        egui::Window::new(lang.t(Key::HeadingGoTo))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.goto.query)
                        .hint_text(lang.t(Key::HintGoTo))
                        .desired_width(280.0),
                );
                let hits = self.goto.filtered(lang);
                let chosen = self.goto.chosen_index(lang);
                if hits.is_empty() {
                    ui.label(lang.t(Key::MsgGoToNothing));
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (index, screen) in hits.iter().enumerate() {
                            if ui
                                .selectable_label(
                                    chosen == Some(index),
                                    lang.t(keys::screen_key(*screen)),
                                )
                                .clicked()
                            {
                                jump = Some(*screen);
                            }
                        }
                    });
            });
        if let Some(screen) = jump {
            self.screen = screen;
            self.show_goto = false;
        }
        if !open {
            self.show_goto = false;
        }
    }

    fn remember_window(&mut self, ctx: &egui::Context) {
        let Some(conn) = self.conn.as_ref() else {
            return;
        };
        // Not while a hand is on the title bar. A window dragged across the seam between two
        // monitors changes size on every frame as the scale factor changes, and writing to the
        // books file in the middle of that is a hitch in the drag itself -- the window catches,
        // then jumps. The size is worth keeping only once the drag has ended.
        if ctx.input(|input| input.pointer.any_down()) {
            return;
        }
        let rect = ctx.input(|input| input.content_rect());
        let size = (rect.width().round() as i32, rect.height().round() as i32);
        if Some(size) == self.window.saved || size.0 < 320 || size.1 < 240 {
            return;
        }
        let due = self
            .window
            .last_write
            .map(|at| at.elapsed().as_secs() >= 2)
            .unwrap_or(true);
        if !due && self.window.saved.is_some() {
            return;
        }
        if db::meta_set(conn, "window_w", &size.0.to_string()).is_ok()
            && db::meta_set(conn, "window_h", &size.1.to_string()).is_ok()
        {
            self.window.saved = Some(size);
            self.window.last_write = Some(std::time::Instant::now());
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
                // The map draws itself from the table the window reads: a chord on this
                // list is a chord that is wired, and neither can be forgotten on its own.
                egui::Grid::new("shortcuts")
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        for line in keys::MAP.iter() {
                            ui.monospace(lang.t(line.keys));
                            ui.label(lang.t(line.what));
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
        // Best effort: a rotation that fails leaves older copies on disk, which is the
        // safe side of that mistake, and the backup itself was already written above.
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
        let request = self.wizard.ui(ui, self.lang);
        if let Some((name, options)) = request {
            self.create_company(name, options);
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

    /// The dashboard: the figures a shopkeeper opens the app to see, then the checks the
    /// doctor is worried about. Both were computed by `reload`.
    fn dashboard(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        // The theme the window is actually drawn in, read once: the two figures below are the
        // ones a shop looks at first, and they have to stand out in either colour (m105).
        let dark = ui.visuals().dark_mode;
        ui.heading(lang.t(Key::NavDashboard));
        ui.add_space(4.0);

        match self.snapshot.clone() {
            Some(snapshot) => {
                // Three to a row, so the figures line up in columns whatever the window is
                // doing. Six cards wrapped to the window's width start their second row in a
                // different place on every monitor, and a shop reading two of them compares
                // the boxes rather than the numbers (m104).
                let mut figures: Vec<(&str, String)> = vec![
                    (lang.t(Key::NavVouchers), snapshot.vouchers.to_string()),
                    (lang.t(Key::NavLedgers), snapshot.ledgers.to_string()),
                    (
                        lang.t(Key::FieldCashInBank),
                        money::format_amount(snapshot.cash_and_bank),
                    ),
                    (
                        lang.t(Key::FieldReceivables),
                        money::format_amount(snapshot.receivables),
                    ),
                    (
                        lang.t(Key::FieldPayables),
                        money::format_amount(snapshot.payables),
                    ),
                    (
                        lang.t(Key::FieldTodaySales),
                        money::format_amount(self.today_sales),
                    ),
                ];
                // What settling bills at other rates has made or cost. Only a shop that has
                // settled a bill in another currency has this figure, and only it is shown it
                // (docs/forex-scope.md, F4).
                if let Some(fx) = snapshot.exchange_difference {
                    figures.push((
                        lang.t(Key::FieldForexGainLoss),
                        if fx > 0 {
                            format!("+{}", money::format_amount(fx))
                        } else {
                            money::format_amount(fx)
                        },
                    ));
                }
                egui::Grid::new("dashboard-figures")
                    .num_columns(CARDS_PER_ROW)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        for (index, (label, value)) in figures.iter().enumerate() {
                            card(ui, label, value);
                            if (index + 1) % CARDS_PER_ROW == 0 {
                                ui.end_row();
                            }
                        }
                        // A last row that is not full still has to end, or the next thing drawn
                        // on the screen lands in its empty cell.
                        if figures.len() % CARDS_PER_ROW != 0 {
                            ui.end_row();
                        }
                    });
                ui.add_space(6.0);
                if snapshot.trial_balance_ok {
                    ui.colored_label(
                        ok_colour(dark),
                        format!(
                            "{} {}",
                            lang.t(Key::ReportTrialBalance),
                            lang.t(Key::MsgInBalance)
                        ),
                    );
                } else {
                    ui.colored_label(
                        bad_colour(dark),
                        format!(
                            "{} {} ({} / {})",
                            lang.t(Key::ReportTrialBalance),
                            lang.t(Key::MsgOutOfBalance),
                            money::format_amount(snapshot.total_debit),
                            money::format_amount(snapshot.total_credit)
                        ),
                    );
                }
            }
            None => {
                ui.label(lang.t(Key::MsgNoRows));
            }
        }

        ui.add_space(8.0);
        ui.separator();
        ui.heading(lang.t(Key::HeadingExceptions));
        match self.exceptions.as_ref() {
            Some(report) => {
                let colour = if report.ok() {
                    ok_colour(dark)
                } else {
                    bad_colour(dark)
                };
                ui.colored_label(colour, report.summary());
                for failed in report.failures() {
                    ui.label(format!("{}: {}", failed.name, failed.detail));
                }
            }
            None => {
                ui.label(lang.t(Key::MsgRunCheck));
            }
        }
    }

    /// The trial balance rolled up to its groups: Tally's "Group Summary". The same rows
    /// the trial balance draws, so the totals at the bottom are the trial balance's own.
    fn group_summary_table(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let Some(trial_balance) = self.trial_balance.clone() else {
            ui.label(lang.t(Key::ReportTrialBalance));
            return;
        };
        let totals = books::group_totals(&trial_balance.rows);
        if totals.is_empty() {
            ui.label(lang.t(Key::MsgNoRows));
            return;
        }
        egui::Grid::new("group-summary")
            .num_columns(5)
            .striped(true)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.strong(lang.t(Key::ColumnGroup));
                ui.strong(lang.t(Key::ColumnNature));
                ui.strong(lang.t(Key::NavLedgers));
                ui.strong(lang.t(Key::ColumnDebit));
                ui.strong(lang.t(Key::ColumnCredit));
                ui.end_row();

                for total in &totals {
                    ui.label(total.group.as_str());
                    ui.label(total.nature.as_str());
                    ui.monospace(total.ledgers.to_string());
                    ui.monospace(money::format_amount(total.debit));
                    ui.monospace(money::format_amount(total.credit));
                    ui.end_row();
                }

                ui.strong(lang.t(Key::RowTotal));
                ui.label("");
                ui.monospace(trial_balance.rows.len().to_string());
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
        // The theme (m105) goes on before anything is drawn, so the login screen and the very
        // first frame are already in the right colour. egui compares the choice itself, so a
        // frame in which nothing changed costs nothing, and a press on the Settings screen
        // changes the window on the frame it was pressed rather than at the next start.
        ctx.set_theme(match self.theme.dark() {
            Some(true) => egui::ThemePreference::Dark,
            Some(false) => egui::ThemePreference::Light,
            None => egui::ThemePreference::System,
        });
        self.shortcuts(ctx);
        // Nobody has said who they are: the file will not draw until somebody does. A shop
        // with one hand at the counter still gets one name in the log, and a shop with three
        // gets three people who can be told apart afterwards.
        if self.session.is_none() {
            egui::TopBottomPanel::bottom("status").show(ctx, |ui| self.status_bar(ui));
            egui::CentralPanel::default().show(ctx, |ui| self.login_panel(ui));
            return;
        }
        let role = self
            .session
            .as_ref()
            .map(|user| user.role)
            .unwrap_or(Role::Operator);
        // The update check (m106): once a day by itself, or the moment the shop presses the
        // button. Nothing here blocks a frame -- `start_update_check` hands the work to a thread
        // and `poll_update` reads whatever came back.
        self.poll_update();
        if self.update_now || self.updates.notice.due(update::now_seconds()) {
            self.update_now = false;
            self.start_update_check(ctx);
        }
        // The download (m107): read what the thread has said, then act on a press that came
        // from the top bar or from Settings, neither of which can start a thread.
        self.poll_install();
        if self.install_wanted {
            self.install_wanted = false;
            // A press once the file is in hand is the restart, not a second download (m110).
            match self.updates.install.ready.clone() {
                Some(path) => {
                    self.popup.restart_at = None;
                    self.take_the_new_one(ctx, &path);
                }
                None => self.start_update_install(ctx),
            }
        }
        // Nobody has to press anything twice (m110): a newer version that is known comes down
        // in the background, its notes are fetched beside it, and the popup says both.
        self.start_automatic_download(ctx);
        self.start_notes_fetch(ctx);
        self.poll_notes();
        self.people_window(ctx);
        self.update_window(ctx);
        self.restart_when_due(ctx);
        // The first frame is the first time the monitor is known, and points are not pixels:
        // a 1366x768 Windows laptop at 125% scaling offers about 1093x614 of them, which is
        // less than the default 720-point height. A window taller than the screen puts the
        // status bar -- where every message is written -- below the bottom edge, so the size
        // is cut down once, here, and the shopkeeper's own dragging wins from then on.
        if !self.fitted {
            self.fitted = true;
            // The type size the shop last chose, applied on the first frame, when there is a
            // context to apply it to. It is read from the books file, not from this machine.
            self.zoom = self.stored_zoom();
            if (self.zoom - ctx.zoom_factor()).abs() > f32::EPSILON {
                ctx.set_zoom_factor(self.zoom);
            }
            let monitor = ctx.input(|input| input.viewport().monitor_size);
            let wanted = self
                .window
                .wanted
                .unwrap_or(egui::vec2(DEFAULT_WIDTH, DEFAULT_HEIGHT));
            let fitted = fitted_size(wanted, monitor);
            if fitted != wanted {
                self.window.wanted = Some(fitted);
                // Resizing a window keeps its top-left corner, so a window that was centred
                // and then grown -- or one remembered from a bigger monitor -- ends up hanging
                // off the right edge and over the seam. It is put back in the middle.
                //
                // The middle is worked out against the primary monitor, which is where
                // `centered: true` opened the window, so its origin is the desktop origin.
                if let Some(monitor) = monitor {
                    self.window.wanted_at = Some(centred_at(monitor, fitted));
                }
            }
        }
        if let Some(size) = self.window.wanted.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
        if let Some(at) = self.window.wanted_at.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(at.x, at.y)));
        }
        egui::TopBottomPanel::top("top").show(ctx, |ui| self.top_bar(ui));
        egui::TopBottomPanel::top("nav").show(ctx, |ui| self.nav_bar(ui));
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| self.status_bar(ui));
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
                    // A form, not a table: it can be taller than a laptop screen, so the panel
                    // scrolls for it. Screens that scroll their own table are left alone --
                    // two scroll areas on one screen steal the wheel from each other.
                    let posted = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| match self.current.clone() {
                            Some(company) => match self.conn.as_ref() {
                                Some(conn) => self.entry.ui(ui, conn, &company, self.lang),
                                None => false,
                            },
                            None => false,
                        })
                        .inner;
                    if posted {
                        self.reload();
                    }
                }
                Screen::Vouchers => {
                    let cancelled = match self.current.clone() {
                        Some(company) => match self.conn.as_ref() {
                            Some(conn) => self.vouchers.ui(ui, conn, &company, self.lang, role),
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
                            self.safety.ui(ui, conn, &company, self.lang, role)
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        self.handle_safety(action);
                    }
                }
                Screen::Exchange => {
                    // A form, not a table: it can be taller than a laptop screen, so the panel
                    // scrolls for it. Screens that scroll their own table are left alone --
                    // two scroll areas on one screen steal the wheel from each other.
                    let changed = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| match (self.current.clone(), self.conn.as_ref()) {
                            (Some(company), Some(conn)) => {
                                self.exchange.ui(ui, conn, &company, self.lang, role)
                            }
                            _ => false,
                        })
                        .inner;
                    // An import wrote into the books: everything on screen is stale.
                    if changed {
                        self.reload();
                    }
                }
                Screen::Clarify => {
                    let changed = match (self.current.clone(), self.conn.as_ref()) {
                        (Some(company), Some(conn)) => {
                            self.clarify.ui(ui, conn, &company, self.lang)
                        }
                        _ => false,
                    };
                    if changed {
                        self.reload();
                    }
                }
                Screen::Exceptions => {
                    let clicked = match (self.current.clone(), self.conn.as_ref()) {
                        (Some(company), Some(conn)) => {
                            self.exception_view.ui(ui, conn, &company, self.lang)
                        }
                        _ => None,
                    };
                    // A row in the list is a door, the same door a pressed figure is on the
                    // reports screen: it opens what the row is about and can walk back.
                    if let Some(target) = clicked {
                        match target {
                            Target::Ledger(ledger) => self.reports.open_ledger(&ledger),
                            Target::Day(day) => self.reports.open_day(&day),
                            // An item is not what a fault is ever about, and neither is a
                            // group: a fault names the ledger or the day it was found on.
                            Target::Item(_) | Target::Group(_) => {}
                        }
                        self.screen = Screen::Reports;
                    }
                }
                Screen::EditLog => {
                    if let (Some(company), Some(conn)) = (self.current.clone(), self.conn.as_ref())
                    {
                        self.edit_log.ui(ui, conn, &company, self.lang);
                    }
                }
                Screen::Masters => {
                    let changed = match (self.current.clone(), self.conn.as_ref()) {
                        (Some(company), Some(conn)) => {
                            self.masters.ui(ui, conn, &company, self.lang, role)
                        }
                        _ => false,
                    };
                    if changed {
                        self.reload();
                    }
                }
                Screen::Items => {
                    let changed = match (self.current.clone(), self.conn.as_ref()) {
                        (Some(company), Some(conn)) => {
                            self.items.ui(ui, conn, &company, self.lang, role)
                        }
                        _ => false,
                    };
                    if changed {
                        self.reload();
                    }
                }
                Screen::Recurring => {
                    let changed = match (self.current.clone(), self.conn.as_ref()) {
                        (Some(company), Some(conn)) => {
                            self.recurring.ui(ui, conn, &company, self.lang)
                        }
                        _ => false,
                    };
                    if changed {
                        self.reload();
                    }
                }
                Screen::Documents => {
                    let mut reload = false;
                    let mut carry_bill = false;
                    if let (Some(company), Some(conn)) = (self.current.clone(), self.conn.as_ref())
                    {
                        let outcome = self.documents.ui(ui, conn, &company, self.lang);
                        reload = outcome.changed;
                        // A bill is the entry form's paper, not this screen's: the form is
                        // filled from the document and the window goes there.
                        if let Some(DocRequest::BillFrom(document)) = outcome.request {
                            self.entry.prefill_from_document(conn, &document, self.lang);
                            carry_bill = true;
                        }
                    }
                    if reload {
                        self.reload();
                    }
                    if carry_bill {
                        self.screen = Screen::Entry;
                    }
                }
                Screen::PriceList => {
                    if let (Some(company), Some(conn)) = (self.current.clone(), self.conn.as_ref())
                    {
                        self.pricelist.ui(ui, conn, &company, self.lang);
                    }
                }
                Screen::Count => {
                    let changed = match (self.current.clone(), self.conn.as_ref()) {
                        (Some(company), Some(conn)) => self.count.ui(ui, conn, &company, self.lang),
                        _ => false,
                    };
                    if changed {
                        self.reload();
                    }
                }
                Screen::Shop => {
                    // A form, not a table: it can be taller than a laptop screen, so the panel
                    // scrolls for it. Screens that scroll their own table are left alone --
                    // two scroll areas on one screen steal the wheel from each other.
                    let written = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| match (self.current.clone(), self.conn.as_ref()) {
                            (Some(firm), Some(conn)) => {
                                self.shop.ui(ui, conn, &firm, self.lang, role)
                            }
                            _ => false,
                        })
                        .inner;
                    if written {
                        self.reload();
                    }
                }
                Screen::Settings => {
                    // A form, not a table: it can be taller than a laptop screen, so the panel
                    // scrolls for it. Screens that scroll their own table are left alone --
                    // two scroll areas on one screen steal the wheel from each other.
                    let changes = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.settings.ui(
                                ui,
                                self.lang,
                                self.theme,
                                &self.updates,
                                self.path.as_path(),
                                self.font.as_deref(),
                            )
                        })
                        .inner;
                    if let Some(theme) = changes.theme {
                        self.set_theme(theme);
                    }
                    if let Some(automatic) = changes.automatic {
                        self.set_update_automatic(automatic);
                    }
                    if changes.check_now {
                        self.update_now = true;
                    }
                    if changes.install {
                        self.install_wanted = true;
                    }
                    if let Some(lang) = changes.lang {
                        self.set_language(lang);
                    }
                }
                Screen::Reports => {
                    if let (Some(company), Some(conn)) = (self.current.clone(), self.conn.as_ref())
                    {
                        self.reports.ui(ui, conn, &company, self.lang);
                    }
                }
                Screen::Bank => {
                    if let (Some(company), Some(conn)) = (self.current.clone(), self.conn.as_ref())
                    {
                        self.bank.ui(ui, conn, &company, self.lang);
                    }
                }
                Screen::Returns => {
                    // A form, not a table: it can be taller than a laptop screen, so the panel
                    // scrolls for it. Screens that scroll their own table are left alone --
                    // two scroll areas on one screen steal the wheel from each other.
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if let (Some(company), Some(conn)) =
                                (self.current.clone(), self.conn.as_ref())
                            {
                                self.returns.ui(ui, conn, &company, self.lang);
                            }
                        });
                }
                Screen::Dashboard => {
                    // A form, not a table: it can be taller than a laptop screen, so the panel
                    // scrolls for it. Screens that scroll their own table are left alone --
                    // two scroll areas on one screen steal the wheel from each other.
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.dashboard(ui));
                }
                Screen::Books => {
                    // A form, not a table: it can be taller than a laptop screen, so the panel
                    // scrolls for it. Screens that scroll their own table are left alone --
                    // two scroll areas on one screen steal the wheel from each other.
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.heading(self.lang.t(Key::ReportTrialBalance));
                                ui.separator();
                                ui.checkbox(
                                    &mut self.group_view,
                                    self.lang.t(Key::FieldGroupSummary),
                                );
                            });
                            ui.add_space(4.0);
                            if self.group_view {
                                self.group_summary_table(ui);
                            } else {
                                self.trial_balance_table(ui);
                            }
                            ui.add_space(8.0);
                            self.add_ledger_form(ui);
                        });
                }
                Screen::Chart => {
                    let clicked = match (self.current.clone(), self.conn.as_ref()) {
                        (Some(company), Some(conn)) => self.chart.ui(ui, conn, &company, self.lang),
                        _ => None,
                    };
                    // A ledger on the chart is a door: it opens its own account on the
                    // reports screen, which keeps the window it is read over and can walk
                    // back from there.
                    if let Some(Target::Ledger(ledger)) = clicked {
                        self.reports.open_ledger(&ledger);
                        self.screen = Screen::Reports;
                    }
                }
            }
        });
        self.help_window(ctx);
        self.go_to_window(ctx);
        self.remember_window(ctx);
    }
}

/// Every figure on the dashboard is drawn in one of these two colours: green when the
/// books are happy, red when they are not.
const GREEN: egui::Color32 = egui::Color32::from_rgb(24, 116, 60);
const RED: egui::Color32 = egui::Color32::from_rgb(176, 42, 24);

/// The same two meanings for a dark window: lighter, because the two above read as near-black
/// against a dark background, and a warning nobody can read is not a warning (m105).
const DARK_GREEN: egui::Color32 = egui::Color32::from_rgb(104, 210, 148);
const DARK_RED: egui::Color32 = egui::Color32::from_rgb(255, 124, 104);

/// The green a shop reads as "the books are happy", in the shade that stands out on the theme in
/// front of it. Callers pass `ui.visuals().dark_mode`, which is the theme actually drawn.
pub(crate) fn ok_colour(dark: bool) -> egui::Color32 {
    if dark {
        DARK_GREEN
    } else {
        GREEN
    }
}

/// Why an update did not happen, in the window's words.
///
/// Three failures, three sentences, and none of them says "something went wrong": a shop that
/// is told which of the three it was can act on it -- try again, or go to the page.
fn failure_text(failure: &update::Failure, lang: Lang) -> &'static str {
    match failure {
        update::Failure::Unreachable => lang.t(Key::MsgUpdateFailedDown),
        update::Failure::Checksum => lang.t(Key::MsgUpdateFailedSum),
        update::Failure::Local(_) => lang.t(Key::MsgUpdateFailedPlace),
    }
}

/// The red it reads as "they are not", in the same two shades.
pub(crate) fn bad_colour(dark: bool) -> egui::Color32 {
    if dark {
        DARK_RED
    } else {
        RED
    }
}

/// The type size one press of a zoom chord asks for, clamped to what the layout can take.
///
/// Worked in whole percent, not by adding a tenth: `0.1` is not a number f32 holds exactly, so
/// ten presses from 1.0 would arrive at 1.9999 instead of 2.0 and the top of the range would
/// look as though it could not be reached. Percentages are integers, so every stop on the way
/// is exact.
fn zoom_after(now: f32, step: keys::Zoom) -> f32 {
    let percent = (now * 100.0).round();
    let next = match step {
        keys::Zoom::In => percent + ZOOM_STEP,
        keys::Zoom::Out => percent - ZOOM_STEP,
        keys::Zoom::Reset => 100.0,
    };
    (next / 100.0).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// How many of the dashboard's figures stand in one row.
const CARDS_PER_ROW: usize = 3;

/// How wide a dashboard card is at the least, so that the row reads as a row of equal boxes
/// rather than as six boxes of six sizes (m104).
const CARD_MIN_WIDTH: f32 = 160.0;

/// One dashboard figure: a label and its value, boxed so six of them read as cards.
fn card(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.group(|ui| {
        ui.set_min_width(CARD_MIN_WIDTH);
        ui.vertical(|ui| {
            ui.label(label);
            ui.heading(value);
        });
    });
}

/// The window size, as the previous run left it.
#[derive(Default)]
struct WindowSize {
    /// A size read from the books file, applied on the first frame.
    wanted: Option<egui::Vec2>,
    /// Where to put the window when that size had to be cut down: the middle of the screen
    /// it opened on, so a resized window cannot be left hanging over the seam.
    wanted_at: Option<egui::Vec2>,
    /// What this run last wrote, so a drag does not write on every frame.
    saved: Option<(i32, i32)>,
    last_write: Option<std::time::Instant>,
}

/// The size last written to the books file, if there is one and it is usable.
fn stored_window(conn: &Connection) -> Option<egui::Vec2> {
    let width: f32 = db::meta_get(conn, "window_w")
        .ok()
        .flatten()?
        .parse()
        .ok()?;
    let height: f32 = db::meta_get(conn, "window_h")
        .ok()
        .flatten()?
        .parse()
        .ok()?;
    let sane = (640.0..=10_000.0).contains(&width) && (480.0..=10_000.0).contains(&height);
    if !sane {
        return None;
    }
    Some(egui::vec2(width, height))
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

// ---------------------------------------------------------------------------
// who is at the keyboard
// ---------------------------------------------------------------------------

/// The sign-in box: who, and their PIN.
struct Login {
    name: String,
    pin: String,
    /// The second PIN, on the one screen that writes a PIN for the first time.
    confirm: String,
    /// The engine's complaint, or the sentence that says the two PINs differ.
    outcome: Option<String>,
}

impl Login {
    fn new() -> Self {
        Self {
            name: String::new(),
            pin: String::new(),
            confirm: String::new(),
            outcome: None,
        }
    }
}

/// The people window: who may use this file, and the three things an owner does about it --
/// add somebody, retire somebody, give somebody a new PIN.
struct People {
    open: bool,
    rows: Vec<User>,
    selected: String,
    new_pin: String,
    /// The add form.
    name: String,
    pin: String,
    role: Role,
    message: Option<String>,
}

impl People {
    fn new() -> Self {
        Self {
            open: false,
            rows: Vec::new(),
            selected: String::new(),
            new_pin: String::new(),
            name: String::new(),
            pin: String::new(),
            role: Role::Operator,
            message: None,
        }
    }
}

impl Books {
    /// Who is posting? The only thing the window draws while nobody has signed in.
    ///
    /// A file with nobody in it asks for the owner instead: somebody has to be able to
    /// administer the file, and the first person creates themselves as the owner.
    fn login_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let mut signing_in = false;
        {
            let Some(conn) = self.conn.as_ref() else {
                ui.label(self.path.display().to_string());
                return;
            };
            let people = match users::active(conn) {
                Ok(people) => people,
                Err(error) => {
                    ui.label(error.to_string());
                    return;
                }
            };

            ui.add_space(24.0);
            ui.heading(lang.t(Key::LoginHeading));
            ui.add_space(8.0);

            if people.is_empty() {
                // First run: the file has no people in it, so the first one is the owner.
                egui::Grid::new("login-first")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(lang.t(Key::ColumnName));
                        ui.text_edit_singleline(&mut self.login.name);
                        ui.end_row();
                        ui.label(lang.t(Key::LoginPin));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.login.pin)
                                .password(true)
                                .desired_width(90.0),
                        );
                        ui.end_row();
                        ui.label(lang.t(Key::LoginConfirm));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.login.confirm)
                                .password(true)
                                .desired_width(90.0),
                        );
                        ui.end_row();
                    });
                if ui.button(lang.t(Key::LoginFirstOwner)).clicked() {
                    if self.login.pin != self.login.confirm {
                        self.login.outcome = Some(lang.t(Key::MsgPinMismatch).to_string());
                    } else {
                        let made =
                            users::create(conn, &self.login.name, Role::Owner, &self.login.pin)
                                .and_then(|owner| {
                                    users::sign_in(conn, &owner.name, &self.login.pin)
                                });
                        match made {
                            Ok(user) => {
                                self.session = Some(user);
                                signing_in = true;
                            }
                            Err(error) => self.login.outcome = Some(error.to_string()),
                        }
                    }
                }
            } else {
                if self.login.name.trim().is_empty() {
                    self.login.name = people[0].name.clone();
                }
                let mut go = false;
                egui::Grid::new("login-grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(lang.t(Key::ColumnName));
                        egui::ComboBox::from_id_salt("login-person")
                            .selected_text(self.login.name.clone())
                            .show_ui(ui, |ui| {
                                for person in &people {
                                    ui.selectable_value(
                                        &mut self.login.name,
                                        person.name.clone(),
                                        person.name.as_str(),
                                    );
                                }
                            });
                        ui.end_row();
                        ui.label(lang.t(Key::LoginPin));
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut self.login.pin)
                                .password(true)
                                .desired_width(90.0),
                        );
                        go = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.end_row();
                    });
                if ui.button(lang.t(Key::LoginSignIn)).clicked() {
                    go = true;
                }
                if go {
                    match users::sign_in(conn, &self.login.name, &self.login.pin) {
                        Ok(user) => {
                            self.session = Some(user);
                            signing_in = true;
                        }
                        Err(error) => {
                            self.login.outcome = Some(error.to_string());
                            self.login.pin.clear();
                        }
                    }
                }
            }

            if let Some(message) = self.login.outcome.as_deref() {
                ui.add_space(6.0);
                ui.label(message);
            }
            ui.add_space(12.0);
            ui.weak(self.path.display().to_string());
        }

        // The session is read back rather than trusted to the button, so the status line
        // names the person the engine actually signed in.
        if let Some(user) = self.session.clone().filter(|_| signing_in) {
            self.status = format!(
                "{} {} ({})",
                lang.t(Key::MsgSignedIn),
                user.name,
                lang.role(user.role)
            );
            self.login.pin.clear();
            self.login.confirm.clear();
            self.login.outcome = None;
            self.people.rows.clear();
            self.reload();
        }
    }

    /// Nobody is at the keyboard any more: the next write will say so.
    fn sign_out(&mut self) {
        // Nobody is at the keyboard either way, but the file is the record the edit log
        // reads: if it would not let go of the name, the window says so rather than
        // leaving the next person to find a stranger still signed in on paper.
        let written = self
            .conn
            .as_ref()
            .map(|conn| users::sign_out(conn).is_ok())
            .unwrap_or(true);
        self.session = None;
        self.people.open = false;
        self.login.name.clear();
        self.login.pin.clear();
        self.login.confirm.clear();
        self.login.outcome = None;
        self.status = if written {
            self.lang.t(Key::ActionSwitchUser).to_string()
        } else {
            self.lang.t(Key::MsgSignOutNotSaved).to_string()
        };
    }

    /// The people who may use this file. Only an owner may change any of it; anybody else who
    /// opens the window is told so rather than shown buttons that do nothing.
    fn people_window(&mut self, ctx: &egui::Context) {
        if !self.people.open {
            return;
        }
        let lang = self.lang;
        let mut open = true;
        egui::Window::new(lang.t(Key::ActionPeople))
            .open(&mut open)
            .default_width(400.0)
            .show(ctx, |ui| {
                let Some(conn) = self.conn.as_ref() else {
                    return;
                };
                let may = self
                    .session
                    .as_ref()
                    .map(|user| user.may(Need::Users))
                    .unwrap_or(false);
                if !may {
                    ui.label(lang.t(Key::MsgNotAllowed));
                    return;
                }
                if self.people.rows.is_empty() {
                    self.people.rows = users::list(conn).unwrap_or_default();
                }
                // The chooser opens on somebody: the first person on the list, unless one is
                // already chosen.
                let nobody_chosen = self.people.selected.trim().is_empty();
                let first = self.people.rows.first().map(|person| person.name.clone());
                if nobody_chosen {
                    self.people.selected = first.unwrap_or_default();
                }
                let rows = self.people.rows.clone();
                let selected = rows
                    .iter()
                    .find(|person| person.name == self.people.selected)
                    .cloned();

                let mut retire: Option<bool> = None;
                let mut reset = false;
                let mut add = false;

                egui::Grid::new("people-grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(lang.t(Key::ColumnName));
                        egui::ComboBox::from_id_salt("people-person")
                            .selected_text(self.people.selected.clone())
                            .show_ui(ui, |ui| {
                                for person in &rows {
                                    let text =
                                        format!("{} ({})", person.name, lang.role(person.role));
                                    ui.selectable_value(
                                        &mut self.people.selected,
                                        person.name.clone(),
                                        text,
                                    );
                                }
                            });
                        ui.end_row();
                        ui.label(lang.t(Key::LoginPin));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.people.new_pin)
                                .password(true)
                                .desired_width(90.0),
                        );
                        ui.end_row();
                    });

                if let Some(person) = selected.as_ref() {
                    ui.horizontal(|ui| {
                        ui.weak(format!("{} ({})", person.name, lang.role(person.role)));
                        if ui.button(lang.t(Key::ActionSave)).clicked() {
                            reset = true;
                        }
                        let toggle = if person.active {
                            lang.t(Key::ActionRetire)
                        } else {
                            lang.t(Key::ActionUnretire)
                        };
                        if ui.button(toggle).clicked() {
                            retire = Some(!person.active);
                        }
                    });
                }

                ui.separator();
                egui::Grid::new("people-add")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(lang.t(Key::ColumnName));
                        ui.text_edit_singleline(&mut self.people.name);
                        ui.end_row();
                        ui.label(lang.t(Key::LoginPin));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.people.pin)
                                .password(true)
                                .desired_width(90.0),
                        );
                        ui.end_row();
                        ui.label(lang.t(Key::ActionPeople));
                        egui::ComboBox::from_id_salt("people-role")
                            .selected_text(lang.role(self.people.role))
                            .show_ui(ui, |ui| {
                                for option in Role::ALL {
                                    ui.selectable_value(
                                        &mut self.people.role,
                                        option,
                                        lang.role(option),
                                    );
                                }
                            });
                        ui.end_row();
                    });
                if ui.button(lang.t(Key::ActionAdd)).clicked() {
                    add = true;
                }

                let mut message: Option<String> = None;
                let mut changed = false;
                if let Some(person) = selected.as_ref() {
                    if let Some(active) = retire {
                        match users::set_active(conn, person.id, active) {
                            Ok(updated) => {
                                message =
                                    Some(format!("{} ({})", updated.name, lang.role(updated.role)));
                                changed = true;
                            }
                            Err(error) => message = Some(error.to_string()),
                        }
                    }
                    if reset {
                        match users::set_pin(conn, person.id, &self.people.new_pin) {
                            Ok(()) => {
                                message = Some(lang.t(Key::MsgDetailsSaved).to_string());
                                self.people.new_pin.clear();
                            }
                            Err(error) => message = Some(error.to_string()),
                        }
                    }
                }
                if add {
                    match users::create(conn, &self.people.name, self.people.role, &self.people.pin)
                    {
                        Ok(person) => {
                            message =
                                Some(format!("{} {}", lang.t(Key::MsgPersonAdded), person.name));
                            self.people.selected = person.name.clone();
                            self.people.name.clear();
                            self.people.pin.clear();
                            changed = true;
                        }
                        Err(error) => message = Some(error.to_string()),
                    }
                }
                self.people.message = message;
                if changed {
                    self.people.rows = users::list(conn).unwrap_or_default();
                }

                if let Some(message) = self.people.message.as_deref() {
                    ui.add_space(6.0);
                    ui.label(message);
                }
            });
        self.people.open = open;
    }
}

/// Where the middle of the screen is, for a window of this size.
///
/// The desktop's origin is the primary monitor's top-left, and that is the monitor the window
/// opens on (`centered: true`), so this needs no monitor layout: half the screen less half the
/// window, and never a negative corner.
fn centred_at(monitor: egui::Vec2, size: egui::Vec2) -> egui::Vec2 {
    ((monitor - size) / 2.0).max(egui::Vec2::ZERO)
}

/// A window size that fits the screen it opens on.
///
/// Both numbers are egui points, and points are not pixels: a 1366x768 Windows laptop at 125%
/// scaling offers about 1093x614 of them. A size remembered from a bigger monitor -- or the
/// default -- is therefore cut to 92% of the monitor, which leaves the taskbar its room, and
/// never below the window's own minimum, because a window smaller than that cannot be dragged
/// back into shape. Nothing is cut when the monitor is unknown or already big enough.
fn fitted_size(wanted: egui::Vec2, monitor: Option<egui::Vec2>) -> egui::Vec2 {
    let Some(monitor) = monitor else {
        return wanted;
    };
    let ceiling = monitor * 0.92;
    egui::vec2(
        wanted.x.min(ceiling.x.max(MIN_WIDTH)),
        wanted.y.min(ceiling.y.max(MIN_HEIGHT)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closed(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn the_middle_of_the_screen_is_half_the_difference() {
        let at = centred_at(egui::vec2(1536.0, 864.0), egui::vec2(1040.0, 720.0));
        assert!(closed(at.x, 248.0), "{}", at.x);
        assert!(closed(at.y, 72.0), "{}", at.y);

        // A window wider than the screen has nowhere to be centred; it goes to the corner
        // rather than to a negative position, which Windows would take literally.
        assert_eq!(
            centred_at(egui::vec2(800.0, 600.0), egui::vec2(1000.0, 900.0)),
            egui::Vec2::ZERO
        );
    }

    #[test]
    fn a_monitor_nobody_knows_leaves_the_size_alone() {
        let wanted = egui::vec2(1040.0, 720.0);
        assert_eq!(fitted_size(wanted, None), wanted);
    }

    #[test]
    fn a_big_monitor_leaves_the_size_alone() {
        let wanted = egui::vec2(1040.0, 720.0);
        let fitted = fitted_size(wanted, Some(egui::vec2(1920.0, 1040.0)));
        assert_eq!(fitted, wanted);
    }

    #[test]
    fn a_laptop_at_one_and_a_quarter_scaling_gets_both_sides_cut_and_then_fits() {
        // 1366x768 at 125%: what is left for a window in egui points. Both sides come out
        // smaller than the window asked for -- 92% of 1093 is 1005.56, which is less than the
        // 1040 the window wants, so the width is cut as well. The first version of this test
        // said the width would survive, and the test was wrong, not the arithmetic.
        let monitor = egui::vec2(1093.0, 614.0);
        let fitted = fitted_size(egui::vec2(1040.0, 720.0), Some(monitor));
        assert!(closed(fitted.x, 1093.0 * 0.92), "{}", fitted.x);
        assert!(closed(fitted.y, 614.0 * 0.92), "{}", fitted.y);
        // What matters: the window now fits inside the screen with room for the taskbar.
        assert!(fitted.x <= monitor.x && fitted.y <= monitor.y);
        assert!(fitted.x >= MIN_WIDTH && fitted.y >= MIN_HEIGHT);
    }

    #[test]
    fn a_verdict_is_the_same_meaning_in_a_different_shade_on_a_dark_window() {
        // The light theme's green and red are close to black; on a dark window they have to be
        // the lighter pair, or the figure a shop looks at first is the one it cannot read.
        assert_ne!(ok_colour(false), ok_colour(true));
        assert_ne!(bad_colour(false), bad_colour(true));
        // And the two meanings never share a colour on either theme.
        assert_ne!(ok_colour(false), bad_colour(false));
        assert_ne!(ok_colour(true), bad_colour(true));
    }

    #[test]
    fn a_zoom_chord_moves_the_type_by_ten_percent_and_stops() {
        assert_eq!(zoom_after(1.0, keys::Zoom::In), 1.1);
        assert_eq!(zoom_after(1.0, keys::Zoom::Out), 0.9);
        assert_eq!(zoom_after(1.3, keys::Zoom::Reset), 1.0);

        // The ends of the list. A shop may not shrink the figures past the width the tables
        // need, nor grow them until a row wraps into two lines.
        assert_eq!(zoom_after(MIN_ZOOM, keys::Zoom::Out), MIN_ZOOM);
        assert_eq!(zoom_after(MAX_ZOOM, keys::Zoom::In), MAX_ZOOM);

        // Ten presses from the size the window was laid out for land exactly on twice it, and
        // ten back down land exactly on it again -- which is what a step in whole percent
        // buys, and what a step in tenths would not.
        let mut bigger = 1.0;
        for _ in 0..10 {
            bigger = zoom_after(bigger, keys::Zoom::In);
        }
        assert_eq!(bigger, MAX_ZOOM);
        let mut back = MAX_ZOOM;
        for _ in 0..10 {
            back = zoom_after(back, keys::Zoom::Out);
        }
        assert_eq!(back, 1.0);
    }

    #[test]
    fn a_small_screen_cuts_both_sides_but_never_below_the_minimum() {
        let fitted = fitted_size(egui::vec2(1400.0, 900.0), Some(egui::vec2(1024.0, 768.0)));
        assert!(closed(fitted.x, 1024.0 * 0.92), "{}", fitted.x);
        assert!(closed(fitted.y, 768.0 * 0.92), "{}", fitted.y);

        // A screen smaller than the window's own minimum keeps the minimum: a window that
        // fits but cannot be resized back is worse than one that hangs off the edge.
        let tiny = fitted_size(egui::vec2(1040.0, 720.0), Some(egui::vec2(400.0, 300.0)));
        assert_eq!(tiny, egui::vec2(MIN_WIDTH, MIN_HEIGHT));
    }
}
