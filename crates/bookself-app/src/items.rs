//! The item master: what the shop trades in, and what that leaves on the shelf.
//!
//! Stock is a second book (see `docs/inventory-scope.md`). The item master says what a
//! thing is; the vouchers say what moved; `stock::positions` replays the two. So this
//! screen writes the master and shows the shelf underneath it, and does no arithmetic of
//! its own -- every quantity and every rupee on it is the engine's own figure.

use crate::i18n::{Key, Lang};
use bookself_core::models::{Company, Item};
use bookself_core::stock::Position;
use bookself_core::users::{Need, Role};
use bookself_core::{items, money, stock, voucher};
use eframe::egui;
use rusqlite::Connection;

/// The form below the table is either making a new item or changing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Creating,
    Editing(i64),
}

pub struct Items {
    rows: Vec<Item>,
    /// What the stock book says about each row, read with the same reload as the rows.
    positions: Vec<Position>,
    mode: Mode,
    name: String,
    unit: String,
    hsn: String,
    /// Basis points off the engine's slab list: 1800 = 18%.
    gst_rate_bp: i64,
    opening_qty: String,
    opening_rate: String,
    /// The level the shop wants to be told at, as typed. Blank is no level.
    reorder_qty: String,
    outcome: Option<String>,
    loaded_for: Option<i64>,
}

impl Items {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            positions: Vec::new(),
            mode: Mode::Creating,
            name: String::new(),
            unit: String::new(),
            hsn: String::new(),
            gst_rate_bp: 0,
            opening_qty: String::new(),
            opening_rate: String::new(),
            reorder_qty: String::new(),
            outcome: None,
            loaded_for: None,
        }
    }

    /// The list is per company, so switching company reloads it.
    pub fn invalidate(&mut self) {
        self.loaded_for = None;
    }

    /// `true` when something was written, so the caller can reload the books.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        conn: &Connection,
        company: &Company,
        lang: Lang,
        role: Role,
    ) -> bool {
        if self.loaded_for != Some(company.id) {
            self.refresh(conn, company);
            self.start_creating();
        }

        let mut changed = false;
        let mut edit: Option<Item> = None;
        let mut toggle: Option<Item> = None;
        let mut remove: Option<i64> = None;
        let mut clear = false;
        let mut save = false;

        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::HeadingItems));
            ui.separator();
            if ui.button(lang.t(Key::ActionNewItem)).clicked() {
                clear = true;
            }
        });
        ui.add_space(4.0);

        if self.rows.is_empty() {
            ui.label(lang.t(Key::NoItemYet));
        } else {
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("items")
                        .num_columns(8)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong(lang.t(Key::ColumnItem));
                            ui.strong(lang.t(Key::ColumnUnit));
                            ui.strong(lang.t(Key::ColumnHsn));
                            ui.strong(lang.t(Key::ColumnGstRate));
                            ui.strong(lang.t(Key::ColumnClosing));
                            ui.label("");
                            ui.label("");
                            ui.label("");
                            ui.end_row();

                            for row in &self.rows {
                                let position = self
                                    .positions
                                    .iter()
                                    .find(|position| position.item_id == row.id);
                                let closing = match position {
                                    Some(position) => format!(
                                        "{} {}",
                                        items::quantity_text(position.qty),
                                        row.unit
                                    ),
                                    None => "-".to_string(),
                                };

                                ui.label(row.name.as_str());
                                ui.label(row.unit.as_str());
                                ui.label(row.hsn.as_deref().unwrap_or("-"));
                                ui.label(money::rate_text(row.gst_rate_bp));
                                ui.monospace(closing);
                                if ui.button(lang.t(Key::ActionEdit)).clicked() {
                                    edit = Some(row.clone());
                                }
                                let action = if row.is_active {
                                    lang.t(Key::ActionRetire)
                                } else {
                                    lang.t(Key::ActionUnretire)
                                };
                                if ui.button(action).clicked() {
                                    toggle = Some(row.clone());
                                }
                                if ui.button(lang.t(Key::ActionDelete)).clicked() {
                                    remove = Some(row.id);
                                }
                                ui.end_row();
                            }
                        });
                });
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.heading(lang.t(Key::HeadingStock));
            ui.separator();
            ui.label(lang.t(Key::RowTotalValue));
            ui.monospace(money::format_amount(self.total_value()));
            let short = self.short_items();
            if short > 0 {
                ui.label(lang.short_items(short));
            }
        });

        ui.separator();
        let heading = match self.mode {
            Mode::Creating => lang.t(Key::ActionNewItem),
            Mode::Editing(_) => lang.t(Key::HeadingItemForm),
        };
        let action = match self.mode {
            Mode::Creating => lang.t(Key::ActionAddItem),
            Mode::Editing(_) => lang.t(Key::ActionSave),
        };
        ui.heading(heading);
        ui.add_space(4.0);

        egui::Grid::new("items-form")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(lang.t(Key::FieldItemName));
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text(lang.t(Key::HintItemName))
                        .desired_width(220.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldUnit));
                ui.add(
                    egui::TextEdit::singleline(&mut self.unit)
                        .hint_text(lang.t(Key::HintUnit))
                        .desired_width(120.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldHsn));
                ui.add(
                    egui::TextEdit::singleline(&mut self.hsn)
                        .hint_text(lang.t(Key::HintHsn))
                        .desired_width(120.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldGstRate));
                egui::ComboBox::from_id_salt("items-gst")
                    .selected_text(money::rate_text(self.gst_rate_bp))
                    .show_ui(ui, |ui| {
                        for slab in voucher::GST_RATES_BP {
                            ui.selectable_value(
                                &mut self.gst_rate_bp,
                                slab,
                                money::rate_text(slab),
                            );
                        }
                    });
                ui.end_row();

                ui.label(lang.t(Key::FieldOpeningQty));
                ui.add(
                    egui::TextEdit::singleline(&mut self.opening_qty)
                        .hint_text(lang.t(Key::HintOpeningQty))
                        .desired_width(120.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldOpeningRate));
                ui.add(
                    egui::TextEdit::singleline(&mut self.opening_rate)
                        .hint_text(lang.t(Key::HintOpeningRate))
                        .desired_width(140.0),
                );
                ui.end_row();

                ui.label(lang.t(Key::FieldReorderLevel));
                ui.add(
                    egui::TextEdit::singleline(&mut self.reorder_qty)
                        .hint_text(lang.t(Key::HintReorderLevel))
                        .desired_width(120.0),
                );
                ui.end_row();
            });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(action).clicked() {
                save = true;
            }
            if self.mode != Mode::Creating && ui.button(lang.t(Key::ActionClear)).clicked() {
                clear = true;
            }
        });

        if clear {
            self.start_creating();
        }
        if let Some(row) = edit {
            self.start_editing(&row);
        }
        if let Some(row) = toggle {
            let active = !row.is_active;
            match items::update(
                conn,
                row.id,
                &items::ItemUpdate {
                    is_active: Some(active),
                    ..items::ItemUpdate::default()
                },
            ) {
                Ok(item) => {
                    let key = if item.is_active {
                        Key::MsgItemUnretired
                    } else {
                        Key::MsgItemRetired
                    };
                    self.outcome = Some(format!("{} {}", lang.t(key), item.name));
                    changed = true;
                }
                Err(error) => self.outcome = Some(error.to_string()),
            }
        }
        if let Some(id) = remove {
            if !role.may(Need::Delete) {
                self.outcome = Some(lang.t(Key::MsgNotAllowed).to_string());
            } else {
                match items::delete(conn, id) {
                    Ok(()) => {
                        self.outcome = Some(lang.t(Key::MsgItemDeleted).to_string());
                        changed = true;
                    }
                    Err(error) => {
                        self.outcome = Some(format!("{} {}", lang.t(Key::MsgCannotDelete), error));
                    }
                }
            }
        }
        if save && self.save(conn, company, lang) {
            changed = true;
        }
        if changed {
            self.refresh(conn, company);
            self.start_creating();
        }
        if let Some(outcome) = self.outcome.as_deref() {
            ui.add_space(6.0);
            ui.label(outcome);
        }
        changed
    }

    fn save(&mut self, conn: &Connection, company: &Company, lang: Lang) -> bool {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            self.outcome = Some(lang.t(Key::MsgNameRequired).to_string());
            return false;
        }
        let opening_qty = match self.quantity() {
            Ok(quantity) => quantity,
            Err(message) => {
                self.outcome = Some(message);
                return false;
            }
        };
        let opening_rate = match self.paise() {
            Ok(rate) => rate,
            Err(message) => {
                self.outcome = Some(message);
                return false;
            }
        };
        let reorder_qty = match self.reorder() {
            Ok(quantity) => quantity,
            Err(message) => {
                self.outcome = Some(message);
                return false;
            }
        };
        let unit = match optional(&self.unit) {
            Some(unit) => unit,
            None => "pcs".to_string(),
        };
        let hsn = optional(&self.hsn);

        let result = match self.mode {
            Mode::Creating => items::create(
                conn,
                company.id,
                &items::NewItem {
                    name: name.as_str(),
                    unit: unit.as_str(),
                    hsn: hsn.as_deref(),
                    gst_rate_bp: self.gst_rate_bp,
                    opening_qty,
                    opening_rate,
                },
            )
            .and_then(|item| {
                // A level of zero is no level, so a new item nobody levelled is left alone.
                if reorder_qty == 0 {
                    Ok(item)
                } else {
                    items::set_reorder_level(conn, item.id, reorder_qty)
                }
            })
            .map(|item| format!("{} {}", lang.t(Key::MsgItemCreated), item.name)),
            Mode::Editing(id) => items::update(
                conn,
                id,
                &items::ItemUpdate {
                    name: Some(name.as_str()),
                    unit: Some(unit.as_str()),
                    // A blank HSN box clears the code, which is what the engine expects.
                    hsn: Some(hsn.as_deref().unwrap_or("")),
                    gst_rate_bp: Some(self.gst_rate_bp),
                    opening_qty: Some(opening_qty),
                    opening_rate: Some(opening_rate),
                    reorder_qty: Some(reorder_qty),
                    is_active: None,
                },
            )
            .map(|item| format!("{} {}", lang.t(Key::MsgItemSaved), item.name)),
        };

        match result {
            Ok(message) => {
                self.outcome = Some(message);
                true
            }
            Err(error) => {
                self.outcome = Some(error.to_string());
                false
            }
        }
    }

    /// The opening quantity as the engine keeps it: milli-units, at most three decimals.
    fn quantity(&self) -> Result<i64, String> {
        let text = self.opening_qty.trim();
        if text.is_empty() {
            return Ok(0);
        }
        items::parse_quantity(text).map_err(|error| error.to_string())
    }

    /// The reorder level in milli-units: blank is no level, and the engine reads a zero the
    /// same way, so the two spellings of "nothing set" cannot disagree.
    fn reorder(&self) -> Result<i64, String> {
        let text = self.reorder_qty.trim();
        if text.is_empty() {
            return Ok(0);
        }
        items::parse_quantity(text).map_err(|error| error.to_string())
    }

    /// The opening rate in paise, through the same amount parser the ledger form uses.
    fn paise(&self) -> Result<i64, String> {
        let text = self.opening_rate.trim();
        if text.is_empty() {
            return Ok(0);
        }
        money::parse_amount(text).map_err(|error| error.to_string())
    }

    fn total_value(&self) -> i64 {
        self.positions.iter().map(|position| position.value).sum()
    }

    fn short_items(&self) -> usize {
        self.positions
            .iter()
            .filter(|position| position.is_short())
            .count()
    }

    fn refresh(&mut self, conn: &Connection, company: &Company) {
        self.rows = items::list(conn, company.id, false).unwrap_or_default();
        self.positions = stock::positions(conn, company.id, false).unwrap_or_default();
        self.loaded_for = Some(company.id);
    }

    fn start_creating(&mut self) {
        self.mode = Mode::Creating;
        self.name.clear();
        self.unit.clear();
        self.hsn.clear();
        self.gst_rate_bp = 0;
        self.opening_qty.clear();
        self.opening_rate.clear();
        self.reorder_qty.clear();
    }

    fn start_editing(&mut self, item: &Item) {
        self.mode = Mode::Editing(item.id);
        self.name = item.name.clone();
        self.unit = item.unit.clone();
        self.hsn = item.hsn.clone().unwrap_or_default();
        self.gst_rate_bp = item.gst_rate_bp;
        self.opening_qty = items::quantity_text(item.opening_qty);
        self.opening_rate = money::format_plain(item.opening_rate);
        self.reorder_qty = items::quantity_text(item.reorder_qty);
    }
}

impl Default for Items {
    fn default() -> Self {
        Self::new()
    }
}

fn optional(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}
