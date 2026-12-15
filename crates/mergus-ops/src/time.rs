//! UTC timestamps as RFC 3339 text, read and written, and days (MG-REQ-0296.3,
//! MG-REQ-1104.4).

use mergus_ports::Timestamp;

/// Formats `time` as `YYYY-MM-DDTHH:MM:SS.mmmZ`, rounded down to the millisecond.
#[must_use]
pub fn rfc3339(time: Timestamp) -> String {
    let millis = time.unix_nanos().div_euclid(1_000_000);
    let seconds = millis.div_euclid(1_000);
    let of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil(seconds.div_euclid(86_400));
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3_600,
        of_day / 60 % 60,
        of_day % 60,
        millis.rem_euclid(1_000)
    )
}

/// The UTC day of `time`, as `YYYY-MM-DD`.
#[must_use]
pub fn day(time: Timestamp) -> String {
    let days = time.unix_nanos().div_euclid(86_400_000_000_000);
    let (year, month, day) = civil(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Parses `YYYY-MM-DDTHH:MM:SS[.f]Z`, in UTC, with up to nine digits of fraction; `None`
/// when `text` is not of that form or names no valid date.
#[must_use]
pub(crate) fn parse_rfc3339(text: &str) -> Option<Timestamp> {
    let text = text.strip_suffix('Z')?;
    let (date, time) = text.split_once('T')?;
    let (time, fraction) = time.split_once('.').unwrap_or((time, ""));
    let date = fields(date, '-', [4, 2, 2])?;
    let time = fields(time, ':', [2, 2, 2])?;
    let (year, month, day) = (date[0], date[1], date[2]);
    if !(1..=12).contains(&month) || day < 1 || day > days_in(year, month) {
        return None;
    }
    if time[0] > 23 || time[1] > 59 || time[2] > 59 {
        return None;
    }
    if fraction.len() > 9 || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let nanos: i128 = format!("{fraction:0<9}").parse().ok()?;
    let seconds =
        days_from_civil(year, month, day) * 86_400 + time[0] * 3_600 + time[1] * 60 + time[2];
    Some(Timestamp::from_unix_nanos(seconds * 1_000_000_000 + nanos))
}

/// The numbers of `text` split by `separator`, each of exactly its count of digits.
fn fields(text: &str, separator: char, widths: [usize; 3]) -> Option<[i128; 3]> {
    let mut parts = text.split(separator);
    let mut values = [0; 3];
    for (value, width) in values.iter_mut().zip(widths) {
        let part = parts.next()?;
        if part.len() != width || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        *value = part.parse().ok()?;
    }
    parts.next().is_none().then_some(values)
}

/// The days of `month` in `year`.
fn days_in(year: i128, month: i128) -> i128 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The days from 1970-01-01 to the proleptic Gregorian date `year-month-day` (H. Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i128, month: i128, day: i128) -> i128 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_index = if month > 2 { month - 3 } else { month + 9 };
    let of_year = (153 * month_index + 2) / 5 + day - 1;
    let of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + of_year;
    era * 146_097 + of_era - 719_468
}

/// The proleptic Gregorian date of the day `days` after 1970-01-01 (H. Hinnant's
/// `civil_from_days`).
fn civil(days: i128) -> (i128, i128, i128) {
    let shifted = days + 719_468;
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
    let year = year_of_era + era * 400 + i128::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use mergus_ports::Timestamp;

    use super::{day, parse_rfc3339, rfc3339};

    #[test]
    fn formats_utc_milliseconds_and_days() {
        let time = Timestamp::from_unix_nanos(1_795_389_314_123_456_789);
        assert_eq!(rfc3339(time), "2026-11-22T23:15:14.123Z");
        assert_eq!(day(time), "2026-11-22");
        assert_eq!(day(Timestamp::from_unix_nanos(-1)), "1969-12-31");
    }

    #[test]
    fn parses_what_it_formats() {
        for nanos in [
            0,
            -1_000_000,
            1_795_389_314_123_000_000,
            951_782_400_000_000_000,
        ] {
            let time = Timestamp::from_unix_nanos(nanos);
            assert_eq!(parse_rfc3339(&rfc3339(time)), Some(time));
        }
        let whole = parse_rfc3339("2026-11-22T23:15:14Z");
        assert_eq!(
            whole,
            Some(Timestamp::from_unix_nanos(1_795_389_314_000_000_000))
        );
        let wrong = [
            "2026-11-22 23:15:14Z",
            "2026-11-22T23:15:14",
            "2026-13-01T00:00:00Z",
            "2026-02-29T00:00:00Z",
            "2026-11-22T24:00:00Z",
            "2026-11-22T23:15:14.1234567890Z",
            "2026-1-22T23:15:14Z",
        ];
        for text in wrong {
            assert_eq!(parse_rfc3339(text), None, "{text}");
        }
    }
}
