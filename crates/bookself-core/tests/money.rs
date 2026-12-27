//! Money parsing and Indian formatting — the foundation everything else trusts.

use bookself_core::money::{format_paise, parse_amount, rupees_to_paise, words};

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

// ---------------------------------------------------------------------------
// the amount in words
// ---------------------------------------------------------------------------

#[test]
fn a_bill_says_its_amount_in_the_indian_way() {
    // The grouping on the paper is lakh/crore, so the words have to be the same ones.
    assert_eq!(words(0), "Rupees Zero Only");
    assert_eq!(words(1_000), "Rupees Ten Only");
    assert_eq!(words(10_000), "Rupees One Hundred Only");
    assert_eq!(
        parse_amount("1,00,000").map(words).unwrap(),
        "Rupees One Lakh Only"
    );
    assert_eq!(
        parse_amount("1,23,45,678").map(words).unwrap(),
        "Rupees One Crore Twenty Three Lakh Forty Five Thousand Six Hundred Seventy Eight Only"
    );
}

#[test]
fn paise_are_named_only_when_there_are_some() {
    assert_eq!(words(10_050), "Rupees One Hundred and Paise Fifty Only");
    assert_eq!(words(10_000), "Rupees One Hundred Only");
    assert_eq!(words(5), "Rupees Zero and Paise Five Only");
    assert_eq!(words(2_550), "Rupees Twenty Five and Paise Fifty Only");
}

#[test]
fn the_teens_and_the_tens_read_as_words_not_digits() {
    assert_eq!(words(1_300), "Rupees Thirteen Only");
    assert_eq!(words(4_500), "Rupees Forty Five Only");
    assert_eq!(words(9_900), "Rupees Ninety Nine Only");
    assert_eq!(words(11_900), "Rupees One Hundred Nineteen Only");
    assert_eq!(
        words(999_900),
        "Rupees Nine Thousand Nine Hundred Ninety Nine Only"
    );
}

#[test]
fn a_minus_is_a_word_at_the_front() {
    assert_eq!(words(-10_000), "Minus Rupees One Hundred Only");
    assert_eq!(words(-1_050), "Minus Rupees Ten and Paise Fifty Only");
}

#[test]
fn every_scale_has_a_name_of_its_own() {
    // Lakh and crore are the two a shop sees; the higher ones exist so an absurd figure
    // still reads as words rather than a run of digits.
    assert_eq!(
        parse_amount("2,00,00,000").map(words).unwrap(),
        "Rupees Two Crore Only"
    );
    assert_eq!(
        parse_amount("1,00,00,00,000").map(words).unwrap(),
        "Rupees One Arab Only"
    );
    let huge = words(i64::MAX);
    assert!(huge.starts_with("Rupees "), "{huge}");
    assert!(huge.ends_with(" Only"), "{huge}");
    assert!(
        !huge.contains("  "),
        "no repeated spaces in a bill line: {huge:?}"
    );
}
