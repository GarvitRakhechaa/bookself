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
use bookself_core::users::{Need, Role};
use eframe::egui;
use rusqlite::Connection;

pub struct Shop {
    address: String,
    phone: String,
    email: String,
    footer: String,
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

        ui.add_space(8.0);
        if ui.button(lang.t(Key::ActionSaveDetails)).clicked() {
            save = true;
        }

        let blocked = save && !role.may(Need::Settings);
        if blocked {
            self.outcome = Some(lang.t(Key::MsgNotAllowed).to_string());
        }
        if save && !blocked {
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
