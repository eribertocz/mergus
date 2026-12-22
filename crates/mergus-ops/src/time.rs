//! UTC timestamps as RFC 3339 text and days (MG-REQ-0296.3, MG-REQ-1104.4).

use mergus_contracts::time;
use mergus_ports::Timestamp;

/// Formats `time` as `YYYY-MM-DDTHH:MM:SS.mmmZ`, rounded down to the millisecond.
#[must_use]
pub fn rfc3339(time: Timestamp) -> String {
    time::rfc3339(time.unix_nanos())
}

/// The UTC day of `time`, as `YYYY-MM-DD`.
#[must_use]
pub fn day(time: Timestamp) -> String {
    time::utc_day(time.unix_nanos())
}

#[cfg(test)]
mod tests {
    use mergus_ports::Timestamp;

    use super::{day, rfc3339};

    #[test]
    fn formats_utc_milliseconds_and_days() {
        let time = Timestamp::from_unix_nanos(1_795_389_314_123_456_789);
        assert_eq!(rfc3339(time), "2026-11-22T23:15:14.123Z");
        assert_eq!(day(time), "2026-11-22");
        assert_eq!(day(Timestamp::from_unix_nanos(-1)), "1969-12-31");
    }
}
