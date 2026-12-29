//! Date helpers — ISO `YYYY-MM-DD` strings, no calendar dependency.
//!
//! Dates are stored as ISO strings so SQLite comparisons and sorts are correct
//! without a date type. Arithmetic uses the standard civil-from-days algorithm
//! (Howard Hinnant), which is exact for the proleptic Gregorian calendar.

use crate::error::{BookselfError, Result};
use std::time::{SystemTime, UNIX_EPOCH};

/// Today's date in the machine's local timezone, as `YYYY-MM-DD`.
pub fn today() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // Local offset, so a user at 02:00 IST on the 1st does not post to the previous day.
    let offset = local_offset_seconds();
    to_iso(civil_from_days((secs + offset).div_euclid(86_400)))
}

/// Validate an ISO date string and return it normalised.
pub fn validate(value: &str) -> Result<String> {
    let parsed = parse(value).ok_or_else(|| {
        BookselfError::validation(format!("invalid date {value:?}; expected YYYY-MM-DD"))
    })?;
    Ok(to_iso(parsed))
}

/// The previous calendar day.
pub fn previous_day(value: &str) -> Result<String> {
    let (y, m, d) =
        parse(value).ok_or_else(|| BookselfError::validation(format!("invalid date {value:?}")))?;
    Ok(to_iso(civil_from_days(days_from_civil(y, m, d) - 1)))
}

/// Add whole days to a date, forwards or backwards.
///
/// A recurring voucher asks the calendar for its next date every time it posts, and "every
/// thirty days" has to survive a February and a month end without being asked twice.
pub fn add_days(value: &str, days: i64) -> Result<String> {
    let (y, m, d) =
        parse(value).ok_or_else(|| BookselfError::validation(format!("invalid date {value:?}")))?;
    Ok(to_iso(civil_from_days(days_from_civil(y, m, d) + days)))
}

/// Add whole years to a date, clamping 29 February to the 28th.
pub fn add_years(value: &str, years: i32) -> Result<String> {
    let (y, m, d) =
        parse(value).ok_or_else(|| BookselfError::validation(format!("invalid date {value:?}")))?;
    let target_year = y + i64::from(years);
    let day = if m == 2 && d == 29 && !is_leap_year(target_year) {
        28
    } else {
        d
    };
    Ok(to_iso((target_year, m, day)))
}

/// 1 April of the Indian financial year that contains `reference`.
pub fn fiscal_year_start_for(reference: &str) -> Result<String> {
    let (y, m, _) = parse(reference)
        .ok_or_else(|| BookselfError::validation(format!("invalid date {reference:?}")))?;
    let year = if m >= 4 { y } else { y - 1 };
    Ok(format!("{year:04}-04-01"))
}

/// How many days lie between two ISO dates, signed: `to - from`.
///
/// Bank reconciliation is the reason this exists -- a cheque presented two days after it
/// was written is still the same cheque, and the gap has to be measured before it can be
/// forgiven.
pub fn days_between(from: &str, to: &str) -> Result<i64> {
    let start = parse(&validate(from)?)
        .ok_or_else(|| crate::error::BookselfError::validation(format!("bad date {from:?}")))?;
    let end = parse(&validate(to)?)
        .ok_or_else(|| crate::error::BookselfError::validation(format!("bad date {to:?}")))?;
    Ok(days_from_civil(end.0, end.1, end.2) - days_from_civil(start.0, start.1, start.2))
}

/// True when the date falls inside `start..=end` (both ISO).
pub fn within(value: &str, start: &str, end: &str) -> bool {
    value >= start && value <= end
}

/// The week day of an ISO date: 0 is Monday, 6 is Sunday.
///
/// The window draws a month as weeks, so it has to know which weekday the 1st fell on. That is a
/// fact about the civil calendar, not about this app, so it is asked for here -- once, beside the
/// arithmetic that already converts between days and dates -- instead of being worked out a
/// second time in the window with a second answer.
pub fn weekday(value: &str) -> Result<u32> {
    let (year, month, day) =
        parse(value).ok_or_else(|| BookselfError::validation(format!("invalid date {value:?}")))?;
    // 1970-01-01 was a Thursday, and 0 is Monday, so Thursday is 3.
    Ok((days_from_civil(year, month, day) + 3).rem_euclid(7) as u32)
}

/// True for a leap year in the Gregorian calendar: every fourth, but not every hundredth,
/// except every four-hundredth.
pub fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn parse(value: &str) -> Option<(i64, u32, u32)> {
    let text = value.trim();
    let mut parts = text.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) {
        return None;
    }
    let max_day = days_in_month(y, m);
    if !(1..=max_day).contains(&d) {
        return None;
    }
    Some((y, m, d))
}

/// How many days the month has: 28, 29, 30 or 31.
///
/// February is the reason this is a function: 2028 has a 29th, 2026 does not, and 2100 does not
/// either however divisible by four it looks.
pub fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 30,
    }
}

fn to_iso((year, month, day): (i64, u32, u32)) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// Days since 1970-01-01 (may be negative).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let year_of_era = y - era * 400;
    let month_prime = i64::from((month + 9) % 12);
    let day_of_year = (153 * month_prime + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Inverse of [`days_from_civil`].
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Best-effort local UTC offset in seconds. Falls back to 0 (UTC) when unknown.
#[cfg(windows)]
fn local_offset_seconds() -> i64 {
    // Avoid a dependency just for this: Windows exposes the offset via C runtime
    // time zone settings, which std does not surface. UTC is acceptable for a
    // date-only value in the rare cases this matters.
    0
}

#[cfg(not(windows))]
fn local_offset_seconds() -> i64 {
    // SAFETY: `localtime_r` writes into the provided struct and is thread-safe
    // with separate buffers. `tm_gmtoff` is the offset east of UTC in seconds.
    #[repr(C)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: i64,
        tm_zone: *const u8,
    }
    extern "C" {
        fn localtime_r(timep: *const i64, result: *mut Tm) -> *mut Tm;
        fn tzset();
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    unsafe {
        tzset();
        let mut buffer = std::mem::zeroed::<Tm>();
        if localtime_r(&now, &mut buffer).is_null() {
            0
        } else {
            buffer.tm_gmtoff
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_between_counts_the_days_a_cheque_took_to_clear() {
        assert_eq!(days_between("2026-12-03", "2026-12-05").unwrap(), 2);
        assert_eq!(days_between("2026-12-05", "2026-12-03").unwrap(), -2);
        assert_eq!(days_between("2026-12-03", "2026-12-03").unwrap(), 0);
        // Across a month end, then across a leap day.
        assert_eq!(days_between("2026-11-30", "2026-12-01").unwrap(), 1);
        assert_eq!(days_between("2028-02-28", "2028-03-01").unwrap(), 2);
        assert!(days_between("2026-12-03", "not a date").is_err());
    }

    #[test]
    fn the_week_day_is_the_one_a_calendar_says() {
        assert_eq!(
            weekday("2026-04-01").unwrap(),
            2,
            "1 April 2026 is a Wednesday"
        );
        assert_eq!(
            weekday("2000-01-01").unwrap(),
            5,
            "1 January 2000 was a Saturday"
        );
        assert_eq!(
            weekday("2028-02-29").unwrap(),
            1,
            "29 February 2028 is a Tuesday"
        );
        assert_eq!(
            weekday("2100-12-31").unwrap(),
            4,
            "31 December 2100 is a Friday"
        );
        assert_eq!(
            weekday("1970-01-01").unwrap(),
            3,
            "the epoch was a Thursday"
        );
        assert!(weekday("2026-02-30").is_err(), "a day that is not a day");
    }

    #[test]
    fn a_february_is_twenty_eight_or_twenty_nine() {
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2028, 2), 29);
        assert_eq!(
            days_in_month(2000, 2),
            29,
            "divisible by 400 is a leap year"
        );
        assert_eq!(days_in_month(2100, 2), 28, "divisible by 100 is not");
        assert_eq!(days_in_month(2026, 4), 30);
        assert_eq!(days_in_month(2026, 12), 31);
    }

    #[test]
    fn round_trips_civil_days() {
        for days in [-20_000_i64, -1, 0, 1, 19_000, 20_500] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days, "failed for {days}");
        }
    }

    #[test]
    fn validates_dates() {
        assert!(validate("2026-04-01").is_ok());
        assert!(validate("2026-02-29").is_err()); // 2026 is not a leap year
        assert!(validate("2024-02-29").is_ok());
        assert!(validate("2026-13-01").is_err());
        assert!(validate("01-04-2026").is_err());
    }

    #[test]
    fn computes_indian_financial_year_start() {
        assert_eq!(fiscal_year_start_for("2026-12-26").unwrap(), "2026-04-01");
        assert_eq!(fiscal_year_start_for("2026-01-15").unwrap(), "2025-04-01");
        assert_eq!(fiscal_year_start_for("2026-04-01").unwrap(), "2026-04-01");
    }

    #[test]
    fn adds_days_across_month_ends_and_leap_days() {
        assert_eq!(add_days("2026-04-05", 30).unwrap(), "2026-05-05");
        assert_eq!(add_days("2026-11-30", 1).unwrap(), "2026-12-01");
        assert_eq!(add_days("2026-12-31", 1).unwrap(), "2027-01-01");
        assert_eq!(add_days("2028-02-28", 1).unwrap(), "2028-02-29");
        assert_eq!(add_days("2026-04-05", 0).unwrap(), "2026-04-05");
        assert_eq!(add_days("2026-04-05", -5).unwrap(), "2026-03-31");
        // A 366-day cadence lands on the same date next year, leap year or not.
        assert_eq!(add_days("2027-04-05", 366).unwrap(), "2028-04-05");
        assert!(add_days("not a date", 30).is_err());
    }

    #[test]
    fn adds_years_and_steps_back_a_day() {
        assert_eq!(add_years("2026-04-01", 1).unwrap(), "2027-04-01");
        assert_eq!(previous_day("2027-04-01").unwrap(), "2027-03-31");
        assert_eq!(previous_day("2026-01-01").unwrap(), "2025-12-31");
    }
}
