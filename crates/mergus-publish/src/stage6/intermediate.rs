//! The intermediates of a run, stored in the transaction of its publication, or in one of their own
//! when it publishes nothing (MG-REQ-0906, MG-REQ-0531.1).

use std::collections::BTreeMap;
use std::sync::Arc;

use mergus_adapter::{StorageAdapter, WriteMode};
use mergus_adapter_ducklake::{Beside, DuckLakeAdapter, IntermediateTables, StoredRow};
use mergus_contracts::text;
use mergus_plan::{Plan, Storage};
use mergus_ports::DuckLakeCatalog;
use mergus_project::PROD;

use super::gold::{self, GoldLake};
use super::tables::Tables;
use super::{RunPublication, candidate, unusable};
use crate::{Intermediate, PublicationStep, PublishError};

/// The step of what this module does.
const STEP: PublicationStep = PublicationStep::Commit;

/// The intermediates of `plan` whose results are in work and that `gold`, at `location`, does not
/// hold yet: those the run computed, and those that a run which stored nothing left. One that
/// another environment stored is left as it is, unless the run is of `prod` (MG-REQ-0531.3).
pub(super) fn results<'a>(
    ports: &RunPublication<'a>,
    plan: &Plan,
    (location, gold): (&str, &GoldLake),
) -> Result<Vec<Intermediate<'a>>, PublishError> {
    let held = IntermediateTables::on(gold.session.clone()).rows();
    let held = held.map_err(PublishError::gold(
        location,
        STEP,
        text!("publish-to-be-read"),
    ))?;
    let held: BTreeMap<String, StoredRow> = held
        .into_iter()
        .map(|row| (row.physical.clone(), row))
        .collect();
    let mut results = Vec::new();
    for step in &plan.document().steps {
        let internal = plan.storage(&step.model) == Some(Storage::Internal);
        let Some(physical) = plan.table(&step.model).filter(|_| internal) else {
            continue;
        };
        let row = held.get(&physical);
        let own =
            |row: &StoredRow| row.environment == ports.environment || ports.environment == PROD;
        if row.is_some_and(|row| row.fingerprint == step.fingerprint || !own(row)) {
            continue;
        }
        let rows = candidate::read(ports.files, ports.work, &step.fingerprint);
        if let Some(rows) = rows.map_err(|error| unusable(error.text()))? {
            results.push(Intermediate {
                row: StoredRow {
                    physical,
                    model: step.model.clone(),
                    fingerprint: step.fingerprint.clone(),
                    environment: ports.environment.to_owned(),
                    written_at: ports.clock.now(),
                },
                rows: rows.stream(ports.files),
            });
        }
    }
    Ok(results)
}

/// Stores the intermediates of the run of `ports`, whose stage 5 executed `plan` with no failed step
/// and which publishes nothing, in the `store` at `location`, in one transaction. Nothing is written
/// when it holds them all, or once the run is cancelled.
///
/// # Errors
///
/// Fails when the store cannot be read or written.
pub fn store_results(
    ports: &RunPublication<'_>,
    plan: &Plan,
    (location, store): (&str, &DuckLakeCatalog),
) -> Result<(), PublishError> {
    let mut steps = plan.document().steps.iter();
    let none = !steps.any(|step| plan.storage(&step.model) == Some(Storage::Internal));
    if none || ports.cancel.is_cancelled() {
        return Ok(());
    }
    let gold = gold::open(ports, (location, store), (&Tables::default(), None))?;
    let results = results(ports, plan, (location, &gold))?;
    if results.is_empty() {
        return Ok(());
    }
    let mut adapter = DuckLakeAdapter::on(gold.session.clone(), Arc::clone(&ports.adapter_clock));
    let mut stored = Vec::new();
    for Intermediate { row, rows } in results {
        let table = row.table();
        let writing = text!("publish-to-write", table = &table);
        adapter
            .write(&table, WriteMode::Replace, rows.open()?)
            .map_err(PublishError::gold(location, STEP, writing))?;
        stored.push(row);
    }
    adapter.beside(Beside {
        stored,
        replaces_others: ports.environment == PROD,
        publication: None,
    });
    let committing = PublishError::gold(location, STEP, text!("publish-to-commit"));
    adapter.commit().map(|_| ()).map_err(committing)
}
