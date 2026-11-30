//! Times of the manifest: RFC 3339 in UTC with milliseconds (MG-REQ-0253.8), and the end of
//! the rollback window (MG-REQ-0255).

use std::time::Duration;

use mergus_ports::Timestamp;

/// The rollback window of an environment that sets none: 7 days (MG-REQ-0904).
pub const DEFAULT_ROLLBACK_WINDOW: Duration = Duration::from_secs(7 * 86_400);

/// Nanoseconds per millisecond.
const NANOS_PER_MILLI: i128 = 1_000_000;

/// Returns `readable_until` of a manifest published at `published_at` in an environment
/// whose rollback window is `window`: the publication time plus the window, at the
/// millisecond of `published_at` (MG-REQ-0255).
///
/// It is written into the manifest once; a later change of the window never changes a
/// manifest already published.
#[must_use]
pub fn readable_until(published_at: Timestamp, window: Duration) -> Timestamp {
    let window = i128::try_from(window.as_nanos()).unwrap_or(i128::MAX);
    Timestamp::from_unix_nanos(truncate(published_at).unix_nanos().saturating_add(window))
}

/// Formats `time` as `YYYY-MM-DDTHH:MM:SS.mmmZ`, rounded down to the millisecond
/// (MG-REQ-0253.8).
#[must_use]
pub fn rfc3339(time: Timestamp) -> String {
    let millis = time.unix_nanos().div_euclid(NANOS_PER_MILLI);
    let seconds = millis.div_euclid(1_000);
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3_600,
        of_day / 60 % 60,
        of_day % 60,
        millis.rem_euclid(1_000)
    )
}

/// `time` rounded down to the millisecond.
pub(crate) fn truncate(time: Timestamp) -> Timestamp {
    let nanos = time.unix_nanos();
    Timestamp::from_unix_nanos(nanos - nanos.rem_euclid(NANOS_PER_MILLI))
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
