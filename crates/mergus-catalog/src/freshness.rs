//! The `freshness` of a table entry (MG-REQ-0259).

use mergus_contracts::generated::mergus_manifest_v1::Freshness;
use mergus_ports::Timestamp;

use crate::time::{parse_rfc3339, rfc3339, truncate};

/// Nanoseconds per minute.
const NANOS_PER_MINUTE: i128 = 60_000_000_000;

/// The freshness of a table at its publication.
#[derive(Clone, Debug, PartialEq)]
pub struct TableFreshness {
    /// The member `freshness` of its entry: absent members are `None`, never null
    /// (MG-REQ-0253.6).
    pub freshness: Freshness,
    /// Whether the age of its data at publication already exceeds `fresh`: its
    /// `health.status` is then `stale` (MG-REQ-0259.3).
    pub stale: bool,
}

/// Why a freshness cannot be given.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FreshnessError {
    /// The declared `fresh` is not a positive integer followed by `m`, `h` or `d`
    /// (MG-REQ-0366.5).
    #[error("`{0}` is not a freshness target: a positive integer followed by `m`, `h` or `d`")]
    Duration(String),
}

/// Returns the freshness of a table published at `published_at` (MG-REQ-0259).
///
/// `data_as_of` is the `_extracted_at` of the newest raw load its rows were built from, or
/// `None` for a `connect` or `live` table and a table with no raw load; it is written
/// truncated to the millisecond (MG-REQ-0259.1). `fresh` is the model's target as declared,
/// such as `6h`, or `None` (MG-REQ-0259.2). The table is stale when the publication time
/// minus `data_as_of`, both at the millisecond, exceeds `fresh` (MG-REQ-0259.3).
///
/// # Errors
///
/// Fails with [`FreshnessError::Duration`] when `fresh` is not a duration of MG-REQ-0366.5.
pub fn freshness(
    data_as_of: Option<Timestamp>,
    fresh: Option<&str>,
    published_at: Timestamp,
) -> Result<TableFreshness, FreshnessError> {
    let target = fresh
        .map(|text| minutes(text).ok_or_else(|| FreshnessError::Duration(text.to_owned())))
        .transpose()?;
    let stale = match (data_as_of, target) {
        (Some(as_of), Some(minutes)) => {
            let age = truncate(published_at).unix_nanos() - truncate(as_of).unix_nanos();
            age > minutes.saturating_mul(NANOS_PER_MINUTE)
        }
        _ => false,
    };
    Ok(TableFreshness {
        freshness: Freshness {
            data_as_of: data_as_of.map(rfc3339),
            fresh: fresh.map(str::to_owned),
        },
        stale,
    })
}

/// Whether a table whose entry has the member `member` is older than its target at `at`
/// (MG-REQ-0259.3): its `data_as_of` read back, judged by [`freshness`] as at a publication
/// at `at`. A table without `data_as_of` or `fresh`, or with one that cannot be read, is not
/// (MG-REQ-1121.2, MG-REQ-1121.3).
#[must_use]
pub fn stale_at(member: &Freshness, at: Timestamp) -> bool {
    let Some(data_as_of) = member.data_as_of.as_deref().and_then(parse_rfc3339) else {
        return false;
    };
    freshness(Some(data_as_of), member.fresh.as_deref(), at).is_ok_and(|judged| judged.stale)
}

/// The minutes of a duration of MG-REQ-0366.5: a positive integer followed by `m`, `h` or
/// `d`.
fn minutes(text: &str) -> Option<i128> {
    let unit = match text.as_bytes().last()? {
        b'm' => 1,
        b'h' => 60,
        b'd' => 1_440,
        _ => return None,
    };
    let digits = &text[..text.len() - 1];
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let count: i128 = digits.parse().ok()?;
    (count > 0).then(|| count.saturating_mul(unit))
}
