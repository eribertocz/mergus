//! Civil time, computed only here (MG-REQ-0154): dates of the proleptic Gregorian calendar,
//! RFC 3339 timestamps in UTC, the instants, ranges and grains of partition periods, and the
//! durations of project files.
//!
//! The crate has no clock and no timestamp type of its own: a time is its nanoseconds since
//! 1970-01-01T00:00:00Z, and a day is its number since 1970-01-01.

mod interval;
mod period;

pub use interval::{Interval, Unit};
pub use period::{Grain, Instant, Range, merge};

/// Seconds in a day.
const DAY: i64 = 86_400;

/// Nanoseconds per second.
const NANOS_PER_SECOND: i128 = 1_000_000_000;

/// Nanoseconds per millisecond.
const NANOS_PER_MILLI: i128 = 1_000_000;

/// The `(year, month, day)` of the day `days` after 1970-01-01 (H. Hinnant's
/// `civil_from_days`).
///
/// ```
/// use mergus_contracts::time::civil_from_days;
///
/// assert_eq!(civil_from_days(20_468), (2026, 1, 15));
/// ```
#[must_use]
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days.saturating_add(719_468);
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The days from 1970-01-01 to `year-month-day` (H. Hinnant's `days_from_civil`). `month` is
/// 1 to 12; a `day` past the end of its month counts on into the next one.
///
/// ```
/// use mergus_contracts::time::days_from_civil;
///
/// assert_eq!(days_from_civil(2026, 1, 15), 20_468);
/// assert_eq!(days_from_civil(2026, 2, 29), days_from_civil(2026, 3, 1));
/// ```
#[must_use]
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_index = (month + 9) % 12;
    let of_year = (153 * month_index + 2) / 5 + day - 1;
    let of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + of_year;
    era * 146_097 + of_era - 719_468
}

/// The days from 1970-01-01 to `year-month-day`, or `None` when there is no such date.
///
/// ```
/// use mergus_contracts::time::days_of_date;
///
/// assert_eq!(days_of_date(1970, 1, 2), Some(1));
/// assert_eq!(days_of_date(2026, 2, 29), None);
/// ```
#[must_use]
pub fn days_of_date(year: i64, month: i64, day: i64) -> Option<i64> {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (1..=last)
        .contains(&day)
        .then(|| days_from_civil(year, month, day))
}

/// The day `days` after 1970-01-01 as `YYYY-MM-DD`.
///
/// ```
/// use mergus_contracts::time::date_text;
///
/// assert_eq!(date_text(20_468), "2026-01-15");
/// ```
#[must_use]
pub fn date_text(days: i64) -> String {
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `seconds` after midnight as `HH:MM:SS`.
///
/// ```
/// use mergus_contracts::time::clock_text;
///
/// assert_eq!(clock_text(3_661), "01:01:01");
/// ```
#[must_use]
pub fn clock_text(seconds: i64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3_600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// The UTC day of `unix_nanos`, as `YYYY-MM-DD`.
///
/// ```
/// use mergus_contracts::time::utc_day;
///
/// assert_eq!(utc_day(0), "1970-01-01");
/// assert_eq!(utc_day(-1), "1969-12-31");
/// ```
#[must_use]
pub fn utc_day(unix_nanos: i128) -> String {
    date_text(split(unix_nanos).0)
}

/// Formats `unix_nanos` as `YYYY-MM-DDTHH:MM:SS.mmmZ`, rounded down to the millisecond, the
/// form of every time in a document (MG-REQ-0253.8, MG-REQ-0296.3).
///
/// ```
/// use mergus_contracts::time::rfc3339;
///
/// assert_eq!(rfc3339(1_999_999), "1970-01-01T00:00:00.001Z");
/// ```
#[must_use]
pub fn rfc3339(unix_nanos: i128) -> String {
    let (days, seconds) = split(unix_nanos);
    let millis = unix_nanos.rem_euclid(NANOS_PER_SECOND) / NANOS_PER_MILLI;
    format!("{}T{}.{millis:03}Z", date_text(days), clock_text(seconds))
}

/// Reads a time as [`rfc3339`] writes it, `YYYY-MM-DDTHH:MM:SS[.f]Z` with up to nine digits of
/// fraction, as nanoseconds since the epoch; `None` when `text` is not of that form or names
/// no valid time.
///
/// ```
/// use mergus_contracts::time::parse_rfc3339;
///
/// assert_eq!(parse_rfc3339("1970-01-01T00:00:01.5Z"), Some(1_500_000_000));
/// assert_eq!(parse_rfc3339("1970-01-01"), None);
/// ```
#[must_use]
pub fn parse_rfc3339(text: &str) -> Option<i128> {
    let read = Read::of(text).filter(|read| read.second < 60)?;
    let nanos: i128 = format!("{:0<9}", read.fraction).parse().ok()?;
    let seconds = read.days * DAY + read.minutes * 60 + read.second;
    Some(i128::from(seconds) * NANOS_PER_SECOND + nanos)
}

/// Whether `text` is a time in exactly the form [`rfc3339`] writes, with three digits of
/// fraction (MG-REQ-0253.8). A leap second, `:60`, is one.
///
/// ```
/// use mergus_contracts::time::is_rfc3339_millis;
///
/// assert!(is_rfc3339_millis("2026-01-15T10:00:00.000Z"));
/// assert!(!is_rfc3339_millis("2026-01-15T10:00:00Z"));
/// ```
#[must_use]
pub fn is_rfc3339_millis(text: &str) -> bool {
    Read::of(text).is_some_and(|read| read.fraction.len() == 3)
}

/// The days since the epoch of `unix_nanos` and the seconds after its midnight.
fn split(unix_nanos: i128) -> (i64, i64) {
    let seconds = unix_nanos.div_euclid(NANOS_PER_SECOND);
    let day = i128::from(DAY);
    // A day out of the range of `i64` is billions of years away: it stays at the limit.
    let limit = if seconds < 0 { i64::MIN } else { i64::MAX };
    let days = i64::try_from(seconds.div_euclid(day)).unwrap_or(limit);
    let of_day = i64::try_from(seconds.rem_euclid(day)).unwrap_or(0);
    (days, of_day)
}

/// The parts of an RFC 3339 text in UTC.
struct Read<'a> {
    /// The date, in days since the epoch.
    days: i64,
    /// The whole minutes after midnight.
    minutes: i64,
    /// The second, 0 to 60.
    second: i64,
    /// The digits after the point, at most nine; empty when there is none.
    fraction: &'a str,
}

impl<'a> Read<'a> {
    fn of(text: &'a str) -> Option<Self> {
        let (date, time) = text.strip_suffix('Z')?.split_once('T')?;
        let (time, fraction) = time.split_once('.').unwrap_or((time, ""));
        let [year, month, day] = fields(date, '-', [4, 2, 2])?;
        let [hour, minute, second] = fields(time, ':', [2, 2, 2])?;
        let digits = fraction.len() <= 9 && fraction.bytes().all(|byte| byte.is_ascii_digit());
        if hour > 23 || minute > 59 || second > 60 || !digits {
            return None;
        }
        Some(Self {
            days: days_of_date(year, month, day)?,
            minutes: hour * 60 + minute,
            second,
            fraction,
        })
    }
}

/// The numbers of `text` split by `separator`, each of exactly its count of digits.
fn fields(text: &str, separator: char, widths: [usize; 3]) -> Option<[i64; 3]> {
    let mut parts = text.split(separator);
    let mut values = [0; 3];
    for (value, width) in values.iter_mut().zip(widths) {
        *value = number(parts.next()?, width)?;
    }
    parts.next().is_none().then_some(values)
}

/// The number `text` writes with exactly `width` digits.
fn number(text: &str, width: usize) -> Option<i64> {
    (text.len() == width && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}
