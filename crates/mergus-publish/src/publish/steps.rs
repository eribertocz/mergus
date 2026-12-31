//! Steps 5 to 8 of stage 6, and the helpers of steps 2 and 3: the commit of the candidates,
//! the integrity checks, the manifest entries, the catalog documents and the pointer.

use mergus_adapter::{StorageAdapter, VersionRef, WriteMode};
use mergus_catalog::ManifestId;
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use mergus_contracts::text;
use mergus_ops::publication_health;
use mergus_plan::StepFailure;

use super::conform::conform;
use super::error::{PublicationStep, PublishError};
use super::evidence::withdraw;
use super::lineage::qualities;
use super::manifest::entries;
use super::pending::{Restored, settle};
use super::stage::{
    Documents, GoldTable, PublicationChecks, Published, Stage6, Stop, Verified, proceed,
};
use super::summary::{Entries, Written, follow_bases};
use super::write::{Body, fits, write_documents, write_manifest};

/// The code of a table copied from `prod` that `prod` wrote since the run planned
/// (MG-REQ-1209.1).
pub const PROD_MOVED: &str = "MG-1207";

/// Steps 5 to 8, after step 4 committed the summaries at `version`: the entries, the catalog
/// documents, the manifest and the pointer, then the records this run restored are settled.
pub(super) fn finish(
    stage: &Stage6<'_>,
    gold: &mut dyn StorageAdapter,
    checks: &mut dyn PublicationChecks,
    entries_of: &Entries,
    verified: Verified,
    version: &VersionRef,
    restored: &Restored,
) -> Result<Published, Stop> {
    let manifest_id = ManifestId::draw(stage.random);
    let now = stage.clock.now();
    let of = (entries_of, &verified, &manifest_id);
    let ((tables, documents), version) = fitting(stage, gold, checks, of, version)?;
    write_documents(stage.catalog, stage.witness, &documents)?;
    proceed(stage)?;
    let body = Body {
        manifest_id: &manifest_id,
        previous: stage.previous,
        documents: &documents,
        tables,
        expected: &entries_of.expected,
        version: &version,
        now,
    };
    write_manifest(stage, body)?;
    settle(stage, restored);
    let mut omitted = verified.integrity.omitted;
    omitted.extend(verified.summaries.omitted);
    Ok(Published {
        manifest_id,
        version,
        omitted,
    })
}

/// The entries and the catalog documents of the publication `manifest_id`, with the version they
/// name: `version`, or, when its snapshot already has other documents, one of their own
/// (MG-REQ-0211.2).
fn fitting(
    stage: &Stage6<'_>,
    gold: &mut dyn StorageAdapter,
    checks: &mut dyn PublicationChecks,
    (entries_of, verified, manifest_id): (&Entries, &Verified, &ManifestId),
    version: &VersionRef,
) -> Result<((Vec<Table>, Documents), VersionRef), Stop> {
    let of = (entries_of, verified);
    let found = described(stage, gold, checks, of, (manifest_id, version))?;
    if fits(stage.catalog, &found.1)? {
        return Ok((found, version.clone()));
    }
    let own = gold.snapshot().map_err(PublishError::gold(
        stage.location,
        PublicationStep::Documents,
        text!("publish-to-commit"),
    ))?;
    let found = described(stage, gold, checks, of, (manifest_id, &own))?;
    Ok((found, own))
}

/// Steps 5 and 6 of the publication `manifest_id` at `version`, but for the writes: the entry
/// of each table and the catalog documents.
fn described(
    stage: &Stage6<'_>,
    gold: &dyn StorageAdapter,
    checks: &mut dyn PublicationChecks,
    (entries_of, verified): (&Entries, &Verified),
    (manifest_id, version): (&ManifestId, &VersionRef),
) -> Result<(Vec<Table>, Documents), Stop> {
    let mut tables = step5(stage, gold, entries_of, (manifest_id, version))?;
    judge_health(stage, &mut tables);
    follow_bases(&mut tables, &verified.summaries);
    proceed(stage)?;
    let documents = evidence(stage, checks, version, verified, &tables)?;
    Ok((tables, documents))
}

/// After the commit of step 2: the `data_token` of each table copied from the `prod` manifest
/// of the same store must be, at the committed `version`, the copied entry's, so that
/// one snapshot holds every entry (MG-REQ-1209.1).
///
/// # Errors
///
/// Fails with `MG-1207` naming the first table `prod` wrote since the run planned: nothing
/// reaches readers.
pub(super) fn check_reused(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
    written: &Written,
) -> Result<(), PublishError> {
    let reused = written
        .iter()
        .map(|(table, _)| table)
        .filter(|table| stage.reused.contains(&table.name));
    for table in reused {
        let Some(token) = table.data_token.as_deref() else {
            continue;
        };
        let since = VersionRef::new(token);
        let unchanged = checks
            .unchanged_since(&table.physical, &since, version)
            .map_err(PublishError::check(PublicationStep::Commit))?;
        if !unchanged {
            return Err(PublishError::Check {
                step: PublicationStep::Commit,
                failure: StepFailure {
                    rule: None,
                    name: table.name.clone(),
                    code: Some(PROD_MOVED),
                    message: text!("publish-prod-wrote", table = &table.name, token),
                },
            });
        }
    }
    Ok(())
}

/// Sets the `health` of each table of `tables` published, stale when it is in breach then
/// (MG-REQ-1121.3, MG-REQ-0259.3), except one copied from another environment's manifest,
/// which keeps its own (MG-REQ-1202.1).
fn judge_health(stage: &Stage6<'_>, tables: &mut [Table]) {
    for table in tables
        .iter_mut()
        .filter(|table| !stage.copied.contains(&table.name) && !stage.reused.contains(&table.name))
    {
        let breach = stage.breaches.get(&table.name).map(String::as_str);
        table.health = publication_health(table, breach);
    }
}

/// Step 5: the entry of each table of the new manifest `manifest_id`, pinned at `version`, with
/// its token, pin and quality.
fn step5(
    stage: &Stage6<'_>,
    gold: &dyn StorageAdapter,
    entries_of: &Entries,
    (manifest_id, version): (&ManifestId, &VersionRef),
) -> Result<Vec<Table>, PublishError> {
    let previous = stage.previous;
    let written = entries_of.written.clone();
    let recomputed: Vec<bool> = written.iter().map(|(_, at)| at.is_some()).collect();
    let mut tables = entries(
        stage.location,
        gold,
        written,
        (&entries_of.levels, &stage.copied, &stage.reused),
        version,
        previous,
        manifest_id,
    )?;
    qualities(
        stage.lineage,
        &entries_of.models,
        &recomputed,
        previous,
        &mut tables,
    );
    // A copied entry keeps every member of the manifest it comes from (MG-REQ-1202.1); one
    // copied from the same store takes only its version and pin at the new snapshot
    // (MG-REQ-1209.1).
    for (table, (original, _)) in tables.iter_mut().zip(&entries_of.written) {
        if stage.copied.contains(&original.name) {
            table.clone_from(original);
        } else if stage.reused.contains(&original.name) {
            let mut entry = original.clone();
            entry.data_version = table.data_version.take();
            entry.pin = table.pin.clone();
            *table = entry;
        }
    }
    Ok(tables)
}

/// Step 3: the integrity checks of `version`, which block under `strict_integrity` when one
/// returned rows (MG-REQ-0805.1).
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
/// vouch for (MG-REQ-0903).
fn evidence(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
    verified: &Verified,
    tables: &[Table],
) -> Result<Documents, PublishError> {
    let mut documents = checks
        .documents(version, verified, tables)
        .map_err(PublishError::check(PublicationStep::Documents))?;
    let mut left_out = verified.summaries.withdrawn.clone();
    conform(stage.catalog, &documents, (tables, &left_out))?;
    if let Some((state, withdrawn)) = withdraw(&documents.state, tables)? {
        documents.state = state;
        left_out.extend(withdrawn);
        conform(stage.catalog, &documents, (tables, &left_out))?;
    }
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
        let written = (table.write.is_some() || restored.tables.contains(physical)).then_some(());
        if let Some((mode, data)) = table.write {
            let named = stage
                .previous
                .is_some_and(|previous| previous.names(physical));
            let mode = if named { mode } else { WriteMode::Replace };
            let writing = text!("publish-to-write", table = physical);
            gold.write(physical, mode, data)
                .map_err(PublishError::gold(stage.location, step, writing))?;
        }
        entries.push((table.entry, written));
    }
    // MG-REQ-0544.1: a store has the names of the environment it is of.
    if stage.names {
        // A table that is in the store of `prod` has its name there.
        let here = entries.iter().map(|(entry, _)| entry);
        for entry in here.filter(|entry| !stage.copied.contains(&entry.name)) {
            let naming = text!("publish-to-name", table = &entry.name);
            gold.name_table(&entry.name, &entry.physical, None)
                .map_err(PublishError::gold(stage.location, step, naming))?;
        }
    }
    let version = gold.commit().map_err(PublishError::gold(
        stage.location,
        step,
        text!("publish-to-commit"),
    ))?;
    let entries = entries
        .into_iter()
        .map(|(entry, written)| (entry, written.map(|()| version.clone())))
        .collect();
    Ok((version, entries))
}
