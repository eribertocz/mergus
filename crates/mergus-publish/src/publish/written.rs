//! Writing the tables of a publication, each at its level.

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::{VersionRef, WriteMode};
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use mergus_contracts::text;

use super::error::{PublicationStep, PublishError};
use super::results::GoldTable;
use super::stage::Stage6;
use super::store::PublicationStore;
use super::summary::Written;

/// The step of what this module writes.
const STEP: PublicationStep = PublicationStep::Commit;

/// The level of each table, in the order of `tables`, before any step runs.
pub(super) fn levels(
    stage: &Stage6<'_>,
    tables: &[GoldTable<'_>],
) -> Result<Vec<TableLevel>, PublishError> {
    tables
        .iter()
        .map(|table| {
            stage
                .levels
                .get(&table.model)
                .copied()
                .ok_or_else(|| PublishError::NoLevel {
                    model: table.model.clone(),
                })
        })
        .collect()
}

/// Writes every candidate of `tables` for the one commit of the publication, and returns the entry
/// of each with the version that commit makes when this run wrote it, and the names of those it
/// only wrote again: a table that keeps its entry has the rows of it, which another publication,
/// withdrawn since, can have replaced in the store.
pub(super) fn write(
    stage: &Stage6<'_>,
    gold: &mut dyn PublicationStore,
    tables: Vec<GoldTable<'_>>,
) -> Result<(Written, BTreeSet<String>), PublishError> {
    let reading = PublishError::gold(stage.location, STEP, text!("publish-to-be-read"));
    let held = gold.stored().map_err(reading)?;
    let (mut entries, mut again) = (Vec::with_capacity(tables.len()), BTreeSet::new());
    for GoldTable { entry, write, .. } in tables {
        let physical = &entry.physical;
        let rows = match write {
            Some((mode, rows)) => Some((mode, rows.open()?)),
            None => replaced(stage, &entry, &held)
                .map(|version| {
                    again.insert(entry.name.clone());
                    let reading = text!(
                        "publish-to-read-at",
                        table = physical,
                        version = version.as_str()
                    );
                    let rows = gold.read_at(physical, &version);
                    rows.map_err(PublishError::gold(stage.location, STEP, reading))
                })
                .transpose()?
                .map(|rows| (WriteMode::Replace, rows)),
        };
        let written = rows.is_some().then(VersionRef::next);
        if let Some((mode, rows)) = rows {
            let writing = text!("publish-to-write", table = physical);
            gold.write(physical, mode, rows)
                .map_err(PublishError::gold(stage.location, STEP, writing))?;
        }
        entries.push((entry, written));
    }
    Ok((entries, again))
}

/// The version whose rows `entry`, which this run does not write, says it has, when the store
/// `held` those of another result in its table.
fn replaced(
    stage: &Stage6<'_>,
    entry: &Table,
    held: &BTreeMap<String, String>,
) -> Option<VersionRef> {
    let of_prod = stage.copied.contains(&entry.name) || stage.reused.contains(&entry.name);
    let own = entry.fingerprint.as_ref().filter(|_| !of_prod)?;
    let version = entry.data_version.as_deref()?;
    (held.get(&entry.physical)? != own).then(|| VersionRef::new(version))
}
