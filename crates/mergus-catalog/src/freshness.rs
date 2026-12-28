//! The `freshness` of a table entry (MG-REQ-0259).

use mergus_contracts::generated::mergus_manifest_v1::Freshness;
use mergus_contracts::time::{Interval, Unit};
use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::Timestamp;

use crate::time::{parse_rfc3339, rfc3339, truncate};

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
    /// The declared `fresh` is not a duration in minutes, hours or days (MG-REQ-0384.1).
    Duration(String),
}

impl Told for FreshnessError {
    fn text(&self) -> Text {
        match self {
            Self::Duration(detail) => text!("catalog-duration", detail),
        }
    }
}

displayed!(FreshnessError);

/// Returns the freshness of a table published at `published_at` (MG-REQ-0259).
///
/// `data_as_of` is the `_extracted_at` of the newest raw load its rows were built from, or
/// `None` for a `connect` or `live` table and a table with no raw load; it is written
/// truncated to the millisecond (MG-REQ-0259.1). `fresh` is the model's target as declared,
/// such as `6 hours`, or `None`, and is written as `6h` (MG-REQ-0259.2). The table is stale
/// when the publication time minus `data_as_of`, both at the millisecond, exceeds `fresh`
/// (MG-REQ-0259.3).
///
/// # Errors
///
/// Fails with [`FreshnessError::Duration`] when `fresh` is not a duration of MG-REQ-0384.1.
pub fn freshness(
    data_as_of: Option<Timestamp>,
    fresh: Option<&str>,
    published_at: Timestamp,
) -> Result<TableFreshness, FreshnessError> {
    let target = fresh
        .map(|text| {
            Interval::parse(text)
                .filter(|target| target.shortest_unit() >= Unit::Minute)
                .ok_or_else(|| FreshnessError::Duration(text.to_owned()))
        })
        .transpose()?;
    let stale = match (data_as_of, &target) {
        (Some(as_of), Some(target)) => exceeds(as_of, target, published_at),
        _ => false,
    };
    Ok(TableFreshness {
        freshness: Freshness {
            data_as_of: data_as_of.map(rfc3339),
            fresh: target.as_ref().map(Interval::compact),
        },
        stale,
    })
}

/// Whether a table whose entry has the member `member` is older than its target at `at`
/// (MG-REQ-0259.3): its `data_as_of` and its `fresh`, such as `6h`, read back and judged as at a
/// publication at `at`. A table without `data_as_of` or `fresh`, or with one that cannot be read,
/// is not (MG-REQ-1121.2, MG-REQ-1121.3).
#[must_use]
pub fn stale_at(member: &Freshness, at: Timestamp) -> bool {
    let Some(data_as_of) = member.data_as_of.as_deref().and_then(parse_rfc3339) else {
        return false;
    };
    let target = member.fresh.as_deref().and_then(Interval::from_compact);
    target.is_some_and(|target| exceeds(data_as_of, &target, at))
}

/// Whether the time from `as_of` to `at`, both at the millisecond, exceeds `target`.
fn exceeds(as_of: Timestamp, target: &Interval, at: Timestamp) -> bool {
    let age = truncate(at).unix_nanos() - truncate(as_of).unix_nanos();
    u128::try_from(age).is_ok_and(|age| age > target.duration().as_nanos())
}
