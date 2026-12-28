//! Before step 2 of stage 6: the pending record of the run, and the restore of the tables
//! failed runs committed without moving the pointer, so their rows never reach a later
//! publication (MG-REQ-0902.1 to MG-REQ-0902.4).

use mergus_contracts::text;
use std::collections::BTreeSet;

use mergus_adapter::{StorageAdapter, WriteMode};
use mergus_catalog::Pending;
use mergus_ports::FileLock;

use super::error::{PublicationStep, PublishError};
use super::manifest::Previous;
use super::stage::{GoldTable, Stage6};

/// What the run restored, and the locks it holds until the publication ends.
pub(super) struct Restored {
    /// The physical names of the restored tables, which count as written (MG-REQ-0142.1).
    pub(super) tables: BTreeSet<String>,
    /// The runs whose records were restored, deleted once the pointer moves.
    pub(super) records: Vec<String>,
    /// The tables this run's record lists.
    listed: Vec<String>,
    /// The lock of this run's record and of each restored record.
    _locks: Vec<FileLock>,
}

/// Takes the lock of this run's record, then of every other record: one whose lock another
/// run holds is under way and skipped. Writes back each table a locked record lists as
/// `previous` pins it; a table `previous` does not name is not restored. Then writes this
/// run's record, listing the tables it writes and the restored ones. The writes join the
/// commit of step 2.
pub(super) fn restore(
    stage: &Stage6<'_>,
    gold: &mut dyn StorageAdapter,
    tables: &[GoldTable],
    previous: Option<&Previous>,
) -> Result<Restored, PublishError> {
    let catalog = stage.catalog;
    let environment = stage.environment;
    let mut locks: Vec<FileLock> = catalog
        .lock_pending(environment, stage.run_id)
        .map_err(PublishError::catalog(PublicationStep::Commit))?
        .into_iter()
        .collect();
    let (restored, records) = take_records(stage, previous, &mut locks)?;
    let listed: Vec<String> = tables
        .iter()
        .filter(|table| table.write.is_some())
        .map(|table| table.entry.physical.clone())
        .chain(restored.iter().cloned())
        .collect();
    let record = Pending::new(stage.run_id, previous.map(Previous::id), listed.clone());
    catalog
        .write_pending(environment, &record)
        .map_err(PublishError::catalog(PublicationStep::Commit))?;
    for table in &restored {
        if let Some(version) = previous.and_then(|previous| previous.pinned(table)) {
            let step = PublicationStep::Commit;
            let reading = text!("publish-to-read-at", table, version = version.as_str());
            let data = gold.read_at(table, &version).map_err(PublishError::gold(
                stage.location,
                step,
                reading,
            ))?;
            gold.write(table, WriteMode::Replace, data)
                .map_err(PublishError::gold(
                    stage.location,
                    step,
                    text!("publish-to-write", table),
                ))?;
        }
    }
    Ok(Restored {
        tables: restored,
        records,
        listed,
        _locks: locks,
    })
}

/// Before the summaries are written in step 4: this run's record lists them too
/// (MG-REQ-0237.7), so a failure after their commit restores them like the other tables.
pub(super) fn extend_record(
    stage: &Stage6<'_>,
    restored: &Restored,
    summaries: impl Iterator<Item = String>,
) -> Result<(), PublishError> {
    let mut listed = restored.listed.clone();
    for summary in summaries {
        if !listed.contains(&summary) {
            listed.push(summary);
        }
    }
    let previous = stage.previous.map(Previous::id);
    let record = Pending::new(stage.run_id, previous, listed.iter().cloned());
    stage
        .catalog
        .write_pending(stage.environment, &record)
        .map_err(PublishError::catalog(PublicationStep::Summaries))
}

/// Takes the lock of every other record and returns the tables of those it holds that
/// `previous` pins at a version, and their runs.
fn take_records(
    stage: &Stage6<'_>,
    previous: Option<&Previous>,
    locks: &mut Vec<FileLock>,
) -> Result<(BTreeSet<String>, Vec<String>), PublishError> {
    let mut restored = BTreeSet::new();
    let mut records = Vec::new();
    for record in stage
        .catalog
        .pending(stage.environment)
        .map_err(PublishError::catalog(PublicationStep::Commit))?
    {
        if record.run_id == stage.run_id {
            continue;
        }
        let Some(lock) = stage
            .catalog
            .lock_pending(stage.environment, &record.run_id)
            .map_err(PublishError::catalog(PublicationStep::Commit))?
        else {
            continue;
        };
        // A record deleted before its lock was taken was published or restored by the run
        // that deleted it: restoring its tables now could undo a publication.
        let Some(record) = stage
            .catalog
            .read_pending(stage.environment, &record.run_id)
            .map_err(PublishError::catalog(PublicationStep::Commit))?
        else {
            continue;
        };
        locks.push(lock);
        let pinned = record
            .tables
            .into_iter()
            .filter(|table| previous.is_some_and(|previous| previous.pinned(table).is_some()));
        restored.extend(pinned);
        records.push(record.run_id);
    }
    Ok((restored, records))
}

/// After the pointer moved: deletes this run's record and the ones it restored. The
/// publication is done, so a record that cannot be deleted stays; the next run restores its
/// tables to the manifest just published, which they already hold.
pub(super) fn settle(stage: &Stage6<'_>, restored: &Restored) {
    let runs = std::iter::once(stage.run_id).chain(restored.records.iter().map(String::as_str));
    for run in runs {
        stage.catalog.remove_pending(stage.environment, run).ok();
    }
}
