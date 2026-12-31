//! The shop's own details: the lines that print at the top and the bottom of every bill.
//!
//! They belong to the company, not to a preferences file (see `docs/bill-scope.md`, decision
//! 2), so this screen writes them into the books and hands back the company the engine
//! returned. Nothing is validated here: an email that is not an email, a phone full of
//! letters and a blank field that means "clear it" are the engine's rules, and its words are
//! what the shopkeeper reads.

use crate::i18n::{Key, Lang};
use bookself_core::company::{self, BillDetails};
use bookself_core::models::Company;
use bookself_core::upi;
use bookself_core::users::{Need, Role};
use eframe::egui;
use rusqlite::Connection;

pub struct Shop {
    address: String,
    phone: String,
    email: String,
    footer: String,
    /// The letterhead: the line under the name, the shop's PAN, the bank a buyer pays into, and
    /// the terms that print at the foot. A second block on the same screen because it is the
    /// same question -- what does our paper say -- and a separate write because it is a
    /// separate door in the engine (`company::update_letterhead`).
    tagline: String,
    pan: String,
    bank_name: String,
    bank_account: String,
    bank_ifsc: String,
    bank_branch: String,
    /// The UPI ID the QR on every bill pays (m134). Typed here because it is the shop's own
    /// fact, like its bank account -- and because a code that pays the wrong id is money gone
    /// to a stranger, so the shop types it once and the engine checks it.
    upi: String,
    terms: String,
    /// The last thing the engine said, kept next to the form.
    outcome: Option<String>,
    /// Which company the fields were filled from, so switching company refills them.
    loaded_for: Option<i64>,
}

impl Shop {
    pub fn new() -> Self {
        Self {
            address: String::new(),
            phone: String::new(),
            email: String::new(),
            footer: String::new(),
            tagline: String::new(),
            pan: String::new(),
            bank_name: String::new(),
            bank_account: String::new(),
            bank_ifsc: String::new(),
            bank_branch: String::new(),
            upi: String::new(),
            terms: String::new(),
            outcome: None,
            loaded_for: None,
        }
    }

    /// The fields are per company, so switching company refills them.
    pub fn invalidate(&mut self) {
        self.loaded_for = None;
    }

    /// Fill the form from the company, once per company.
    ///
    /// The last outcome stays unless the company changes: a reload happens right after a
    /// save, and the shopkeeper should still be able to read that it was saved.
    fn refresh(&mut self, firm: &Company) {
        if self.loaded_for != Some(firm.id) {
            self.outcome = None;
        }
        self.loaded_for = Some(firm.id);
        self.address = firm.address.clone().unwrap_or_default();
        self.phone = firm.phone.clone().unwrap_or_default();
        self.email = firm.email.clone().unwrap_or_default();
        self.footer = firm.bill_footer.clone().unwrap_or_default();
        self.tagline = firm.tagline.clone().unwrap_or_default();
        self.pan = firm.pan.clone().unwrap_or_default();
        self.bank_name = firm.bank_name.clone().unwrap_or_default();
        self.bank_account = firm.bank_account.clone().unwrap_or_default();
        self.bank_ifsc = firm.bank_ifsc.clone().unwrap_or_default();
        self.bank_branch = firm.bank_branch.clone().unwrap_or_default();
        self.upi = firm.upi_vpa.clone().unwrap_or_default();
        self.terms = firm.terms.clone().unwrap_or_default();
    }

    /// The letterhead the form is asking to be written.
    fn letterhead(&self) -> company::Letterhead<'_> {
        company::Letterhead {
            tagline: Some(self.tagline.as_str()),
            pan: Some(self.pan.as_str()),
            bank_name: Some(self.bank_name.as_str()),
            bank_account: Some(self.bank_account.as_str()),
            bank_ifsc: Some(self.bank_ifsc.as_str()),
            bank_branch: Some(self.bank_branch.as_str()),
            terms: Some(self.terms.as_str()),
        }
    }

    /// What the form is asking to be written.
    ///
    /// Every field is offered as typed: a blank clears it and the engine trims what it
    /// keeps, so the screen never decides which of the two happened.
    fn details(&self) -> BillDetails<'_> {
        BillDetails {
            address: Some(self.address.as_str()),
            phone: Some(self.phone.as_str()),
            email: Some(self.email.as_str()),
            bill_footer: Some(self.footer.as_str()),
        }
    }

    /// `true` when the details were written, so the caller can reload the books.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        firm: &Company,
        lang: Lang,
        role: Role,
    ) -> bool {
        if self.loaded_for != Some(firm.id) {
            self.refresh(firm);
        }

        let mut save = false;
        let mut written = false;

        ui.heading(lang.t(Key::HeadingShop));
        ui.add_space(4.0);
        ui.label(lang.t(Key::MsgShopNote));
        ui.add_space(8.0);

        egui::Grid::new("shop-details")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                // The two facts the books already hold, for the shopkeeper to check against
                // the paper: they are not typed here.
                ui.strong(lang.t(Key::Company));
                ui.monospace(firm.name.as_str());
                ui.end_row();

                ui.strong(lang.t(Key::FieldGstin));
                ui.monospace(firm.gstin.as_deref().unwrap_or("-"));
                ui.end_row();

                // The currency the books are kept in. Not typed here and not offered: every
                // report, every return and every ratio is in rupees, and a base currency a shop
                // could change is a way to be wrong on all of them at once (docs/forex-scope.md,
                // D1). A bill in another currency says so on the bill.
                ui.strong(lang.t(Key::FieldBooksCurrency));
                ui.monospace(firm.base_currency.as_str());
                ui.end_row();

                ui.strong(lang.t(Key::FieldAddress));
                ui.add(
                    egui::TextEdit::multiline(&mut self.address)
                        .hint_text(lang.t(Key::HintAddress))
                        .desired_rows(3)
                        .desired_width(360.0),
                );
                ui.end_row();

                ui.strong(lang.t(Key::FieldPhone));
                ui.add(
                    egui::TextEdit::singleline(&mut self.phone)
                        .hint_text(lang.t(Key::HintPhone))
                        .desired_width(200.0),
                );
                ui.end_row();

                ui.strong(lang.t(Key::FieldEmail));
                ui.add(
                    egui::TextEdit::singleline(&mut self.email)
                        .hint_text(lang.t(Key::HintEmail))
                        .desired_width(280.0),
                );
                ui.end_row();

                ui.strong(lang.t(Key::FieldBillFooter));
                ui.add(
                    egui::TextEdit::multiline(&mut self.footer)
                        .hint_text(lang.t(Key::HintBillFooter))
                        .desired_rows(3)
                        .desired_width(360.0),
                );
                ui.end_row();
            });

        ui.add_space(10.0);
        ui.heading(lang.t(Key::HeadingLetterhead));
        ui.add_space(4.0);

        // The letterhead a tax invoice carries: the line under the name, the PAN beside the
        // GSTIN, the bank the money comes back to, and the terms at the foot. A shop that
        // sells over the counter can leave all of it blank; a shop that bills a company
        // cannot, and this is the only place it is typed.
        egui::Grid::new("shop-letterhead")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.strong(lang.t(Key::FieldTagline));
                ui.add(
                    egui::TextEdit::singleline(&mut self.tagline)
                        .hint_text(lang.t(Key::HintTagline))
                        .desired_width(420.0),
                );
                ui.end_row();

                ui.strong(lang.t(Key::FieldShopPan));
                ui.add(
                    egui::TextEdit::singleline(&mut self.pan)
                        .hint_text(lang.t(Key::HintPan))
                        .desired_width(200.0),
                );
                ui.end_row();

                ui.strong(lang.t(Key::FieldBankName));
                ui.add(
                    egui::TextEdit::singleline(&mut self.bank_name)
                        .hint_text(lang.t(Key::HintBankName))
                        .desired_width(280.0),
                );
                ui.end_row();

                ui.strong(lang.t(Key::FieldBankAccount));
                ui.add(
                    egui::TextEdit::singleline(&mut self.bank_account)
                        .hint_text(lang.t(Key::HintBankAccount))
                        .desired_width(280.0),
                );
                ui.end_row();

                ui.strong(lang.t(Key::FieldBankIfsc));
                ui.add(
                    egui::TextEdit::singleline(&mut self.bank_ifsc)
                        .hint_text(lang.t(Key::HintBankIfsc))
                        .desired_width(180.0),
                );
                ui.end_row();

                ui.strong(lang.t(Key::FieldBankBranch));
                ui.add(
                    egui::TextEdit::singleline(&mut self.bank_branch)
                        .hint_text(lang.t(Key::HintBankBranch))
                        .desired_width(280.0),
                );
                ui.end_row();

                ui.strong(lang.t(Key::FieldUpiId));
                ui.add(
                    egui::TextEdit::singleline(&mut self.upi)
                        .hint_text(lang.t(Key::HintUpiId))
                        .desired_width(280.0),
                );
                ui.end_row();

                ui.strong(lang.t(Key::FieldTerms));
                ui.add(
                    egui::TextEdit::multiline(&mut self.terms)
                        .hint_text(lang.t(Key::HintTerms))
                        .desired_rows(4)
                        .desired_width(420.0),
                );
                ui.end_row();
            });

        ui.add_space(8.0);
        if ui.button(lang.t(Key::ActionSaveDetails)).clicked() {
            save = true;
        }

        let blocked = save && !role.may(Need::Settings);
        if blocked {
            self.outcome = Some(lang.t(Key::MsgNotAllowed).to_string());
        }
        if save && !blocked {
            // The letterhead first: a refused PAN should stop the save, and the address and the
            // phone are already written by then -- which is the order that loses nothing,
            // because a letterhead is what a bill cannot do without.
            let letter = match company::update_letterhead(conn, firm.id, &self.letterhead()) {
                Ok(saved) => saved,
                Err(error) => {
                    self.outcome = Some(error.to_string());
                    return written;
                }
            };
            self.refresh(&letter);
            match company::update_bill_details(conn, firm.id, &self.details()) {
                Ok(saved) => {
                    // The engine trims and may blank a field: show what it kept, so the
                    // screen and the books cannot disagree.
                    self.refresh(&saved);
                    self.outcome = Some(lang.t(Key::MsgDetailsSaved).to_string());
                    written = true;
                }
                Err(error) => self.outcome = Some(error.to_string()),
            }
            // The UPI ID last, and on its own: it is what the QR on a bill depends on, so a
            // refused one should leave the letterhead and the address saved -- and say why in
            // the same line the shopkeeper is already reading.
            match upi::set(conn, firm.id, Some(self.upi.as_str())) {
                Ok(saved) => {
                    self.refresh(&saved);
                    if written {
                        // Everything was kept, so this is the ordinary saved line. When the
                        // details were refused, that message stays: it is the one to fix.
                        self.outcome = Some(lang.t(Key::MsgDetailsSaved).to_string());
                    }
                }
                Err(error) => self.outcome = Some(error.to_string()),
            }
        }

        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }

        written
    }
}

impl Default for Shop {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_shop() -> Company {
        Company {
            id: 7,
            name: "Test Traders".to_string(),
            fiscal_year_start: "2026-04-01".to_string(),
            base_currency: "INR".to_string(),
            gstin: Some("08ABCDE1234F1Z5".to_string()),
            state_code: Some("08".to_string()),
            address: Some("12, Johari Bazar\nJaipur 302003".to_string()),
            phone: Some("9829012345".to_string()),
            email: None,
            bill_footer: Some("Thank you.".to_string()),
            tagline: None,
            pan: None,
            bank_name: None,
            bank_account: None,
            bank_ifsc: None,
            bank_branch: None,
            upi_vpa: None,
            terms: None,
        }
    }

    #[test]
    fn the_fields_are_filled_from_the_company_once() {
        let mut shop = Shop::new();
        shop.refresh(&a_shop());
        assert_eq!(shop.address, "12, Johari Bazar\nJaipur 302003");
        assert_eq!(shop.phone, "9829012345");
        assert!(
            shop.email.is_empty(),
            "a field the shop has not set is blank"
        );
        assert_eq!(shop.footer, "Thank you.");
        assert_eq!(shop.loaded_for, Some(7));
    }

    #[test]
    fn the_form_offers_every_field_including_the_blank_ones() {
        let mut shop = Shop::new();
        shop.refresh(&a_shop());
        let details = shop.details();
        // A blank is offered as a blank, not left out: the engine reads it as "clear it",
        // which is what emptying a box on this screen means.
        assert_eq!(details.email, Some(""));
        assert_eq!(details.address, Some("12, Johari Bazar\nJaipur 302003"));
        assert_eq!(details.bill_footer, Some("Thank you."));
    }
}
