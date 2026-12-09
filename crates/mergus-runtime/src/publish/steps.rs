//! Steps 2, 3, 5 and 6 of stage 6: the commit of the candidates, the integrity checks, the
//! manifest entries and the catalog documents.

use mergus_adapter::{StorageAdapter, VersionRef, WriteMode};
use mergus_catalog::ManifestId;
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};

use super::conform::conform;
use super::error::{PublicationStep, PublishError};
use super::evidence::withdraw;
use super::lineage::qualities;
use super::manifest::entries;
use super::pending::Restored;
use super::stage::{Documents, GoldTable, PublicationChecks, Stage6, Verified};
use super::write::write_documents;

/// Step 5: the identifier of the new manifest, and the entry of each table at `version`,
/// with its token, pin and quality.
pub(super) fn step5(
    stage: &Stage6<'_>,
    gold: &dyn StorageAdapter,
    written: Written,
    levels: &[TableLevel],
    models: &[String],
    version: &VersionRef,
) -> Result<(ManifestId, Vec<Table>), PublishError> {
    let manifest_id = ManifestId::draw(stage.random);
    let previous = stage.previous;
    let recomputed: Vec<bool> = written.iter().map(|(_, written)| *written).collect();
    let mut tables = entries(
        stage.location,
        gold,
        written,
        levels,
        version,
        previous,
        &manifest_id,
    )?;
    qualities(stage.lineage, models, &recomputed, previous, &mut tables);
    Ok((manifest_id, tables))
}

/// Step 3: the integrity checks of `version`, which block under `strict_integrity` when one
/// returned rows (MG-REQ-0805.1). Step 4 builds no summary table in this phase.
pub(super) fn verify(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
) -> Result<Verified, PublishError> {
    let verified = checks
        .check_integrity(version)
        .map_err(PublishError::check(PublicationStep::Integrity))?;
    if stage.strict_integrity
        && let Some(failure) = verified.integrity.strict_failure()
    {
        return Err(PublishError::Check {
            step: PublicationStep::Integrity,
            failure,
        });
    }
    Ok(verified)
}

/// Step 6: builds the catalog documents, checks them, withdraws the evidence Mergus cannot
/// vouch for (MG-REQ-0903) and stores them.
pub(super) fn evidence(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
    verified: &Verified,
    tables: &[Table],
) -> Result<Documents, PublishError> {
    let mut documents = checks
        .documents(version, verified, tables)
        .map_err(PublishError::check(PublicationStep::Documents))?;
    conform(stage.catalog, &documents)?;
    if let Some(state) = withdraw(&documents.state, tables)? {
        documents.state = state;
        conform(stage.catalog, &documents)?;
    }
    write_documents(stage.catalog, &documents)?;
    Ok(documents)
}

/// The level of each table, in the order of `tables`, before any step runs.
pub(super) fn levels(
    stage: &Stage6<'_>,
    tables: &[GoldTable],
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

/// Each table's entry after step 2, and whether the run wrote it.
pub(super) type Written = Vec<(Table, bool)>;

/// Step 2: writes every candidate, then commits them all at once with the `restored`
/// tables, which count as written. A table the previous manifest does not name is written
/// with `replace`, so rows a failed run left in it never reach readers (MG-REQ-0902.3).
pub(super) fn commit(
    stage: &Stage6<'_>,
    gold: &mut dyn StorageAdapter,
    tables: Vec<GoldTable>,
    restored: &Restored,
) -> Result<(VersionRef, Written), PublishError> {
    let step = PublicationStep::Commit;
    let mut entries = Vec::with_capacity(tables.len());
    for table in tables {
        let physical = &table.entry.physical;
        let written = table.write.is_some() || restored.tables.contains(physical);
        if let Some((mode, data)) = table.write {
            let named = stage
                .previous
                .is_some_and(|previous| previous.names(physical));
            let mode = if named { mode } else { WriteMode::Replace };
            let writing = format!("write `{physical}`");
            gold.write(physical, mode, data)
                .map_err(PublishError::gold(stage.location, step, &writing))?;
        }
        entries.push((table.entry, written));
    }
    let version = gold
        .commit()
        .map_err(PublishError::gold(stage.location, step, "commit"))?;
    Ok((version, entries))
}
