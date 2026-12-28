//! The exchange hub: everything that leaves the books as a file, and everything that comes
//! back in, on one screen.
//!
//! Two documents travel between machines, and they are two halves of one thing: **masters**
//! carry the vocabulary -- the chart, the ledgers, the items -- and **vouchers** carry the
//! transactions written in those words. A shop that moves to a new laptop needs both, in that
//! order, so they sit side by side here instead of being hidden behind two different screens.
//!
//! The engine owns every rule about what may come in (`bookself_core::masters::import`,
//! `bookself_core::vouchers::import`); this module owns three things only:
//!
//! * **the folder** -- the same exports folder every other file uses, so a shop that backs up
//!   its `Bookself` folder keeps these too;
//! * **the check** -- [`preview`] reads a file and says what is in it *without writing
//!   anything*, so a shop can look before it leaps. Nothing is imported that has not been
//!   checked in this session;
//! * **the words** -- what happened, in the shopkeeper's language, from the engine's own
//!   outcome.

use crate::i18n::{Key, Lang};
use bookself_core::masters as core_masters;
use bookself_core::models::{Company, VoucherType};
use bookself_core::users::{Need, Role};
use bookself_core::vouchers as core_vouchers;
use bookself_core::{appdirs, dates};
use eframe::egui;
use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// The two documents the shop can carry from one machine to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The vocabulary: groups, ledgers, items.
    Masters,
    /// The transactions: every voucher, cancelled ones included.
    Vouchers,
}

impl Kind {
    /// Both kinds, in the order the screen offers them -- vocabulary before transactions,
    /// because that is the order an import has to happen in.
    pub const ALL: [Kind; 2] = [Kind::Masters, Kind::Vouchers];

    /// What the file this build writes is called before its date.
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Masters => "masters-",
            Self::Vouchers => "vouchers-",
        }
    }

    /// The export button's own label, which already exists in both languages.
    fn export_key(self) -> Key {
        match self {
            Self::Masters => Key::ActionExportMasters,
            Self::Vouchers => Key::ActionExportVouchers,
        }
    }
}

/// What a file says it holds, read without writing a single row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub kind: Kind,
    /// The shop the file was written by, as the file names it.
    pub company: String,
    /// Groups, ledgers and items -- the three counts a masters file carries.
    pub groups: usize,
    pub ledgers: usize,
    pub items: usize,
    /// Money vouchers that would post, money vouchers that arrived cancelled, and the orders
    /// and challans the import leaves behind on purpose.
    pub live: usize,
    pub cancelled: usize,
    pub documents: usize,
}

impl Preview {
    /// Every voucher the file carries, whatever happens to it.
    pub fn total(&self) -> usize {
        self.live + self.cancelled + self.documents
    }
}

/// Read whichever document `text` holds -- recognised by the `format` it carries, never by
/// the name of the file it came from.
pub fn preview(text: &str) -> Result<Preview, String> {
    let format = core_vouchers::format_of(text).map_err(|error| error.to_string())?;
    if format == core_vouchers::FORMAT {
        let document =
            core_vouchers::Vouchers::from_json(text).map_err(|error| error.to_string())?;
        return Ok(preview_of_vouchers(&document));
    }
    if format == core_masters::FORMAT {
        let document = core_masters::Masters::from_json(text).map_err(|error| error.to_string())?;
        return Ok(preview_of_masters(&document));
    }
    Err(format!("not a bookself file: {format}"))
}

/// What a masters document holds: the vocabulary, counted.
pub fn preview_of_masters(document: &core_masters::Masters) -> Preview {
    Preview {
        kind: Kind::Masters,
        company: document.company.name.clone(),
        groups: document.groups.len(),
        ledgers: document.ledgers.len(),
        items: document.items.len(),
        live: 0,
        cancelled: 0,
        documents: 0,
    }
}

/// What a vouchers document holds: what would post, what arrives cancelled, and the paper
/// that stays behind.
///
/// An order or a challan is counted apart from the money vouchers because the import refuses
/// to half-replay it: goods on a paper are a movement of stock with no money in it, and there
/// is no honest way to bring one across without the bill it became.
pub fn preview_of_vouchers(document: &core_vouchers::Vouchers) -> Preview {
    let mut preview = Preview {
        kind: Kind::Vouchers,
        company: document.company.name.clone(),
        groups: 0,
        ledgers: 0,
        items: 0,
        live: 0,
        cancelled: 0,
        documents: 0,
    };
    for voucher in &document.vouchers {
        let document_kind = VoucherType::parse(&voucher.voucher_type);
        if document_kind.map(VoucherType::is_document).unwrap_or(false) {
            preview.documents += 1;
        } else if voucher.cancelled_at.is_some() {
            preview.cancelled += 1;
        } else {
            preview.live += 1;
        }
    }
    preview
}

/// Which of the two documents a file name claims to be, by the name this build writes.
///
/// A claim, not a fact: the format inside the file is what decides how it is read. This is
/// only the list the picker offers, so a `trial_balance-2026-12-26.csv` never appears in it.
pub fn kind_of_path(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_string_lossy();
    if !name.to_ascii_lowercase().ends_with(".json") {
        return None;
    }
    Kind::ALL
        .into_iter()
        .find(|kind| name.to_ascii_lowercase().starts_with(kind.prefix()))
}

/// The name shown in the picker: the file's own name, and nothing invented.
pub fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The masters and vouchers files sitting in the exports folder, oldest name first.
pub fn files() -> Vec<PathBuf> {
    let folder = appdirs::exports_dir();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .filter(|path| kind_of_path(path).is_some())
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Write one document into the exports folder and hand back the path it landed on.
///
/// The bytes come from the engine's own document; writing is the caller's job by design --
/// the engine never touches the disk.
pub fn write(conn: &Connection, company: &Company, kind: Kind) -> Result<PathBuf, String> {
    let (json, name) = match kind {
        Kind::Masters => {
            let document =
                core_masters::Masters::read(conn, company).map_err(|error| error.to_string())?;
            let json = document.to_json().map_err(|error| error.to_string())?;
            (json, document.file_name(&dates::today(), "json"))
        }
        Kind::Vouchers => {
            let document =
                core_vouchers::Vouchers::read(conn, company).map_err(|error| error.to_string())?;
            let json = document.to_json().map_err(|error| error.to_string())?;
            (json, document.file_name(&dates::today(), "json"))
        }
    };
    let folder = appdirs::exports_dir();
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let path = folder.join(name);
    std::fs::write(&path, json).map_err(|error| error.to_string())?;
    Ok(path)
}

/// Read a file and bring it into the books, whichever of the two documents it is.
///
/// The window does the reading and the engine does the judging: the same file behaves the
/// same way whether it arrives from this screen or from a script.
pub fn import_path(
    conn: &Connection,
    company: &Company,
    path: &Path,
    lang: Lang,
) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let preview = preview(&text)?;
    match preview.kind {
        Kind::Masters => {
            let document =
                core_masters::Masters::from_json(&text).map_err(|error| error.to_string())?;
            let outcome = core_masters::import(conn, company, &document)
                .map_err(|error| error.to_string())?;
            Ok(lang.masters_imported(
                outcome.ledgers_added,
                outcome.ledgers_unchanged,
                outcome.items_added,
                outcome.items_unchanged,
            ))
        }
        Kind::Vouchers => {
            let document =
                core_vouchers::Vouchers::from_json(&text).map_err(|error| error.to_string())?;
            let outcome = core_vouchers::import(conn, company, &document)
                .map_err(|error| error.to_string())?;
            Ok(lang.vouchers_imported(
                outcome.vouchers_imported,
                outcome.cancelled_imported,
                outcome.documents_left,
            ))
        }
    }
}

pub struct Exchange {
    /// The files the picker offers, read from the folder when the screen opens.
    files: Vec<PathBuf>,
    chosen: usize,
    /// The file that was checked, and what it said. Empty until the shop presses Check:
    /// nothing is imported that has not been read out loud first.
    checked: Option<(PathBuf, Preview)>,
    /// The last thing that happened: a written file, an import, or the engine's complaint.
    outcome: Option<String>,
    loaded_for: Option<i64>,
}

impl Exchange {
    pub fn new() -> Self {
        Self {
            files: Vec::new(),
            chosen: 0,
            checked: None,
            outcome: None,
            loaded_for: None,
        }
    }

    /// The folder changed, or the books did: read the list again and forget the check.
    pub fn invalidate(&mut self) {
        self.loaded_for = None;
        self.checked = None;
    }

    /// Draw the screen. `true` when something was written into the books, so the caller can
    /// reload them.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
        role: Role,
    ) -> bool {
        if self.loaded_for != Some(company.id) {
            self.loaded_for = Some(company.id);
            self.files = files();
            self.chosen = 0;
            self.checked = None;
            self.outcome = None;
        }

        let mut changed = false;
        let mut export: Option<Kind> = None;
        let mut check = false;
        let mut import = false;

        ui.heading(lang.t(Key::NavExchange));
        ui.weak(lang.t(Key::MsgExchangeHint));

        ui.add_space(6.0);
        ui.strong(lang.t(Key::HeadingExchangeExport));
        ui.horizontal(|ui| {
            for kind in Kind::ALL {
                if ui.button(lang.t(kind.export_key())).clicked() {
                    export = Some(kind);
                }
            }
        });
        if let Some(kind) = export {
            self.outcome = Some(match write(conn, company, kind) {
                Ok(path) => format!("{} {}", lang.t(Key::MsgExported), path.display()),
                Err(error) => error,
            });
            self.files = files();
        }

        ui.add_space(10.0);
        ui.separator();
        ui.strong(lang.t(Key::HeadingExchangeImport));
        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldImportFile));
            if self.files.is_empty() {
                ui.label(lang.t(Key::MsgNoImportFile));
            } else {
                let mut pick = self.chosen;
                let selected = self
                    .files
                    .get(pick)
                    .map(|path| file_label(path))
                    .unwrap_or_default();
                egui::ComboBox::from_id_salt("exchange-file")
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for (index, path) in self.files.iter().enumerate() {
                            let label = match kind_of_path(path) {
                                Some(Kind::Masters) => {
                                    format!("[{}] {}", lang.t(Key::NavLedgers), file_label(path))
                                }
                                Some(Kind::Vouchers) => {
                                    format!("[{}] {}", lang.t(Key::ColumnVoucher), file_label(path))
                                }
                                None => file_label(path),
                            };
                            ui.selectable_value(&mut pick, index, label);
                        }
                    });
                if pick != self.chosen {
                    self.chosen = pick;
                    // A different file is a different question: the old answer is not an answer.
                    self.checked = None;
                }
                if ui.button(lang.t(Key::ActionCheckFile)).clicked() {
                    check = true;
                }
            }
        });

        if check {
            self.outcome = None;
            self.checked = match self.files.get(self.chosen).cloned() {
                Some(path) => match std::fs::read_to_string(&path)
                    .map_err(|error| error.to_string())
                    .and_then(|text| preview(&text))
                {
                    Ok(preview) => Some((path, preview)),
                    Err(error) => {
                        self.outcome = Some(error);
                        None
                    }
                },
                None => None,
            };
        }

        match self.checked.as_ref() {
            Some((_, preview)) => {
                ui.add_space(6.0);
                ui.weak(format!("{} {}", lang.t(Key::Company), preview.company));
                for line in preview_lines(preview, lang) {
                    ui.label(line);
                }
                ui.add_space(4.0);
                if ui.button(lang.t(Key::ActionImportFile)).clicked() {
                    import = true;
                }
            }
            None => {
                ui.add_space(6.0);
                ui.weak(lang.t(Key::MsgCheckFirst));
            }
        }

        // A refusal is said where a failed import would be, and the work below is skipped.
        let blocked = import && !role.may(Need::Import);
        if blocked {
            self.outcome = Some(lang.t(Key::MsgNotAllowed).to_string());
        }
        // The file is read only when the button was pressed and the person may import it.
        let wanted = self.checked.clone().filter(|_| import && !blocked);
        if let Some((path, _)) = wanted {
            self.outcome = Some(match import_path(conn, company, &path, lang) {
                Ok(text) => {
                    changed = true;
                    text
                }
                Err(error) => error,
            });
            // That file has been read into the books: the check is spent, and the list
            // may well have grown.
            self.checked = None;
            self.files = files();
        }

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(8.0);
            ui.label(outcome);
        }
        changed
    }
}

impl Default for Exchange {
    fn default() -> Self {
        Self::new()
    }
}

/// What the checked file says, in the shopkeeper's words. Two or three lines, never a
/// paragraph: this is a screen somebody reads once before pressing a button.
pub fn preview_lines(preview: &Preview, lang: Lang) -> Vec<String> {
    match preview.kind {
        Kind::Masters => {
            vec![lang.exchange_masters_line(preview.groups, preview.ledgers, preview.items)]
        }
        Kind::Vouchers => {
            vec![lang.exchange_vouchers_line(preview.live, preview.cancelled, preview.documents)]
        }
    }
}

#[cfg(test)]
// The bill in this test is a lakh, written the way the shop says it.
#[allow(clippy::inconsistent_digit_grouping)]
mod tests {
    use super::*;
    use bookself_core::db;
    use bookself_core::masters::Masters;
    use bookself_core::models::Company;
    use bookself_core::voucher::{self, SaleInput};
    use bookself_core::{company, CompanyOptions};
    use std::path::Path;

    /// A company with a chart, a sale and one cancelled sale, in memory.
    fn books() -> (Connection, Company) {
        let conn = db::init(Path::new(":memory:")).expect("in-memory books");
        let company = company::create(
            &conn,
            "Exchange Traders",
            &CompanyOptions {
                fiscal_year_start: Some("2026-04-01".to_string()),
                state_code: Some("08".to_string()),
                gstin: None,
            },
        )
        .expect("company");
        let posted = voucher::sale(
            &conn,
            &company,
            &SaleInput {
                party: "Ramesh Traders",
                taxable: 1_00_000,
                gst_rate_bp: 1800,
                date: Some("2026-12-01"),
                ..SaleInput::default()
            },
        )
        .expect("sale");
        voucher::sale(
            &conn,
            &company,
            &SaleInput {
                party: "Suresh Traders",
                taxable: 25_000,
                gst_rate_bp: 0,
                date: Some("2026-12-02"),
                ..SaleInput::default()
            },
        )
        .expect("sale");
        voucher::cancel(&conn, posted.voucher.id, "typed twice").expect("cancel");
        (conn, company)
    }

    #[test]
    fn a_masters_export_checks_out_as_the_vocabulary_it_carries() {
        let (conn, company) = books();
        let document = Masters::read(&conn, &company).expect("masters");
        let json = document.to_json().expect("json");

        let preview = preview(&json).expect("preview");
        assert_eq!(preview.kind, Kind::Masters);
        assert_eq!(preview.company, "Exchange Traders");
        assert_eq!(preview.groups, 21);
        // The seed's twelve ledgers plus the two parties the sales created.
        assert_eq!(preview.ledgers, 14);
        assert_eq!(preview.items, 0);
        assert_eq!(preview.total(), 0, "a masters file carries no vouchers");
    }

    #[test]
    fn a_vouchers_export_says_what_would_post_and_what_arrived_cancelled() {
        let (conn, company) = books();
        let document = core_vouchers::Vouchers::read(&conn, &company).expect("vouchers");
        let json = document.to_json().expect("json");

        let preview = preview(&json).expect("preview");
        assert_eq!(preview.kind, Kind::Vouchers);
        assert_eq!(preview.live, 1);
        assert_eq!(preview.cancelled, 1);
        assert_eq!(preview.documents, 0);
        assert_eq!(preview.total(), 2);
        assert_eq!(preview.groups, 0, "a vouchers file carries no chart");
    }

    #[test]
    fn a_file_is_read_by_its_format_and_not_by_its_name() {
        let (conn, company) = books();
        let json = Masters::read(&conn, &company)
            .expect("masters")
            .to_json()
            .expect("json");
        // The same bytes, whatever the file is called: the format inside decides.
        assert_eq!(preview(&json).expect("preview").kind, Kind::Masters);
    }

    #[test]
    fn a_file_that_is_not_ours_is_refused_before_anything_is_written() {
        let error = preview("{\"format\":\"somebody.else\"}").expect_err("refused");
        assert!(error.contains("somebody.else"), "{error}");
        let error = preview("not even json").expect_err("refused");
        assert!(!error.is_empty());
    }

    #[test]
    fn the_picker_offers_the_two_documents_by_the_names_this_build_writes() {
        assert_eq!(
            kind_of_path(Path::new("masters-2026-12-26.json")),
            Some(Kind::Masters)
        );
        assert_eq!(
            kind_of_path(Path::new("vouchers-2026-12-26.json")),
            Some(Kind::Vouchers)
        );
        // Everything else in that folder stays out of the picker.
        assert_eq!(
            kind_of_path(Path::new("trial_balance-2026-12-26.csv")),
            None
        );
        assert_eq!(kind_of_path(Path::new("masters-2026-12-26.csv")), None);
        assert_eq!(kind_of_path(Path::new("notes.json")), None);
        assert_eq!(
            kind_of_path(Path::new("MASTERS-2026-12-26.JSON")),
            Some(Kind::Masters)
        );
    }

    #[test]
    fn the_check_says_the_counts_in_words_a_shopkeeper_reads() {
        let masters = Preview {
            kind: Kind::Masters,
            company: "Exchange Traders".to_string(),
            groups: 21,
            ledgers: 34,
            items: 12,
            live: 0,
            cancelled: 0,
            documents: 0,
        };
        let lines = preview_lines(&masters, Lang::En);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("21"), "{}", lines[0]);
        assert!(lines[0].contains("34"), "{}", lines[0]);
        assert!(lines[0].contains("12"), "{}", lines[0]);
        // And in Hindi it is the same three numbers, in another language.
        let hindi = preview_lines(&masters, Lang::Hi);
        assert!(
            hindi[0].contains("21") && hindi[0].contains("34"),
            "{hindi:?}"
        );

        let vouchers = Preview {
            kind: Kind::Vouchers,
            company: "Exchange Traders".to_string(),
            groups: 0,
            ledgers: 0,
            items: 0,
            live: 120,
            cancelled: 3,
            documents: 2,
        };
        let lines = preview_lines(&vouchers, Lang::En);
        assert!(lines[0].contains("120"), "{}", lines[0]);
        assert!(lines[0].contains("3"), "{}", lines[0]);
        assert!(lines[0].contains("2"), "{}", lines[0]);
    }
}
