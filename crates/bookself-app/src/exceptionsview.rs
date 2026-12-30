//! The exceptions list: what the doctor found, one row per hole, openable.
//!
//! The engine's own run is [`bookself_core::integrity`]: seven checks, and a row for every
//! voucher, entry or number that does not add up. This screen is the reading of it a shop can
//! work with -- the checks in one sentence each, then the rows, a filter over the kinds it
//! actually found, and a press that opens the day or the account the row is about.
//!
//! Nothing here writes: the list is a reading of the books, never a repair.

use crate::drill::Target;
use crate::gui::{bad_colour, ok_colour};
use crate::i18n::{Key, Lang};
use bookself_core::integrity::{self, Exception, Fault, Findings};
use bookself_core::models::Company;
use bookself_core::money;
use eframe::egui;
use rusqlite::Connection;

pub struct ExceptionsView {
    /// The last run, kept between frames: the doctor is cheap but not free.
    findings: Option<Findings>,
    /// Which kind is on screen. `None` is every kind.
    filter: Option<Fault>,
    /// The company the run was made for, so switching books runs it again.
    loaded_for: Option<i64>,
    /// The engine's complaint, if the run itself failed.
    outcome: Option<String>,
}

impl ExceptionsView {
    pub fn new() -> Self {
        Self {
            findings: None,
            filter: None,
            loaded_for: None,
            outcome: None,
        }
    }

    /// Forget the last run: the books have changed under it (a voucher posted, an import, a
    /// restore) and the list has to be read again before it can be trusted.
    pub fn invalidate(&mut self) {
        self.findings = None;
        self.loaded_for = None;
    }

    /// Draw the screen. Returns the row that was pressed, if one was: the shell turns that
    /// into the report the row is about.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
    ) -> Option<Target> {
        let mut run = false;
        if self.loaded_for != Some(company.id) {
            self.loaded_for = Some(company.id);
            self.filter = None;
            run = true;
        }

        ui.heading(lang.t(Key::HeadingExceptions));
        ui.horizontal(|ui| {
            if ui.button(lang.t(Key::ActionRefresh)).clicked() {
                run = true;
            }
        });
        ui.weak(lang.t(Key::MsgExceptionsHint));

        if run {
            match integrity::findings(conn, Some(company.id)) {
                Ok(findings) => {
                    self.findings = Some(findings);
                    self.outcome = None;
                }
                Err(error) => {
                    self.findings = None;
                    self.outcome = Some(error.to_string());
                }
            }
        }

        let mut target = None;
        // Green when the books are happy, red when they are not, in the shade the window is
        // actually drawn in: the doctor's own two words have to be readable on both themes
        // (m105).
        let dark = ui.visuals().dark_mode;
        if let Some(findings) = self.findings.as_ref() {
            let colour = if findings.ok() {
                ok_colour(dark)
            } else {
                bad_colour(dark)
            };
            ui.colored_label(
                colour,
                lang.doctor_summary(findings.failed(), findings.checks.len()),
            );

            // The checks themselves, so a shopkeeper can see what was looked at and why a
            // clean file is a clean file -- not only a list of complaints.
            ui.add_space(4.0);
            ui.strong(lang.t(Key::HeadingChecks));
            for check in &findings.checks {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        if check.ok {
                            ok_colour(dark)
                        } else {
                            bad_colour(dark)
                        },
                        if check.ok {
                            lang.t(Key::MsgCheckOk)
                        } else {
                            lang.t(Key::MsgCheckFailed)
                        },
                    );
                    ui.label(check.name.as_str());
                    ui.weak(check.detail.as_str());
                });
            }

            ui.add_space(8.0);
            ui.separator();

            // The filter offers only the kinds this run actually found: six buttons for six
            // kinds of nothing is a screen that wastes a shop's afternoon.
            let found = findings.faults_found();
            let mut pick = self.filter;
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(pick.is_none(), lang.t(Key::FilterAll))
                    .clicked()
                {
                    pick = None;
                }
                for fault in &found {
                    if ui
                        .selectable_label(pick == Some(*fault), fault_label(*fault, lang))
                        .clicked()
                    {
                        pick = Some(*fault);
                    }
                }
            });
            self.filter = pick;

            if findings.exceptions.is_empty() {
                ui.label(lang.t(Key::MsgNoExceptions));
            } else {
                let filter = self.filter;
                let mut shown = 0usize;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("exception-list")
                            .num_columns(4)
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                for heading in [
                                    Key::ColumnWhat,
                                    Key::ColumnName,
                                    Key::ColumnDetail,
                                    Key::ColumnAmount,
                                ] {
                                    ui.strong(lang.t(heading));
                                }
                                ui.end_row();

                                for exception in &findings.exceptions {
                                    if let Some(fault) = filter {
                                        if exception.fault != fault {
                                            continue;
                                        }
                                    }
                                    shown += 1;
                                    ui.label(fault_label(exception.fault, lang));
                                    if exception.opens_something() {
                                        if ui
                                            .selectable_label(false, exception.label.as_str())
                                            .clicked()
                                        {
                                            target = target_of(exception);
                                        }
                                    } else {
                                        ui.label(exception.label.as_str());
                                    }
                                    ui.weak(exception.detail.as_str());
                                    match exception.amount {
                                        Some(amount) => {
                                            ui.monospace(money::format_amount(amount));
                                        }
                                        None => {
                                            ui.label("");
                                        }
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                if shown == 0 {
                    ui.label(lang.t(Key::MsgNoRows));
                }
            }
        }

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
        target
    }
}

impl Default for ExceptionsView {
    fn default() -> Self {
        Self::new()
    }
}

/// Where a row goes: the account when the fault names a ledger, otherwise the day it was
/// written on. A broken reference names neither and is not a door.
fn target_of(exception: &Exception) -> Option<Target> {
    if !exception.ledger_text().is_empty() {
        Some(Target::Ledger(exception.ledger_text().to_string()))
    } else if !exception.day_text().is_empty() {
        Some(Target::Day(exception.day_text().to_string()))
    } else {
        None
    }
}

/// What a kind of fault is called on screen.
fn fault_label(fault: Fault, lang: Lang) -> &'static str {
    match fault {
        Fault::Reference => lang.t(Key::FaultReference),
        Fault::OrphanEntry => lang.t(Key::FaultOrphanEntry),
        Fault::Unbalanced => lang.t(Key::FaultUnbalanced),
        Fault::Stub => lang.t(Key::FaultStub),
        Fault::Duplicate => lang.t(Key::FaultDuplicate),
        Fault::TrialBalance => lang.t(Key::FaultTrialBalance),
    }
}
