//! Money handling.
//!
//! **Rule: money is never a float.** Every amount in Bookself is an `i64` number of
//! paise (1 rupee = 100 paise). This makes `0.1 + 0.2 != 0.3` structurally
//! impossible and keeps a trial balance that must tally to exactly zero.
//!
//! Displayed amounts use Indian digit grouping: `12,34,567.89` (lakh/crore),
//! not `1,234,567.89`.

use crate::error::{BookselfError, Result};

pub type Paise = i64;

pub const PAISE_PER_RUPEE: i64 = 100;

const CURRENCY_SYMBOL: &str = "₹";

/// Parse user input such as `"1,23,456.78"`, `"₹500"`, `"(250)"` or `"-40"`
/// into paise, rounding half-up at the paisa.
///
/// Parentheses and a leading minus both mean negative. Separators (commas,
/// underscores, spaces) are ignored, so pasted spreadsheet values work.
pub fn parse_amount(input: &str) -> Result<i64> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err(BookselfError::Amount("amount is empty".into()));
    }

    let mut text = raw;

    // Accounting style negatives: (250) means -250
    let mut negative = false;
    if text.starts_with('(') && text.ends_with(')') {
        negative = true;
        text = &text[1..text.len() - 1];
    }

    if let Some(rest) = text.strip_prefix('-') {
        negative = true;
        text = rest;
    } else if let Some(rest) = text.strip_prefix('+') {
        text = rest;
    }

    // Drop currency markers anywhere in the string.
    let mut cleaned = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix(CURRENCY_SYMBOL) {
            rest = r;
        } else if rest
            .get(..3)
            .is_some_and(|p| p.eq_ignore_ascii_case("inr") || p.eq_ignore_ascii_case("rs."))
        {
            rest = &rest[3..];
        } else if rest.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("rs")) {
            rest = &rest[2..];
        } else {
            let ch = rest.chars().next().expect("non-empty");
            if !matches!(ch, ',' | '_' | ' ' | '\t' | '\'' | '"' | '$' | '€' | '£') {
                cleaned.push(ch);
            }
            rest = &rest[ch.len_utf8()..];
        }
    }

    if cleaned.is_empty() {
        return Err(BookselfError::Amount(format!(
            "could not parse amount {raw:?}"
        )));
    }

    // Split into integer and fractional digits.
    let (int_part, frac_part) = match cleaned.split_once('.') {
        Some((i, f)) => (i, f),
        None => (cleaned.as_str(), ""),
    };

    let int_digits = if int_part.is_empty() { "0" } else { int_part };
    if !int_digits.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
    {
        return Err(BookselfError::Amount(format!(
            "could not parse amount {raw:?}"
        )));
    }

    // Rupees -> paise in i128 so huge inputs cannot overflow halfway.
    let mut paise: i128 = 0;
    for ch in int_digits.chars() {
        paise = paise * 10 + i128::from(ch as u8 - b'0');
    }
    paise *= 100;

    let mut frac_digits = frac_part.chars();
    let first = frac_digits.next().and_then(|c| c.to_digit(10)).unwrap_or(0) as i128;
    let second = frac_digits.next().and_then(|c| c.to_digit(10)).unwrap_or(0) as i128;
    paise += first * 10 + second;

    // Round half-up on the third decimal place and beyond.
    if frac_digits.next().and_then(|c| c.to_digit(10)).unwrap_or(0) >= 5 {
        paise += 1;
    }

    let signed = if negative { -paise } else { paise };
    i64::try_from(signed)
        .map_err(|_| BookselfError::Amount(format!("amount {raw:?} is out of range")))
}

/// Convert a whole number of rupees to paise.
pub fn rupees_to_paise(rupees: i64) -> Result<i64> {
    rupees
        .checked_mul(PAISE_PER_RUPEE)
        .ok_or_else(|| BookselfError::Amount("amount is out of range".into()))
}

/// Format paise as a signed rupee string with Indian grouping: `1,23,456.78`.
pub fn format_paise(paise: i64) -> String {
    let value = i128::from(paise);
    let sign = if value < 0 { "-" } else { "" };
    let absolute = value.abs();
    let whole = absolute / 100;
    let fraction = absolute % 100;
    format!("{sign}{}.{fraction:02}", group_indian(whole))
}

/// Paise as a plain decimal: `1234.56`, `-0.05`.
///
/// No currency symbol and no digit grouping, so a spreadsheet reads the cell as a
/// number rather than text. Use [`format_paise`] when a human is reading it.
/// A GST rate in basis points as the portal and the forms write it: `18`, `5`, `0.25`.
pub fn rate_text(bp: i64) -> String {
    if bp % 100 == 0 {
        format!("{}", bp / 100)
    } else {
        format!("{}.{:02}", bp / 100, (bp % 100).abs())
    }
}

pub fn format_plain(paise: i64) -> String {
    let value = i128::from(paise);
    let sign = if value < 0 { "-" } else { "" };
    let absolute = value.abs();
    format!("{sign}{}.{:02}", absolute / 100, absolute % 100)
}

/// Format paise for display, with the currency symbol: `₹1,23,456.78`.
///
/// Set `BOOKSELF_ASCII=1` to get `Rs 1,23,456.78` instead (old Windows consoles,
/// PDF fonts without the rupee glyph, and plain-text exports).
pub fn format_amount(paise: i64) -> String {
    let body = format_paise(paise);
    let ascii = std::env::var("BOOKSELF_ASCII")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    let symbol = if ascii { "Rs " } else { CURRENCY_SYMBOL };
    match body.strip_prefix('-') {
        Some(rest) => format!("-{symbol}{rest}"),
        None => format!("{symbol}{body}"),
    }
}

/// Group a non-negative integer the Indian way: 1,23,45,678.
fn group_indian(value: i128) -> String {
    let digits = value.abs().to_string();
    if digits.len() <= 3 {
        return digits;
    }
    let (head, tail) = digits.split_at(digits.len() - 3);
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = head;
    while rest.len() > 2 {
        let (left, right) = rest.split_at(rest.len() - 2);
        parts.insert(0, right);
        rest = left;
    }
    if !rest.is_empty() {
        parts.insert(0, rest);
    }
    parts.push(tail);
    parts.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_digits_the_indian_way() {
        assert_eq!(group_indian(0), "0");
        assert_eq!(group_indian(999), "999");
        assert_eq!(group_indian(1000), "1,000");
        assert_eq!(group_indian(123_456), "1,23,456");
        assert_eq!(group_indian(12_345_678), "1,23,45,678");
        assert_eq!(group_indian(1_000_000_000), "1,00,00,00,000");
    }

    #[test]
    fn formats_and_parses_negative_amounts() {
        assert_eq!(format_paise(-12_345_678), "-1,23,456.78");
        assert_eq!(parse_amount("(250)").unwrap(), -25_000);
        assert_eq!(parse_amount("-40").unwrap(), -4_000);
    }
}
