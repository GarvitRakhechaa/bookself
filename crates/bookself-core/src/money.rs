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

/// Round paise to the nearest whole rupee, halves going away from zero.
///
/// This is the last arithmetic on a bill: 1,234.56 becomes 1,235.00 and the forty-four paise
/// between the two go to the Round Off ledger, which is where an accountant looks for them.
/// No float is involved, so a bill of 1.005 does not round the way a float would like it to.
pub fn round_to_rupee(paise: i64) -> i64 {
    let value = i128::from(paise);
    let sign = if value < 0 { -1 } else { 1 };
    let absolute = value.abs();
    let rounded = (absolute + 50) / 100 * 100;
    (sign * rounded) as i64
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

/// An amount written out the way an Indian bill writes it: `Rupees One Lakh Twenty
/// Three Thousand Four Hundred Fifty Six and Paise Seventy Eight Only`.
///
/// The grouping is the lakh/crore one the digits are already grouped in, so the words and
/// the figure beside them agree. Negative amounts start with `Minus`; paise are left out
/// when they are zero, and a bill of nothing still reads `Rupees Zero Only` rather than a
/// blank line.
pub fn words(paise: i64) -> String {
    let value = i128::from(paise);
    let negative = value < 0;
    let absolute = value.abs();
    let rupees = (absolute / 100) as u128;
    let coins = (absolute % 100) as u128;

    let mut text = String::from(if negative { "Minus Rupees " } else { "Rupees " });
    let amount = rupees_words(rupees);
    if amount.is_empty() {
        text.push_str("Zero");
    } else {
        text.push_str(&amount);
    }
    if coins > 0 {
        text.push_str(" and Paise ");
        text.push_str(&under_hundred(coins));
    }
    text.push_str(" Only");
    text
}

const ONES: [&str; 20] = [
    "",
    "One",
    "Two",
    "Three",
    "Four",
    "Five",
    "Six",
    "Seven",
    "Eight",
    "Nine",
    "Ten",
    "Eleven",
    "Twelve",
    "Thirteen",
    "Fourteen",
    "Fifteen",
    "Sixteen",
    "Seventeen",
    "Eighteen",
    "Nineteen",
];

const TENS: [&str; 10] = [
    "", "", "Twenty", "Thirty", "Forty", "Fifty", "Sixty", "Seventy", "Eighty", "Ninety",
];

/// The Indian scales, one per pair of digits after the first three: a thousand is 10^3,
/// a lakh 10^5, a crore 10^7, and so on. Index 0 is the three-digit tail.
const SCALES: [&str; 9] = [
    "", "Thousand", "Lakh", "Crore", "Arab", "Kharab", "Neel", "Padma", "Shankh",
];

/// `0..=99` in words, empty for zero.
fn under_hundred(value: u128) -> String {
    let value = value % 100;
    if value < 20 {
        return ONES[value as usize].to_string();
    }
    let tens = TENS[(value / 10) as usize];
    let ones = ONES[(value % 10) as usize];
    if ones.is_empty() {
        tens.to_string()
    } else {
        format!("{tens} {ones}")
    }
}

/// `0..=999` in words, empty for zero.
fn under_thousand(value: u128) -> String {
    let hundreds = value / 100;
    let rest = value % 100;
    let mut text = String::new();
    if hundreds > 0 {
        text.push_str(ONES[hundreds as usize]);
        text.push_str(" Hundred");
    }
    if rest > 0 {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&under_hundred(rest));
    }
    text
}

/// Whole rupees in words: three-digit tail first, then pairs all the way up.
fn rupees_words(rupees: u128) -> String {
    let digits = rupees.to_string();
    let (head, tail) = if digits.len() > 3 {
        digits.split_at(digits.len() - 3)
    } else {
        ("", digits.as_str())
    };

    let mut groups: Vec<(u128, usize)> = vec![(tail.parse().unwrap_or(0), 0)];
    let mut rest = head;
    let mut index = 1;
    while !rest.is_empty() {
        let split = rest.len().saturating_sub(2);
        let (left, chunk) = rest.split_at(split);
        groups.push((chunk.parse().unwrap_or(0), index));
        rest = left;
        index += 1;
    }

    let mut words: Vec<String> = Vec::new();
    for (value, index) in groups.iter().rev() {
        if *value == 0 {
            continue;
        }
        let text = if *index == 0 {
            under_thousand(*value)
        } else {
            under_hundred(*value)
        };
        // An i64 of paise cannot reach past Padma, so the scale is always there to name.
        let scale = SCALES.get(*index).copied().unwrap_or("");
        if scale.is_empty() {
            words.push(text);
        } else {
            words.push(format!("{text} {scale}"));
        }
    }
    words.join(" ")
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
    fn rounds_to_the_whole_rupee_half_up() {
        assert_eq!(round_to_rupee(0), 0);
        assert_eq!(round_to_rupee(123_456), 123_500);
        assert_eq!(round_to_rupee(123_440), 123_400);
        assert_eq!(round_to_rupee(123_450), 123_500, "half a rupee goes up");
        assert_eq!(round_to_rupee(99), 100);
        assert_eq!(
            round_to_rupee(-123_456),
            -123_500,
            "and away from zero below it"
        );
    }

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
