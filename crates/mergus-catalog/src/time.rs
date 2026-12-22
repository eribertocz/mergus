//! Times of the manifest: RFC 3339 in UTC with milliseconds (MG-REQ-0253.8), written and read
//! back, and the end of the rollback window (MG-REQ-0255).

use std::time::Duration;

use mergus_contracts::time;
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
    time::rfc3339(time.unix_nanos())
}

/// Reads a time as [`rfc3339`] writes it, `YYYY-MM-DDTHH:MM:SS[.f]Z` in UTC with up to nine
/// digits of fraction, such as the `data_as_of` of a manifest entry (MG-REQ-0253.8); `None`
/// when `text` is not of that form or names no valid date.
#[must_use]
pub fn parse_rfc3339(text: &str) -> Option<Timestamp> {
    time::parse_rfc3339(text).map(Timestamp::from_unix_nanos)
}

/// `time` rounded down to the millisecond.
pub(crate) fn truncate(time: Timestamp) -> Timestamp {
    let nanos = time.unix_nanos();
    Timestamp::from_unix_nanos(nanos - nanos.rem_euclid(NANOS_PER_MILLI))
}
