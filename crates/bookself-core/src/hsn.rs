//! Table 12 of GSTR-1: the HSN-wise summary of outward supplies.
//!
//! Table 12 answers a different question from every other table: not *who* bought, but
//! *what* left the shop -- how much of each HSN code, in what unit, at what rate, worth how
//! much. It is the only table that needs the item master, which is why it arrived last.
//!
//! # What it reads
//!
//! Only what the books already hold:
//!
//! * the **item lines** of the month's sales and credit notes ([`stock::lines_of`]), which
//!   carry the quantity and the line's value,
//! * the **item master**, for the HSN code and the unit ([`items::list`]),
//! * the **voucher's own tax legs**, through [`gstr1::documents_of`], for the rate and the
//!   tax that was actually charged.
//!
//! Nothing is estimated. An item with no HSN code still shows up, with an empty code and a
//! note that says so, because hiding it would make the table quietly disagree with the
//! month.
//!
//! # Splitting one bill across its rows
//!
//! A bill can hold several HSN codes, and the portal wants the bill's tax spread over them.
//! Each row takes the tax its own taxable value earns at the voucher's rate
//! ([`voucher::tax_for`], the same call the posting made), and the paisa that rounding
//! leaves over goes to the largest row of that bill -- the way the posting itself puts its
//! odd paisa on SGST. So a bill's rows always add up to the bill, and the month's rows
//! always add up to the month.
//!
//! # What it does not do
//!
//! * **Bills with no item lines cannot appear.** They are counted, and the note says how
//!   much of the month they are worth, so the bookkeeper knows what to itemise or file by
//!   hand. A table that silently covered half a month would be worse than no table.
//! * **No UQC guessing.** A unit the list does not know becomes `OTH`, which is what the
//!   portal has for "other", rather than a plausible-looking wrong code.

use std::collections::BTreeMap;

use rusqlite::Connection;

use crate::error::Result;
use crate::gstr1::{self, Period};
use crate::items;
use crate::models::{Company, Item, VoucherType};
use crate::money::{self, rate_text};
use crate::stock;
use crate::voucher;

/// The portal's unit quantity codes, for the units an Indian shop actually types.
///
/// Anything else is `OTH`. A wrong UQC is a return that has to be filed again, so this
/// list stays short and exact.
const UQC: &[(&[&str], &str)] = &[
    (
        &["kg", "kgs", "kilo", "kilos", "kilogram", "kilograms"],
        "KGS",
    ),
    (&["g", "gm", "gms", "gram", "grams"], "GMS"),
    (
        &["l", "ltr", "ltrs", "litre", "litres", "liter", "liters"],
        "LTR",
    ),
    (&["ml", "mlt", "millilitre", "millilitres"], "MLT"),
    (&["pcs", "pc", "piece", "pieces"], "PCS"),
    (&["nos", "no", "number", "numbers"], "NOS"),
    (&["box", "boxes"], "BOX"),
    (
        &["pkt", "pkts", "pack", "packs", "packet", "packets"],
        "PAC",
    ),
    (&["dozen", "doz", "dz"], "DOZ"),
    (
        &["m", "mtr", "mtrs", "metre", "metres", "meter", "meters"],
        "MTR",
    ),
    (&["bag", "bags", "bora", "bori"], "BAG"),
    (&["btl", "bottle", "bottles"], "BTL"),
    (&["ctn", "carton", "cartons"], "CTN"),
    (&["set", "sets"], "SET"),
    (&["qtl", "quintal", "quintals"], "QTL"),
    (&["ton", "tonne", "tonnes", "mt"], "TON"),
];

/// The portal's unit code for a shop's unit, or `OTH` when it is not in the list.
pub fn uqc_for(unit: &str) -> &'static str {
    let clean = unit.trim().to_ascii_lowercase();
    for (names, code) in UQC {
        if names.contains(&clean.as_str()) {
            return code;
        }
    }
    "OTH"
}

/// One bill's lines under one code and one unit, while the bill is being spread over its
/// rows. Local to the build; nothing outside this module sees it.
struct Group {
    taxable: i64,
    quantity: i64,
    description: String,
}

/// Share a bill's taxable value over its rows in proportion to what each row is worth.
///
/// Integer arithmetic throughout: every row but the largest takes its share rounded down, and
/// the paise the division leaves over all land on the largest row, so the rows add up to the
/// bill exactly -- the same discipline the posting uses for its odd paisa on SGST.
fn spread(groups: &mut [((String, String), Group)], net: i64) {
    let gross: i128 = groups
        .iter()
        .map(|(_, group)| i128::from(group.taxable))
        .sum();
    if gross <= 0 || net < 0 {
        return;
    }
    let largest = groups
        .iter()
        .enumerate()
        .max_by_key(|(_, (_, group))| group.taxable)
        .map(|(index, _)| index);
    let mut assigned: i64 = 0;
    for (index, (_, group)) in groups.iter_mut().enumerate() {
        if Some(index) == largest {
            continue;
        }
        let share = (i128::from(group.taxable) * i128::from(net) / gross) as i64;
        group.taxable = share;
        assigned += share;
    }
    if let Some(index) = largest {
        groups[index].1.taxable = net - assigned;
    }
}

/// One row of Table 12: one HSN code, in one unit, at one rate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HsnRow {
    /// The HSN code as the item master holds it. Empty when an item has none.
    pub hsn: String,
    /// The first item name seen under this code, which is what a person reads.
    pub description: String,
    pub uqc: String,
    /// Milli-units, signed: a credit note takes the goods back out of the row.
    pub quantity: i64,
    pub rate_bp: i64,
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
}

impl HsnRow {
    pub fn tax(&self) -> i64 {
        self.cgst + self.sgst + self.igst
    }

    /// True when the item behind this row has no HSN code, so the row cannot be filed.
    pub fn is_unfiled(&self) -> bool {
        self.hsn.is_empty()
    }
}

/// A month's Table 12, and what the bookkeeper has to know about it.
#[derive(Debug, Clone, Default)]
pub struct HsnSummary {
    pub rows: Vec<HsnRow>,
    pub notes: Vec<String>,
}

impl HsnSummary {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn taxable(&self) -> i64 {
        self.rows.iter().map(|row| row.taxable).sum()
    }

    pub fn tax(&self) -> i64 {
        self.rows.iter().map(HsnRow::tax).sum()
    }

    pub fn quantity(&self) -> i64 {
        self.rows.iter().map(|row| row.quantity).sum()
    }

    /// The `hsn` section of the offline tool's file, or `{}` when the month has none.
    pub fn to_json(&self) -> String {
        if self.rows.is_empty() {
            return "{}".to_string();
        }
        let parts: Vec<String> = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                format!(
                    "{{\"num\": {}, \"hsn_sc\": {}, \"desc\": {}, \"uqc\": {}, \"qty\": {}, \
                     \"rt\": {}, \"txval\": {}, \"iamt\": {}, \"camt\": {}, \"samt\": {}, \
                     \"csamt\": 0.00}}",
                    index + 1,
                    gstr1::json_str(&row.hsn),
                    gstr1::json_str(&row.description),
                    gstr1::json_str(&row.uqc),
                    millis(row.quantity),
                    rate_text(row.rate_bp),
                    gstr1::rupees(row.taxable),
                    gstr1::rupees(row.igst),
                    gstr1::rupees(row.cgst),
                    gstr1::rupees(row.sgst)
                )
            })
            .collect();
        format!("{{\"data\": [{}]}}", parts.join(", "))
    }

    /// The same rows in the shape of the human CSV: `12,hsn,description,uqc,rate,...`.
    pub fn csv_rows(&self) -> String {
        let mut out = String::new();
        for row in &self.rows {
            out.push_str(&format!(
                "12,{},{},{},{},{},{},{},{},{}\n",
                csv_cell(&row.hsn),
                csv_cell(&row.description),
                row.uqc,
                rate_text(row.rate_bp),
                gstr1::rupees(row.taxable),
                gstr1::rupees(row.cgst),
                gstr1::rupees(row.sgst),
                gstr1::rupees(row.igst),
                gstr1::rupees(row.taxable + row.tax())
            ));
        }
        out
    }
}

/// Build the month's Table 12.
pub fn summary(conn: &Connection, company: &Company, period: &Period) -> Result<HsnSummary> {
    let documents = gstr1::documents_of(
        conn,
        company,
        period,
        &[VoucherType::Sale, VoucherType::CreditNote],
    )?;

    let mut master: BTreeMap<i64, Item> = BTreeMap::new();
    for item in items::list(conn, company.id, false)? {
        master.insert(item.id, item);
    }

    let mut notes: Vec<String> = Vec::new();
    let mut plain_bills = 0_i64;
    let mut plain_value = 0_i64;
    let mut rows: BTreeMap<(String, String, i64), HsnRow> = BTreeMap::new();

    for doc in &documents {
        let lines = stock::lines_of(conn, doc.id)?;
        if lines.is_empty() {
            if doc.taxable != 0 {
                plain_bills += 1;
                plain_value += doc.taxable;
            }
            continue;
        }

        // The bill's lines, gathered under the code and the unit the portal files them by.
        let mut groups: BTreeMap<(String, String), Group> = BTreeMap::new();
        for line in &lines {
            let item = master.get(&line.item_id);
            let hsn = item.and_then(|item| item.hsn.clone()).unwrap_or_default();
            let unit = item
                .map(|item| item.unit.as_str())
                .unwrap_or(line.unit.as_str());
            let entry = groups
                .entry((hsn, uqc_for(unit).to_string()))
                .or_insert_with(|| Group {
                    taxable: 0,
                    quantity: 0,
                    description: line.item_name.clone(),
                });
            entry.taxable += line.amount;
            entry.quantity += line.quantity.abs();
        }
        let mut groups: Vec<((String, String), Group)> = groups.into_iter().collect();

        // A discount taken off the whole bill has to come off the bill's HSN rows too, or the
        // table would claim more than the bill's own taxable value and the return would
        // disagree with itself. Each row gives up its share in proportion to what it is worth.
        let gross: i64 = groups.iter().map(|(_, group)| group.taxable).sum();
        if gross > 0 && gross != doc.taxable {
            spread(&mut groups, doc.taxable);
        }

        // Each row earns the tax its own value carries at the bill's rate; the paisa that
        // rounding leaves over goes to the biggest row, so the rows add up to the bill.
        let mut taxes: Vec<i64> = groups
            .iter()
            .map(|(_, group)| voucher::tax_for(group.taxable, doc.rate_bp))
            .collect();
        let leftover = doc.tax() - taxes.iter().sum::<i64>();
        if leftover != 0 {
            if let Some((index, _)) = groups
                .iter()
                .enumerate()
                .max_by_key(|(_, (_, group))| group.taxable)
            {
                taxes[index] += leftover;
            }
        }

        let sign = if doc.kind == VoucherType::CreditNote {
            -1
        } else {
            1
        };
        for (index, ((hsn, uqc), group)) in groups.iter().enumerate() {
            let tax = taxes[index];
            let (cgst, sgst, igst) = if doc.inter_state() {
                (0, 0, tax)
            } else {
                let (cgst, sgst) = voucher::split_cgst_sgst(tax);
                (cgst, sgst, 0)
            };
            let row = rows
                .entry((hsn.clone(), uqc.clone(), doc.rate_bp))
                .or_insert_with(|| HsnRow {
                    hsn: hsn.clone(),
                    description: group.description.clone(),
                    uqc: uqc.clone(),
                    quantity: 0,
                    rate_bp: doc.rate_bp,
                    taxable: 0,
                    cgst: 0,
                    sgst: 0,
                    igst: 0,
                });
            row.quantity += sign * group.quantity;
            row.taxable += sign * group.taxable;
            row.cgst += sign * cgst;
            row.sgst += sign * sgst;
            row.igst += sign * igst;
        }
    }

    if plain_bills > 0 {
        notes.push(format!(
            "{plain_bills} bills worth {} carry no item lines, so Table 12 does not cover \
             them: itemise a bill, or file that part of the table by hand",
            money::format_amount(plain_value)
        ));
    }
    let unfiled: Vec<&str> = rows_without_a_code(&rows);
    if !unfiled.is_empty() {
        notes.push(format!(
            "{} of the HSN rows have no code because the item has none ({}): set the HSN in \
             the item master, the portal cannot take a row without one",
            unfiled.len(),
            unfiled.join(", ")
        ));
    }

    Ok(HsnSummary {
        rows: rows.into_values().collect(),
        notes,
    })
}

/// The descriptions behind the rows that carry no HSN code.
fn rows_without_a_code(rows: &BTreeMap<(String, String, i64), HsnRow>) -> Vec<&str> {
    let mut names: Vec<&str> = rows
        .values()
        .filter(|row| row.is_unfiled())
        .map(|row| row.description.as_str())
        .collect();
    names.sort_unstable();
    names
}

/// Milli-units as the portal writes a quantity: `25.000`.
fn millis(quantity: i64) -> String {
    let sign = if quantity < 0 { "-" } else { "" };
    let absolute = i128::from(quantity).abs();
    format!("{sign}{}.{:03}", absolute / 1000, absolute % 1000)
}

/// One CSV cell, quoted the way the rest of the exports quote them.
fn csv_cell(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}
