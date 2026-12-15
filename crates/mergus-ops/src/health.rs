//! The health of a table of a manifest: its freshness and its quality, at publication and
//! when `mergus status` checks it (MG-REQ-1121.2, MG-REQ-1121.3). Whether a table is older
//! than its freshness target is judged by the caller, with `mergus_catalog::stale_at`.

use mergus_contracts::generated::mergus_manifest_v1::{Health, HealthStatus, QualityStatus, Table};

/// `data as of <data_as_of>, older than <fresh>` when `stale`, the verdict on the age of
/// `table` (MG-REQ-1121.2).
#[must_use]
pub(crate) fn freshness_reason(table: &Table, stale: bool) -> Option<String> {
    let data_as_of = table.freshness.data_as_of.as_deref()?;
    let fresh = table.freshness.fresh.as_deref()?;
    stale.then(|| format!("data as of {data_as_of}, older than {fresh}"))
}

/// `<n> tests warned` when the `quality.status` of `table` is `warned`, `n` its `warned`
/// count (MG-REQ-1121.2).
#[must_use]
pub(crate) fn quality_reason(table: &Table) -> Option<String> {
    (table.quality.status == QualityStatus::Warned)
        .then(|| format!("{} tests warned", table.quality.warned))
}

/// The `health` of `table` at its publication, `stale` saying whether it is then older than
/// its freshness target (MG-REQ-1121.3): `stale`, else `degraded` when its quality warned,
/// else `healthy`; the reason is the text of MG-REQ-1121.2, its reasons joined by `; `,
/// absent when healthy.
#[must_use]
pub fn publication_health(table: &Table, stale: bool) -> Health {
    let freshness = freshness_reason(table, stale);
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
        reason: (!reasons.is_empty()).then(|| reasons.join("; ")),
    }
}
