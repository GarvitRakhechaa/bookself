//! The price list: what things cost, what they last sold for, and what to charge next.
//!
//! Tally's price list is a thing a person types and then maintains: a rate for every
//! item, changed by hand every time the market moves. This one is read off the books
//! instead. The cost is the shelf's moving average (`stock::Position::average_rate`),
//! the last purchase and the last sale are the item's own latest movements, and the
//! suggested price is either the last sale rate or that cost marked up by one typed
//! percentage. Nothing is stored and nothing here can go stale: reprice the shelf by
//! posting a purchase, and the list follows.
//!
//! A dash means the books hold no rate for that item yet -- never a printed zero, which
//! a customer would read as free.

use crate::i18n::{Key, Lang};
use crate::print;
use bookself_core::dates;
use bookself_core::models::Company;
use bookself_core::money;
use bookself_core::stock;
use eframe::egui;
use rusqlite::Connection;

/// One item on the list, with every rate the books can honestly offer for it. Rates are
/// paise per whole unit; `None` is "the books do not know", shown as a dash.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    item: String,
    unit: String,
    /// The shelf's moving average cost, when the shelf holds or held anything.
    cost: Option<i64>,
    last_purchase: Option<i64>,
    last_sale: Option<i64>,
}

/// The last purchase and last sale rates out of one item's movements, oldest first as
/// [`stock::movements`] hands them back. A zero rate -- a free line -- leaves no rate
/// behind to show, and only an actual sale or purchase counts: a credit note is neither.
fn last_rates(movements: &[stock::Movement]) -> (Option<i64>, Option<i64>) {
    let (mut purchase, mut sale) = (None, None);
    for movement in movements.iter().rev() {
        if purchase.is_none()
            && movement.rate > 0
            && movement.voucher_type.eq_ignore_ascii_case("purchase")
        {
            purchase = Some(movement.rate);
        }
        if sale.is_none() && movement.rate > 0 && movement.voucher_type.eq_ignore_ascii_case("sale")
        {
            sale = Some(movement.rate);
        }
        if purchase.is_some() && sale.is_some() {
            break;
        }
    }
    (purchase, sale)
}

/// Read the markup box: blank is `None`, `20` is twenty percent, `12.5` is twelve and a
/// half. The result is basis points, so a tenth of a percent survives the arithmetic.
fn markup_bp(text: &str) -> Result<Option<i64>, String> {
    let text = text.trim();
    let text = text.strip_prefix('+').unwrap_or(text);
    if text.is_empty() {
        return Ok(None);
    }
    let refusal = || "markup must be a number like 20 or 12.5".to_string();
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (text, ""),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) {
        return Err(refusal());
    }
    if text.contains('.') && (fraction.is_empty() || fraction.len() > 2 || !digits(fraction)) {
        return Err(refusal());
    }
    let whole: i64 = whole.parse().map_err(|_| refusal())?;
    let mut bp = whole.checked_mul(100).ok_or_else(refusal)?;
    if !fraction.is_empty() {
        let mut padded = fraction.to_string();
        while padded.len() < 2 {
            padded.push('0');
        }
        let part: i64 = padded.parse().map_err(|_| refusal())?;
        bp = bp.checked_add(part).ok_or_else(refusal)?;
    }
    Ok(Some(bp))
}

/// Basis points back to the way a person typed them: `1250` is `12.5`, `2000` is `20`.
fn percent_text(bp: i64) -> String {
    let whole = bp / 100;
    let fraction = bp % 100;
    if fraction == 0 {
        return whole.to_string();
    }
    if fraction % 10 == 0 {
        return format!("{whole}.{}", fraction / 10);
    }
    format!("{whole}.{fraction:02}")
}

/// What to charge next for one item.
///
/// With a markup typed, the suggested price is the cost marked up by it -- the last
/// purchase rate stands in when the shelf's average has nothing to say (an item sold
/// down to zero, say). Without one, the suggested price is the last sale rate: what is
/// already being charged, which is the honest price list until somebody asks for less
/// margin than the last bill took. No basis at all means no suggestion.
fn suggested_price(row: &Row, markup: Option<i64>) -> Option<i64> {
    match markup {
        Some(bp) => {
            let basis = row.cost.or(row.last_purchase)?;
            let marked = (basis as i128 * (10_000 + bp as i128) + 5_000) / 10_000;
            Some(i64::try_from(marked).unwrap_or(i64::MAX))
        }
        None => row.last_sale.or(row.cost).or(row.last_purchase),
    }
}

/// A rate the way the screen and the sheet show it: grouped rupees, or a dash.
fn rate_cell(rate: Option<i64>) -> String {
    match rate {
        Some(value) if value > 0 => money::format_amount(value),
        _ => "-".to_string(),
    }
}

/// The same rate as a plain decimal for the CSV, or nothing at all.
fn plain_cell(rate: Option<i64>) -> String {
    match rate {
        Some(value) if value > 0 => money::format_plain(value),
        _ => String::new(),
    }
}

/// One CSV cell, quoted when the item's own name carries a comma or a quote.
fn csv_cell(text: &str) -> String {
    if text.contains(',') || text.contains('"') || text.contains('\n') || text.contains('\r') {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// The list as a CSV file's contents: rupees as plain decimals, like every other export.
fn csv_text(rows: &[Row], markup: Option<i64>) -> String {
    let mut lines = vec!["Item,Unit,Cost,Last purchase,Last sale,Suggested price".to_string()];
    for row in rows {
        let cells = [
            csv_cell(&row.item),
            csv_cell(&row.unit),
            plain_cell(row.cost),
            plain_cell(row.last_purchase),
            plain_cell(row.last_sale),
            plain_cell(suggested_price(row, markup)),
        ];
        lines.push(cells.join(","));
    }
    format!("{}\n", lines.join("\n"))
}

/// Escape a piece of the shop's own words for the sheet: names are typed by people and
/// printed by machines, and the two must never be able to break each other's page.
fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// The rate list as an A4 sheet a customer can be handed: the shop's name, the list,
/// nothing else. It charges nothing and owes nothing, so it carries no totals.
fn sheet_html(company: &Company, rows: &[Row], markup: Option<i64>, lang: Lang) -> String {
    let mut html = String::new();
    html.push_str("<!doctype html>\n<html><head><meta charset=\"utf-8\">");
    html.push_str(&format!(
        "<title>{}</title>",
        esc(lang.t(Key::NavPriceList))
    ));
    html.push_str(
        "<style>body{font-family:sans-serif;margin:24px}table{border-collapse:collapse;\
         width:100%}th,td{border:1px solid #999;padding:4px 8px;text-align:left}\
         td.num,th.num{text-align:right}</style>",
    );
    html.push_str("</head><body>");
    html.push_str(&format!("<h1>{}</h1>", esc(&company.name)));
    if let Some(gstin) = company
        .gstin
        .as_deref()
        .map(str::trim)
        .filter(|gstin| !gstin.is_empty())
    {
        html.push_str(&format!(
            "<p>{}: {}</p>",
            esc(lang.t(Key::FieldGstin)),
            esc(gstin)
        ));
    }
    html.push_str(&format!("<h2>{}</h2>", esc(lang.t(Key::NavPriceList))));
    html.push_str(&format!("<p>{}</p>", esc(&dates::today())));
    if let Some(bp) = markup {
        html.push_str(&format!(
            "<p>{}: {}%</p>",
            esc(lang.t(Key::FieldMarkupPercent)),
            percent_text(bp)
        ));
    }
    html.push_str("<table><thead><tr>");
    let headings = [
        Key::ColumnItem,
        Key::ColumnUnit,
        Key::ColumnCost,
        Key::ColumnLastPurchase,
        Key::ColumnLastSale,
        Key::ColumnSuggestedPrice,
    ];
    for (index, key) in headings.iter().enumerate() {
        let class = if index >= 2 { " class=\"num\"" } else { "" };
        html.push_str(&format!("<th{class}>{}</th>", esc(lang.t(*key))));
    }
    html.push_str("</tr></thead><tbody>");
    for row in rows {
        html.push_str("<tr>");
        html.push_str(&format!("<td>{}</td>", esc(&row.item)));
        html.push_str(&format!("<td>{}</td>", esc(&row.unit)));
        let rates = [
            row.cost,
            row.last_purchase,
            row.last_sale,
            suggested_price(row, markup),
        ];
        for rate in rates {
            html.push_str(&format!("<td class=\"num\">{}</td>", esc(&rate_cell(rate))));
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table></body></html>\n");
    html
}

/// The price list screen's state, kept between frames like every other screen's.
pub struct PriceList {
    markup: String,
    rows: Vec<Row>,
    outcome: Option<String>,
    loaded_for: Option<i64>,
}

impl PriceList {
    pub fn new() -> Self {
        Self {
            markup: String::new(),
            rows: Vec::new(),
            outcome: None,
            loaded_for: None,
        }
    }

    /// The list is per company, so switching company reloads it; reopening the screen
    /// re-reads the books, which is the whole point of a list nobody maintains by hand.
    pub fn invalidate(&mut self) {
        self.loaded_for = None;
    }

    /// Fill the list from the books: the shelf under every active item, and each item's
    /// latest purchase and sale rates from its own movements.
    fn refresh(&mut self, conn: &Connection, company: &Company) {
        self.rows = stock::positions(conn, company.id, true)
            .unwrap_or_default()
            .into_iter()
            .map(|position| {
                let movements = stock::movements(conn, position.item_id).unwrap_or_default();
                let (last_purchase, last_sale) = last_rates(&movements);
                let average = position.average_rate();
                Row {
                    item: position.item_name,
                    unit: position.unit,
                    cost: (average > 0).then_some(average),
                    last_purchase,
                    last_sale,
                }
            })
            .collect();
        self.loaded_for = Some(company.id);
    }

    /// Draw the screen. Writing the sheet or the CSV changes no book, so there is no
    /// outcome for the window to reload over -- the message line below says where the
    /// file landed.
    pub fn ui(&mut self, ui: &mut egui::Ui, conn: &Connection, company: &Company, lang: Lang) {
        if self.loaded_for != Some(company.id) {
            self.refresh(conn, company);
        }
        let mut print_clicked = false;
        let mut csv_clicked = false;

        ui.heading(lang.t(Key::NavPriceList));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(lang.t(Key::FieldMarkupPercent));
            ui.add(
                egui::TextEdit::singleline(&mut self.markup)
                    .hint_text(lang.t(Key::HintMarkupPercent))
                    .desired_width(80.0),
            );
        });
        if let Err(error) = markup_bp(&self.markup) {
            ui.label(error);
        }
        ui.weak(lang.t(Key::MsgSuggestedBasis));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(lang.t(Key::ActionPrintPriceList)).clicked() {
                print_clicked = true;
            }
            if ui.button(lang.t(Key::ActionExportCsv)).clicked() {
                csv_clicked = true;
            }
        });
        ui.add_space(8.0);

        if self.rows.is_empty() {
            ui.label(lang.t(Key::NoItemYet));
        } else {
            let markup = markup_bp(&self.markup).ok().flatten();
            egui::ScrollArea::vertical()
                .id_salt("price-list")
                .max_height(380.0)
                .show(ui, |ui| {
                    egui::Grid::new("price-list-lines")
                        .num_columns(6)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong(lang.t(Key::ColumnItem));
                            ui.strong(lang.t(Key::ColumnUnit));
                            ui.strong(lang.t(Key::ColumnCost));
                            ui.strong(lang.t(Key::ColumnLastPurchase));
                            ui.strong(lang.t(Key::ColumnLastSale));
                            ui.strong(lang.t(Key::ColumnSuggestedPrice));
                            ui.end_row();
                            for row in &self.rows {
                                ui.label(row.item.as_str());
                                ui.label(row.unit.as_str());
                                ui.monospace(rate_cell(row.cost));
                                ui.monospace(rate_cell(row.last_purchase));
                                ui.monospace(rate_cell(row.last_sale));
                                ui.monospace(rate_cell(suggested_price(row, markup)));
                                ui.end_row();
                            }
                        });
                });
        }

        if print_clicked {
            self.write_sheet(company, lang);
        }
        if csv_clicked {
            self.write_csv(lang);
        }
        if let Some(outcome) = self.outcome.as_deref() {
            ui.label(outcome);
        }
    }

    /// The markup the buttons would post with, or the refusal to show instead. A sheet
    /// printed off a markup box nobody could read would be a lie with the shop's name on
    /// it, so a bad box stops the press here rather than falling back silently.
    fn checked_markup(&self) -> Result<Option<i64>, String> {
        markup_bp(&self.markup)
    }

    /// Write the sheet beside the bills and open it, the way a bill's paper is written.
    fn write_sheet(&mut self, company: &Company, lang: Lang) {
        let markup = match self.checked_markup() {
            Ok(markup) => markup,
            Err(error) => {
                self.outcome = Some(error);
                return;
            }
        };
        let dir = print::price_lists_dir();
        let written = std::fs::create_dir_all(&dir).and_then(|()| {
            let path = dir.join(format!("rate-list-{}.html", dates::today()));
            std::fs::write(&path, sheet_html(company, &self.rows, markup, lang))?;
            Ok(path)
        });
        match written {
            Ok(path) => {
                let mut line = format!("{} {}", lang.t(Key::MsgPaperWritten), path.display());
                if let Err(error) = print::open_in_browser(&path) {
                    line.push_str(&format!(" -- {error}"));
                }
                self.outcome = Some(line);
            }
            Err(error) => {
                self.outcome = Some(format!("{} {error}", lang.t(Key::MsgBillRefused)));
            }
        }
    }

    /// Write the list as a CSV beside the sheet, for whoever keeps rates in a spreadsheet.
    fn write_csv(&mut self, lang: Lang) {
        let markup = match self.checked_markup() {
            Ok(markup) => markup,
            Err(error) => {
                self.outcome = Some(error);
                return;
            }
        };
        let dir = print::price_lists_dir();
        let written = std::fs::create_dir_all(&dir).and_then(|()| {
            let path = dir.join(format!("rate-list-{}.csv", dates::today()));
            std::fs::write(&path, csv_text(&self.rows, markup))?;
            Ok(path)
        });
        match written {
            Ok(path) => {
                self.outcome = Some(format!("{} {}", lang.t(Key::CsvWritten), path.display()));
            }
            Err(error) => {
                self.outcome = Some(format!("{} {error}", lang.t(Key::MsgBillRefused)));
            }
        }
    }
}

impl Default for PriceList {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn movement(voucher_type: &str, rate: i64) -> stock::Movement {
        stock::Movement {
            voucher_id: 1,
            date: "2026-04-01".to_string(),
            voucher_type: voucher_type.to_string(),
            number: "SAL-0001".to_string(),
            narration: String::new(),
            quantity: -1_000,
            rate,
            amount: rate,
        }
    }

    fn row(cost: Option<i64>, purchase: Option<i64>, sale: Option<i64>) -> Row {
        Row {
            item: "Soap".to_string(),
            unit: "pcs".to_string(),
            cost,
            last_purchase: purchase,
            last_sale: sale,
        }
    }

    fn company() -> Company {
        Company {
            id: 1,
            name: "Sharma <General> Store".to_string(),
            fiscal_year_start: "2026-04-01".to_string(),
            base_currency: "INR".to_string(),
            gstin: Some("27ABCDE1234F1Z5".to_string()),
            state_code: None,
            address: None,
            phone: None,
            email: None,
            bill_footer: None,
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
    fn the_markup_box_reads_a_plain_percentage() {
        assert_eq!(markup_bp(""), Ok(None));
        assert_eq!(markup_bp("  "), Ok(None));
        assert_eq!(markup_bp("20"), Ok(Some(2_000)));
        assert_eq!(markup_bp("12.5"), Ok(Some(1_250)));
        assert_eq!(markup_bp("12.55"), Ok(Some(1_255)));
        assert_eq!(markup_bp("0"), Ok(Some(0)));
    }

    #[test]
    fn a_markup_that_is_not_a_number_is_refused() {
        assert!(markup_bp("-5").is_err());
        assert!(markup_bp("ten").is_err());
        assert!(markup_bp("12.555").is_err());
        assert!(markup_bp(".5").is_err());
        assert!(markup_bp("20.").is_err());
    }

    #[test]
    fn percentages_round_trip_through_basis_points() {
        assert_eq!(percent_text(2_000), "20");
        assert_eq!(percent_text(1_250), "12.5");
        assert_eq!(percent_text(1_255), "12.55");
        assert_eq!(percent_text(50), "0.5");
    }

    #[test]
    fn a_markup_marks_the_cost_up() {
        let row = row(Some(10_000), Some(9_000), Some(15_000));
        assert_eq!(suggested_price(&row, Some(1_000)), Some(11_000));
    }

    #[test]
    fn a_markup_rounds_half_up_to_the_paisa() {
        // 105 paise marked up by ten percent is 115.5, which the books round up.
        let row = row(Some(105), None, None);
        assert_eq!(suggested_price(&row, Some(1_000)), Some(116));
    }

    #[test]
    fn a_markup_falls_back_to_the_last_purchase_without_a_cost() {
        let row = row(None, Some(9_000), Some(15_000));
        assert_eq!(suggested_price(&row, Some(1_000)), Some(9_900));
    }

    #[test]
    fn without_a_markup_the_last_sale_is_the_suggestion() {
        let row = row(Some(10_000), Some(9_000), Some(15_000));
        assert_eq!(suggested_price(&row, None), Some(15_000));
    }

    #[test]
    fn without_a_markup_or_a_sale_the_cost_is_the_suggestion() {
        let with_cost = row(Some(10_000), Some(9_000), None);
        assert_eq!(suggested_price(&with_cost, None), Some(10_000));
        let bare = row(None, None, None);
        assert_eq!(suggested_price(&bare, None), None);
        assert_eq!(suggested_price(&bare, Some(1_000)), None);
    }

    #[test]
    fn the_latest_sale_and_purchase_rates_are_the_ones_that_count() {
        let movements = vec![
            movement("sale", 10_000),
            movement("purchase", 8_000),
            movement("credit_note", 99_000),
            movement("purchase", 8_500),
            movement("sale", 12_000),
        ];
        assert_eq!(
            last_rates(&movements),
            (Some(8_500), Some(12_000)),
            "a credit note brings goods back at a sale's rate but is not a sale"
        );
    }

    #[test]
    fn a_free_line_leaves_no_rate_behind() {
        let movements = vec![movement("sale", 0), movement("purchase", 5_000)];
        assert_eq!(last_rates(&movements), (Some(5_000), None));
    }

    #[test]
    fn the_csv_quotes_a_name_with_a_comma_and_leaves_missing_rates_blank() {
        let mut named = row(Some(10_000), None, Some(15_000));
        named.item = "Soap, \"big\"".to_string();
        let text = csv_text(&[named], None);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            "Item,Unit,Cost,Last purchase,Last sale,Suggested price"
        );
        assert_eq!(lines[1], "\"Soap, \"\"big\"\"\",pcs,100.00,,150.00,150.00");
    }

    #[test]
    fn the_sheet_escapes_the_shops_words_and_shows_the_markup() {
        let mut named = row(Some(10_000), Some(9_000), Some(15_000));
        named.item = "<b>Soap</b>".to_string();
        let html = sheet_html(&company(), &[named], Some(2_000), Lang::En);
        assert!(html.contains("Sharma &lt;General&gt; Store"));
        assert!(html.contains("&lt;b&gt;Soap&lt;/b&gt;"));
        assert!(!html.contains("<b>Soap</b>"));
        assert!(html.contains("Markup %: 20%"));
        assert!(html.contains("120.00") || html.contains("120"));
        let unmarked = sheet_html(&company(), &[row(Some(1), None, None)], None, Lang::En);
        assert!(!unmarked.contains("Markup %"));
    }
}
