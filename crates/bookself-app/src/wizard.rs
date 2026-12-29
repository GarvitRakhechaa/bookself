//! The first run: name the business, and say where it files GST.
//!
//! Shown only while the file has no company in it. Everything typed here is handed to
//! `company::create`, which owns the rules -- a bad GSTIN or a fiscal year in the wrong
//! shape comes back as the engine's own message, not a second opinion written here.

use crate::calendar;
use crate::i18n::{Key, Lang};
use bookself_core::CompanyOptions;
use eframe::egui;

pub struct Wizard {
    name: String,
    gstin: String,
    state: String,
    fy: String,
    problem: Option<String>,
}

impl Wizard {
    pub fn new() -> Self {
        Self {
            name: String::new(),
            gstin: String::new(),
            state: String::new(),
            fy: String::new(),
            problem: None,
        }
    }

    /// Show what the engine said when the create failed.
    pub fn say(&mut self, message: String) {
        self.problem = Some(message);
    }

    /// The name and the options, once Create has been pressed with something in the name.
    pub fn ui(&mut self, ui: &mut egui::Ui, lang: Lang) -> Option<(String, CompanyOptions)> {
        ui.heading(lang.t(Key::NewCompanyHeading));
        ui.add_space(4.0);
        ui.label(lang.t(Key::MsgWizardIntro));
        ui.add_space(10.0);

        let mut create = false;
        egui::Grid::new("wizard")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(lang.t(Key::FieldCompanyName));
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text(lang.t(Key::HintParty))
                        .desired_width(260.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldGstin));
                ui.add(
                    egui::TextEdit::singleline(&mut self.gstin)
                        .hint_text(lang.t(Key::HintGstin))
                        .desired_width(260.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldStateCode));
                ui.add(
                    egui::TextEdit::singleline(&mut self.state)
                        .hint_text(lang.t(Key::HintStateCode))
                        .desired_width(80.0),
                );
                ui.end_row();

                // The box stays -- typing a date you know is faster than clicking to it -- and
                // the grid sits beside it for everybody else. Both write the same string, which
                // is the only thing `company::create` reads.
                ui.label(lang.t(Key::FieldFiscalYearStart));
                calendar::date_field(
                    ui,
                    "wizard-year",
                    lang,
                    &mut self.fy,
                    lang.t(Key::HintFiscalYear),
                    140.0,
                );
                ui.end_row();
            });

        ui.add_space(6.0);
        ui.label(lang.t(Key::MsgChartReady));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button(lang.t(Key::ActionCreate)).clicked() {
                create = true;
            }
            if let Some(problem) = self.problem.as_deref() {
                ui.label(problem);
            }
        });

        if !create {
            return None;
        }
        let name = self.name.trim().to_string();
        if name.is_empty() {
            self.problem = Some(lang.t(Key::MsgNameRequired).to_string());
            return None;
        }
        self.problem = None;
        let options = CompanyOptions {
            fiscal_year_start: optional(&self.fy),
            gstin: optional(&self.gstin),
            state_code: optional(&self.state),
        };
        Some((name, options))
    }
}

impl Default for Wizard {
    fn default() -> Self {
        Self::new()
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
