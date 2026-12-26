//! Money parsing and Indian formatting — the foundation everything else trusts.

use bookself_core::money::{format_paise, parse_amount, rupees_to_paise};

#[test]
fn parses_plain_and_formatted_amounts() {
    assert_eq!(parse_amount("100").unwrap(), 10_000);
    assert_eq!(parse_amount("100.5").unwrap(), 10_050);
    assert_eq!(parse_amount("1,23,456.78").unwrap(), 12_345_678);
    assert_eq!(parse_amount("₹500").unwrap(), 50_000);
    assert_eq!(parse_amount("Rs. 1,000").unwrap(), 100_000);
    assert_eq!(parse_amount(" 250.00 ").unwrap(), 25_000);
    assert_eq!(parse_amount("500 INR").unwrap(), 50_000);
    assert_eq!(parse_amount("1_00_000").unwrap(), 10_000_000);
}

#[test]
fn parses_negatives_including_accounting_parentheses() {
    assert_eq!(parse_amount("-40").unwrap(), -4_000);
    assert_eq!(parse_amount("(250)").unwrap(), -25_000);
    assert_eq!(parse_amount("+75").unwrap(), 7_500);
}

#[test]
fn rounds_half_up_at_the_paisa() {
    assert_eq!(parse_amount("10.005").unwrap(), 1_001);
    assert_eq!(parse_amount("10.004").unwrap(), 1_000);
    assert_eq!(parse_amount("0.999").unwrap(), 100);
}

#[test]
fn rejects_junk() {
    for bad in ["", "   ", "abc", "12x", "₹", "1.2.3", "--5"] {
        assert!(parse_amount(bad).is_err(), "should reject {bad:?}");
    }
}

#[test]
fn formats_with_indian_grouping() {
    assert_eq!(format_paise(0), "0.00");
    assert_eq!(format_paise(50), "0.50");
    assert_eq!(format_paise(100_000), "1,000.00");
    assert_eq!(format_paise(12_345_678), "1,23,456.78");
    assert_eq!(format_paise(1_234_567_890), "1,23,45,678.90");
    assert_eq!(format_paise(-12_345_678), "-1,23,456.78");
}

#[test]
fn no_float_drift() {
    // The classic float trap: 0.1 + 0.2 != 0.3
    let total = parse_amount("0.1").unwrap() + parse_amount("0.2").unwrap();
    assert_eq!(total, parse_amount("0.3").unwrap());
}

#[test]
fn converts_whole_rupees() {
    assert_eq!(rupees_to_paise(500).unwrap(), 50_000);
    assert!(rupees_to_paise(i64::MAX).is_err());
}

#[test]
fn round_trips_large_values() {
    let text = "9,99,99,99,999.99";
    let paise = parse_amount(text).unwrap();
    assert_eq!(format_paise(paise), text);
}
