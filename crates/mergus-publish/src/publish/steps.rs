//! Steps 5 to 8 of stage 6, and the helpers of steps 2 and 3: the candidates written, the integrity
//! checks, the manifest entries, the catalog documents and the one commit.

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::{StorageAdapter, VersionRef, WriteMode};
use mergus_adapter_ducklake::{Beside, DuckLakeError, Left, StoredRow};
use mergus_catalog::ManifestId;
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use mergus_contracts::text;
use mergus_ops::publication_health;
use mergus_ports::Timestamp;

use super::conform::conform;
use super::error::{PublicationStep, PublishError};
use super::evidence::withdraw;
use super::invariant::check_complete;
use super::lineage::qualities;
use super::manifest::{Previous, entries, manifest};
use super::record::{Ending, Record, complete, overtaken};
use super::results::{GoldTable, Intermediate};
use super::stage::{Documents, PublicationChecks, Published, Stage6, Stop, Verified, proceed};
use super::store::PublicationStore;
use super::summary::{Entries, Written, follow_bases};

/// The step of what this module writes.
const STEP: PublicationStep = PublicationStep::Commit;

/// What `finish` stores with the gold tables, and the manifest of the last publication that the
/// store held when this one began.
pub(super) type Rest<'a> = (Vec<Intermediate<'a>>, Option<String>);

/// Steps 5 to 8, once everything that can block passed: the entries, the catalog documents and the
/// manifest of the version the commit will make, the one commit, and what follows it.
pub(super) fn finish(
    stage: &Stage6<'_>,
    gold: &mut dyn PublicationStore,
    checks: &mut dyn PublicationChecks,
    (entries_of, verified): (&Entries, Verified),
    (intermediate, after): Rest<'_>,
) -> Result<Published, Stop> {
    let manifest_id = ManifestId::draw(stage.random);
    let (now, next) = (stage.clock.now(), VersionRef::next());
    let of = (entries_of, &verified);
    let (tables, documents) = described(stage, gold, checks, of, (&manifest_id, &next))?;
    let mut omitted = verified.integrity.omitted;
    omitted.extend(verified.summaries.omitted);
    let mut beside = Beside {
        stored: stored(stage, entries_of, now),
        replaces_others: stage.replaces_others,
        publication: None,
    };
    if let Some(previous) = unchanged(stage, &tables, &documents) {
        // MG-REQ-0757.4: nothing new to publish, so no version and no manifest.
        store_alone(stage, gold, beside, intermediate)?;
        let (manifest_id, version) = (previous.id().clone(), None);
        return Ok(Published {
            manifest_id,
            version,
            omitted,
        });
    }
    let manifest = manifest(stage, &manifest_id, &documents, tables, now)?;
    check_complete(&manifest, (&entries_of.expected, &stage.copied), &next)?;
    let record = Record::new(stage, (manifest, documents), &entries_of.written);
    record.check_secrets(stage.witness)?;
    let publication = record.publication(stage.environment, &manifest_id, after);
    name(stage, gold, entries_of)?;
    store(stage, gold, &mut beside, intermediate)?;
    proceed(stage)?;
    beside.publication = Some(publication.clone());
    let left = Left {
        version: commit(stage, gold, beside)?,
        manifest_id: publication.manifest_id,
        document: publication.document,
    };
    complete(&Ending::of(stage), gold, &left)?;
    Ok(Published {
        manifest_id,
        version: Some(left.version),
        omitted,
    })
}

/// Commits `intermediate`, if there is something to store, without a publication.
fn store_alone(
    stage: &Stage6<'_>,
    gold: &mut dyn PublicationStore,
    mut beside: Beside,
    intermediate: Vec<Intermediate>,
) -> Result<(), Stop> {
    store(stage, gold, &mut beside, intermediate)?;
    if !beside.stored.is_empty() {
        commit(stage, gold, beside)?;
    }
    Ok(())
}

/// The current manifest of the environment when what this publication would publish, `tables` and
/// `documents`, is what that one says, but for the version it is read at (MG-REQ-0757.4).
fn unchanged<'a>(
    stage: &Stage6<'a>,
    tables: &[Table],
    documents: &Documents,
) -> Option<&'a Previous> {
    let previous = stage.previous?;
    let before = previous.manifest();
    let same = |new: &Table, old: &Table| {
        let mut new = new.clone();
        if !stage.copied.contains(&new.name) {
            new.data_version.clone_from(&old.data_version);
            new.pin = old.pin.clone();
        }
        new == *old
    };
    let mut held = before.tables.iter().collect::<Vec<_>>();
    let mut tables = tables.iter().collect::<Vec<_>>();
    held.sort_by_key(|table| &table.name);
    tables.sort_by_key(|table| &table.name);
    let same = tables.len() == held.len()
        && tables.iter().zip(held).all(|(new, old)| same(new, old))
        && documents.schema.is_none()
        && documents.model_hash == before.model_hash
        && stage.base_manifest_id == before.base_manifest_id.as_deref()
        && previous.state_is(stage.catalog, &documents.state);
    same.then_some(previous)
}

/// The row of `mergus.stored` of each gold table that this run wrote with the result of a model,
/// at `now` (MG-REQ-0531.1).
fn stored(stage: &Stage6<'_>, entries: &Entries, now: Timestamp) -> Vec<StoredRow> {
    let written = entries.written.iter().zip(&entries.models);
    let written = written.filter(|((_, at), _)| at.is_some());
    written
        .filter_map(|((entry, _), model)| {
            Some(StoredRow {
                physical: entry.physical.clone(),
                model: model.clone(),
                fingerprint: entry.fingerprint.clone()?,
                environment: stage.environment.to_owned(),
                written_at: now,
            })
        })
        .collect()
}

/// Writes each of `intermediate` for the commit that leaves `beside`, with its row.
fn store(
    stage: &Stage6<'_>,
    gold: &mut dyn PublicationStore,
    beside: &mut Beside,
    intermediate: Vec<Intermediate<'_>>,
) -> Result<(), Stop> {
    for Intermediate { row, rows } in intermediate {
        proceed(stage)?;
        let table = row.table();
        let writing = text!("publish-to-write", table = &table);
        gold.write(&table, WriteMode::Replace, rows.open()?)
            .map_err(PublishError::gold(stage.location, STEP, writing))?;
        beside.stored.push(row);
    }
    Ok(())
}

/// Gives each table of `entries` its name in the store (MG-REQ-0544.1): a store has the names of
/// the environment it is of, and a table that is in the store of `prod` has its name there.
fn name(
    stage: &Stage6<'_>,
    gold: &mut dyn PublicationStore,
    entries: &Entries,
) -> Result<(), PublishError> {
    let here = entries.written.iter().map(|(entry, _)| entry);
    let here = here.filter(|entry| stage.names && !stage.copied.contains(&entry.name));
    for entry in here {
        let naming = text!("publish-to-name", table = &entry.name);
        gold.name_table(&entry.name, &entry.physical, None)
            .map_err(PublishError::gold(stage.location, STEP, naming))?;
    }
    Ok(())
}

/// Step 2: the one commit of the publication, with what it leaves `beside` its tables
/// (MG-REQ-0906.2).
///
/// # Errors
///
/// Fails with `MG-0201` when another publication of the environment committed since this one
/// began.
fn commit(
    stage: &Stage6<'_>,
    gold: &mut dyn PublicationStore,
    beside: Beside,
) -> Result<VersionRef, PublishError> {
    gold.beside(beside);
    gold.commit().map_err(|error| {
        if error.cause() == Some(&DuckLakeError::Overtaken) {
            return overtaken(stage.environment);
        }
        PublishError::gold(stage.location, STEP, text!("publish-to-commit"))(error)
    })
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

/// Sets the older inputs of each table of `tables` published (MG-REQ-0755.3) and its `health`, stale when it is in breach then
/// (MG-REQ-1121.3, MG-REQ-0259.3), except one copied from another environment's manifest,
/// which keeps its own (MG-REQ-1202.1).
fn judge_health(stage: &Stage6<'_>, tables: &mut [Table]) {
    for table in tables
        .iter_mut()
        .filter(|table| !stage.copied.contains(&table.name) && !stage.reused.contains(&table.name))
    {
        let breach = stage.breaches.get(&table.name).map(String::as_str);
        table.health = publication_health(table, breach);
        table.older_inputs = stage.older.get(&table.name).cloned();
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
    let own =
        |(entry, at): &(Table, _)| Option::is_some(at) && !entries_of.back.contains(&entry.name);
    let recomputed: Vec<bool> = written.iter().map(own).collect();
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

/// Step 3: the integrity checks of `version`, those of `verified`, which gets their results; they
/// block under `strict_integrity` when one returned rows (MG-REQ-0805.1).
pub(super) fn verify(
    stage: &Stage6<'_>,
    checks: &mut dyn PublicationChecks,
    version: &VersionRef,
    verified: &mut Verified,
) -> Result<(), PublishError> {
    let step = PublicationStep::Integrity;
    let integrity = checks
        .check_integrity(version, verified)
        .map_err(PublishError::check(step))?;
    if stage.strict_integrity
        && let Some(failure) = integrity.strict_failure()
    {
        return Err(PublishError::Check { step, failure });
    }
    verified.integrity = integrity;
    Ok(())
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
