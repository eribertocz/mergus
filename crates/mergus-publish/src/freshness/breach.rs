//! What the freshness of the gold tables says to the alerts (MG-REQ-0732).

use std::collections::BTreeSet;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ops::FreshnessFacts;
use mergus_ops::alerts::{AlertKind, Findings, Incident, Resolved};
use mergus_ports::Timestamp;

use super::{FreshTable, Judged, judge};

/// The tables of `tables` in breach at `now` by `facts`, and those out of it: one whose age is not
/// known is in neither (MG-REQ-0731.1).
#[must_use]
pub fn in_breach<'t>(
    tables: &'t [FreshTable],
    facts: &FreshnessFacts,
    now: Timestamp,
) -> (Vec<&'t FreshTable>, Vec<&'t FreshTable>) {
    let known = tables
        .iter()
        .map(|table| (table, judge(table, facts, now)))
        .filter(|(_, judged)| judged.breach || judged.age.is_some());
    let (breached, fresh): (Vec<_>, Vec<_>) = known.partition(|(_, judged)| judged.breach);
    let table = |(table, _): (&'t FreshTable, Judged)| table;
    (
        breached.into_iter().map(table).collect(),
        fresh.into_iter().map(table).collect(),
    )
}

/// The incidents of `breached` and the resolutions of `fresh` (MG-REQ-0732, MG-REQ-1125.1):
/// a `freshness_breach` rooted at the table, affecting it and its downstream tables in the
/// current manifest `manifest`.
#[must_use]
pub fn breach_findings(
    manifest: &MergusManifest,
    breached: &[&FreshTable],
    fresh: &[&FreshTable],
) -> Findings {
    let published: BTreeSet<&str> = manifest
        .tables
        .iter()
        .map(|table| table.name.as_str())
        .collect();
    let opened = breached
        .iter()
        .filter(|table| published.contains(table.table.as_str()))
        .filter_map(|table| {
            let affected = std::iter::once(table.table.clone())
                .chain(
                    table
                        .downstream()
                        .into_iter()
                        .filter(|name| published.contains(name.as_str())),
                )
                .collect();
            Incident::coded(
                AlertKind::FreshnessBreach,
                &table.table,
                affected,
                table.owner.clone(),
            )
        })
        .collect();
    let resolved = fresh
        .iter()
        .map(|table| Resolved {
            kind: AlertKind::FreshnessBreach,
            model: Some(table.table.clone()),
        })
        .collect();
    Findings {
        opened,
        resolved,
        duration_ms: None,
    }
}
