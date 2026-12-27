//! The health of a table of a manifest: its freshness and its quality, at publication and
//! when `mergus status` checks it (MG-REQ-1121.2, MG-REQ-1121.3). Whether a table is in
//! breach of its freshness target is judged by the caller (MG-REQ-0732.1).

use mergus_contracts::generated::mergus_manifest_v1::{Health, HealthStatus, QualityStatus, Table};
use mergus_contracts::text;

/// The freshness reason of a table in breach: `inputs last checked <time>, older than
/// <fresh>`, `<time>` the oldest time its raw inputs were last checked (MG-REQ-1121.2).
#[must_use]
pub fn breach_reason(checked_at: &str, fresh: &str) -> String {
    text!("ops-inputs-last-checked", checked_at, fresh).to_string()
}

/// `<n> tests warned` when the `quality.status` of `table` is `warned`, `n` its `warned`
/// count (MG-REQ-1121.2).
#[must_use]
pub(crate) fn quality_reason(table: &Table) -> Option<String> {
    (table.quality.status == QualityStatus::Warned)
        .then(|| text!("ops-tests-warned", warned = table.quality.warned).to_string())
}

/// The `health` of `table` at its publication, `breach` the reason of [`breach_reason`] when
/// it is then in breach (MG-REQ-1121.3, MG-REQ-0259.3): `stale`, else `degraded` when its
/// quality warned, else `healthy`; the reason is the text of MG-REQ-1121.2, its reasons
/// joined by `; `, absent when healthy.
#[must_use]
pub fn publication_health(table: &Table, breach: Option<&str>) -> Health {
    let freshness = breach.map(str::to_owned);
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
