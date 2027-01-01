//! The returns screen: one month in, three return files out, plus optional e-invoice JSON.
//!
//! The engine does the work — [`gstr1::build`] and [`gstr3b::build`] — and this screen owns
//! only the month, the buttons and the folder. Nothing here posts and nothing here sends:
//! the files land in the exports folder beside the books, and the bookkeeper uploads them.
//!
//! **Both returns are built together.** They read the same month out of the same books and
//! both compare themselves with the GST summary, so building them in one click means the
//! two files on disk are always the same month and always agree with each other.
//!
//! The month defaults to the month of the day being filed, because that is the answer nine
//! times out of ten; it stays a text field, so an earlier month is four keystrokes away.

use crate::i18n::{Key, Lang};
use bookself_core::bill::Bill;
use bookself_core::gstr1::{self, Period};
use bookself_core::gstr3b;
use bookself_core::models::{Company, VoucherType};
use bookself_core::{appdirs, dates, einvoice, money};
use eframe::egui;
use rusqlite::Connection;

/// What the last successful build added up to.
#[derive(Debug, Clone, Default)]
struct Numbers {
    invoices: i64,
    taxable: i64,
    tax: i64,
    nil_taxable: i64,
    itc: i64,
    net_payable: i64,
}

/// Which of the three files a button writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum File {
    Gstr1Json,
    Gstr1Csv,
    Gstr3bCsv,
}

impl File {
    fn name(self) -> &'static str {
        match self {
            Self::Gstr1Json | Self::Gstr1Csv => "gstr1",
            Self::Gstr3bCsv => "gstr3b",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Gstr1Json => "json",
            Self::Gstr1Csv | Self::Gstr3bCsv => "csv",
        }
    }
}

pub struct Returns {
    /// The month, as a person types it: `2026-12` or `122026`.
    period: String,
    /// `122026`, kept from the month that built the files, so a file name cannot disagree
    /// with its own contents.
    fp: Option<String>,
    json: Option<String>,
    csv: Option<String>,
    sheet: Option<String>,
    numbers: Option<Numbers>,
    /// The last thing that happened: the month that was built, the files written, or the
    /// engine's complaint.
    outcome: Option<String>,
    loaded_for: Option<i64>,
}

impl Default for Returns {
    fn default() -> Self {
        Self::new()
    }
}

impl Returns {
    pub fn new() -> Self {
        Self {
            period: String::new(),
            fp: None,
            json: None,
            csv: None,
            sheet: None,
            numbers: None,
            outcome: None,
            loaded_for: None,
        }
    }

    /// Draw the screen. Returns only read, so there is nothing for the caller to reload.
    pub fn ui(&mut self, ui: &mut egui::Ui, conn: &Connection, company: &Company, lang: Lang) {
        if self.loaded_for != Some(company.id) {
            self.loaded_for = Some(company.id);
            self.period = current_period();
            self.forget();
        }

        ui.heading(lang.t(Key::HeadingReturns));
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldReturnPeriod));
            ui.add(
                egui::TextEdit::singleline(&mut self.period)
                    .desired_width(110.0)
                    .hint_text(lang.t(Key::HintReturnPeriod)),
            );
            if ui.button(lang.t(Key::ActionBuildReturn)).clicked() {
                self.build(conn, company, lang);
            }
        });

        let has_gstin = company
            .gstin
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty());
        if !has_gstin {
            let dark = ui.visuals().dark_mode;
            ui.colored_label(crate::gui::bad_colour(dark), lang.t(Key::MsgNoGstin));
        }

        if let Some(numbers) = self.numbers.clone() {
            ui.add_space(6.0);
            numbers_table(ui, &numbers, lang);
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.json.is_some(),
                    egui::Button::new(format!(
                        "{} — {}",
                        lang.t(Key::FieldGstr1),
                        lang.t(Key::ActionExportJson)
                    )),
                )
                .clicked()
            {
                self.save(File::Gstr1Json, lang);
            }
            if ui
                .add_enabled(
                    self.csv.is_some(),
                    egui::Button::new(format!(
                        "{} — {}",
                        lang.t(Key::FieldGstr1),
                        lang.t(Key::ActionExportCsv)
                    )),
                )
                .clicked()
            {
                self.save(File::Gstr1Csv, lang);
            }
            if ui
                .add_enabled(
                    self.sheet.is_some(),
                    egui::Button::new(format!(
                        "{} — {}",
                        lang.t(Key::FieldGstr3b),
                        lang.t(Key::ActionExportCsv)
                    )),
                )
                .clicked()
            {
                self.save(File::Gstr3bCsv, lang);
            }
            if ui
                .add_enabled(
                    self.fp.is_some(),
                    egui::Button::new(lang.t(Key::ActionExportEinvoice)),
                )
                .clicked()
            {
                self.export_einvoices(conn, company, lang);
            }
        });

        if let Some(outcome) = self.outcome.clone() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
    }

    /// Build both returns for the month, or say why not.
    fn build(&mut self, conn: &Connection, company: &Company, lang: Lang) {
        self.forget();
        let period = match Period::parse(&self.period) {
            Ok(period) => period,
            Err(error) => {
                self.outcome = Some(error.to_string());
                return;
            }
        };
        let outward = match gstr1::build(conn, company, &period) {
            Ok(return_) => return_,
            Err(error) => {
                self.outcome = Some(error.to_string());
                return;
            }
        };
        let sheet = match gstr3b::build(conn, company, &period) {
            Ok(sheet) => sheet,
            Err(error) => {
                self.outcome = Some(error.to_string());
                return;
            }
        };

        self.numbers = Some(Numbers {
            invoices: outward.totals.invoices,
            taxable: outward.totals.taxable,
            tax: outward.totals.tax(),
            nil_taxable: outward.nil_taxable,
            itc: sheet.itc.tax(),
            net_payable: sheet.net_payable(),
        });
        self.json = Some(outward.to_json());
        self.csv = Some(outward.to_csv());
        self.sheet = Some(sheet.to_csv());
        self.fp = Some(period.fp());

        // The notes are the honest part: what was left out, what could not be placed.
        let mut text = format!("{} {}", lang.t(Key::MsgReturnBuilt), period.label());
        for note in outward.notes.iter().chain(sheet.notes.iter()) {
            text.push('\n');
            text.push_str(note);
        }
        self.outcome = Some(text);
    }

    /// Write one of the built files into the exports folder.
    fn save(&mut self, which: File, lang: Lang) {
        let Some(fp) = self.fp.clone() else {
            self.outcome = Some(lang.t(Key::MsgRunFirst).to_string());
            return;
        };
        let body = match which {
            File::Gstr1Json => self.json.clone(),
            File::Gstr1Csv => self.csv.clone(),
            File::Gstr3bCsv => self.sheet.clone(),
        };
        let Some(body) = body else {
            self.outcome = Some(lang.t(Key::MsgRunFirst).to_string());
            return;
        };
        let folder = appdirs::exports_dir();
        if let Err(error) = std::fs::create_dir_all(&folder) {
            self.outcome = Some(error.to_string());
            return;
        }
        let path = folder.join(file_name(which.name(), &fp, which.extension()));
        match std::fs::write(&path, body) {
            Ok(()) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::MsgExported), path.display()));
            }
            Err(error) => self.outcome = Some(error.to_string()),
        }
    }

    /// Write every outward bill of the built month as its own NIC JSON file.
    ///
    /// A bad bill is named in the outcome rather than silently skipped: the shopkeeper
    /// can fix its party master or item master and press the button again. Valid files
    /// are still useful, so the ones that passed are written and the count says how many.
    fn export_einvoices(&mut self, conn: &Connection, company: &Company, lang: Lang) {
        let Some(fp) = self.fp.clone() else {
            self.outcome = Some(lang.t(Key::MsgRunFirst).to_string());
            return;
        };
        let period = match Period::parse(&self.period) {
            Ok(period) => period,
            Err(error) => {
                self.outcome = Some(error.to_string());
                return;
            }
        };
        if period.fp() != fp {
            self.outcome = Some(lang.t(Key::MsgRunFirst).to_string());
            return;
        }
        let documents = match gstr1::documents_of(
            conn,
            company,
            &period,
            &[VoucherType::Sale, VoucherType::CreditNote],
        ) {
            Ok(documents) => documents,
            Err(error) => {
                self.outcome = Some(error.to_string());
                return;
            }
        };
        if documents.is_empty() {
            self.outcome = Some(lang.t(Key::MsgEinvoiceNone).to_string());
            return;
        }

        let folder = appdirs::exports_dir().join("einvoices");
        let mut written = 0;
        let mut refused = Vec::new();
        for document in documents {
            let result = Bill::build(conn, company, document.id)
                .and_then(|bill| einvoice::write_json(&folder, &bill));
            match result {
                Ok(_) => written += 1,
                Err(error) => refused.push(format!("{}: {error}", document.number)),
            }
        }
        let mut text = format!(
            "{} {} ({})",
            lang.t(Key::MsgEinvoiceWritten),
            folder.display(),
            written
        );
        if !refused.is_empty() {
            text.push_str(&format!(
                " -- {}: {}",
                lang.t(Key::MsgEinvoiceRefused),
                refused.join("; ")
            ));
        }
        self.outcome = Some(text);
    }

    /// Drop the built files, keeping the month: the next build starts clean.
    fn forget(&mut self) {
        self.fp = None;
        self.json = None;
        self.csv = None;
        self.sheet = None;
        self.numbers = None;
        self.outcome = None;
    }
}

/// The month a return is almost always for: this one.
fn current_period() -> String {
    current_period_of(&dates::today())
}

/// The month part of an ISO date, so the default can be tested without a clock.
///
/// Only an ISO date is cut: anything else is passed through whole. Taking the first seven
/// characters of whatever was typed turned "december" into "decembe", which is exactly the
/// kind of quiet mangling a month field must not do.
fn current_period_of(today: &str) -> String {
    match today.get(..7) {
        Some(month) if is_iso_date(today) => month.to_string(),
        _ => today.to_string(),
    }
}

/// `YYYY-MM-DD`, checked on the bytes so a multi-byte character cannot split one.
fn is_iso_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[..4].iter().all(|b| b.is_ascii_digit())
        && bytes[5..7].iter().all(|b| b.is_ascii_digit())
        && bytes[8..10].iter().all(|b| b.is_ascii_digit())
}

/// `gstr1-122026.json`: the kind, the month the portal uses, the extension.
fn file_name(kind: &str, fp: &str, extension: &str) -> String {
    format!("{kind}-{fp}.{extension}")
}

fn numbers_table(ui: &mut egui::Ui, numbers: &Numbers, lang: Lang) {
    egui::Grid::new("return-numbers")
        .num_columns(2)
        .striped(true)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            ui.label(lang.t(Key::RowInvoices));
            ui.monospace(format!("{}", numbers.invoices));
            ui.end_row();
            ui.label(lang.t(Key::RowTaxable));
            ui.monospace(money::format_amount(numbers.taxable));
            ui.end_row();
            ui.label(lang.t(Key::RowTax));
            ui.monospace(money::format_amount(numbers.tax));
            ui.end_row();
            ui.label(lang.t(Key::RowNil));
            ui.monospace(money::format_amount(numbers.nil_taxable));
            ui.end_row();
            ui.label(lang.t(Key::RowItc));
            ui.monospace(money::format_amount(numbers.itc));
            ui.end_row();
            ui.label(lang.t(Key::RowNetPayable));
            ui.monospace(money::format_amount(numbers.net_payable));
            ui.end_row();
        });
    ui.add_space(4.0);
    let dark = ui.visuals().dark_mode;
    ui.colored_label(
        crate::gui::ok_colour(dark),
        lang.t(Key::MsgReturnNothingSent),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_month_defaults_to_the_month_of_the_day_being_filed() {
        assert_eq!(current_period_of("2026-12-27"), "2026-12");
        assert_eq!(current_period_of("2027-01-01"), "2027-01");
        // A date that is not one is passed through rather than mangled.
        assert_eq!(current_period_of("december"), "december");
    }

    #[test]
    fn a_file_name_says_what_is_inside_it() {
        assert_eq!(file_name("gstr1", "122026", "json"), "gstr1-122026.json");
        assert_eq!(file_name("gstr1", "122026", "csv"), "gstr1-122026.csv");
        assert_eq!(file_name("gstr3b", "042027", "csv"), "gstr3b-042027.csv");
        // And the names come from the button, not from what is on disk.
        assert_eq!(File::Gstr1Json.name(), "gstr1");
        assert_eq!(File::Gstr1Json.extension(), "json");
        assert_eq!(File::Gstr3bCsv.name(), "gstr3b");
        assert_eq!(File::Gstr3bCsv.extension(), "csv");
    }
}
