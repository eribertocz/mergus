//! The health of a table of a manifest: its freshness and its quality, at publication and
//! when `mergus status` checks it (MG-REQ-1121.2, MG-REQ-1121.3).

use mergus_contracts::generated::mergus_manifest_v1::{Health, HealthStatus, QualityStatus, Table};
use mergus_ports::Timestamp;

use crate::time::parse_rfc3339;

/// Nanoseconds in a millisecond.
const NANOS_PER_MILLI: i128 = 1_000_000;

/// Nanoseconds in a minute.
const NANOS_PER_MINUTE: i128 = 60_000_000_000;

/// What joins several reasons of one table (MG-REQ-1121.2).
pub(crate) const SEPARATOR: &str = "; ";

/// `data as of <data_as_of>, older than <fresh>` when the age of `table` at `now`, `now`
/// minus `freshness.data_as_of` at the millisecond, exceeds `freshness.fresh`; `None` when
/// it does not, or the table lacks either member or one is not readable (MG-REQ-1121.2).
#[must_use]
pub(crate) fn freshness_reason(table: &Table, now: Timestamp) -> Option<String> {
    let data_as_of = table.freshness.data_as_of.as_deref()?;
    let fresh = table.freshness.fresh.as_deref()?;
    let as_of = parse_rfc3339(data_as_of)?;
    let target = minutes(fresh)?;
    let age = millis(now).saturating_sub(millis(as_of));
    (age > target.saturating_mul(NANOS_PER_MINUTE))
        .then(|| format!("data as of {data_as_of}, older than {fresh}"))
}

/// `<n> tests warned` when the `quality.status` of `table` is `warned`, `n` its `warned`
/// count (MG-REQ-1121.2).
#[must_use]
pub(crate) fn quality_reason(table: &Table) -> Option<String> {
    (table.quality.status == QualityStatus::Warned)
        .then(|| format!("{} tests warned", table.quality.warned))
}

/// The `health` of `table` published at `now` (MG-REQ-1121.3): `stale` when it is older
/// than its freshness target, else `degraded` when its quality warned, else `healthy`; the
/// reason is the text of MG-REQ-1121.2, its reasons joined by `; `, absent when healthy.
#[must_use]
pub fn publication_health(table: &Table, now: Timestamp) -> Health {
    let freshness = freshness_reason(table, now);
    let quality = quality_reason(table);
    let status = if freshness.is_some() {
        HealthStatus::Stale
    } else if quality.is_some() {
        HealthStatus::Degraded
    } else {
        HealthStatus::Healthy
    };
    let reasons: Vec<String> = freshness.into_iter().chain(quality).collect();
    Health {
        status,
        reason: (!reasons.is_empty()).then(|| reasons.join(SEPARATOR)),
    }
}

/// `time` rounded down to the millisecond, in nanoseconds.
fn millis(time: Timestamp) -> i128 {
    time.unix_nanos().div_euclid(NANOS_PER_MILLI) * NANOS_PER_MILLI
}

/// The minutes of a freshness target: a positive integer followed by `m`, `h` or `d`
/// (MG-REQ-0366.5).
fn minutes(text: &str) -> Option<i128> {
    let unit = match text.chars().last()? {
        'm' => 1,
        'h' => 60,
        'd' => 1_440,
        _ => return None,
    };
    // The unit is one ASCII byte, so the digits end one byte before the end.
    let digits = text.get(..text.len().saturating_sub(1))?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let count: i128 = digits.parse().ok()?;
    (count > 0).then(|| count.saturating_mul(unit))
}

#[cfg(test)]
mod tests {
    use super::minutes;

    #[test]
    fn reads_freshness_targets() {
        assert_eq!(minutes("15m"), Some(15));
        assert_eq!(minutes("6h"), Some(360));
        assert_eq!(minutes("2d"), Some(2_880));
        for wrong in ["", "h", "0h", "1w", "-1h", "1.5h", "é"] {
            assert_eq!(minutes(wrong), None, "{wrong}");
        }
    }
}
