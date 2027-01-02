//! The intermediates of a run, stored in the transaction of its publication, or in one of their own
//! when it publishes nothing (MG-REQ-0906, MG-REQ-0531.1).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mergus_adapter::{AdapterError, StorageAdapter};
use mergus_adapter_ducklake::{Beside, DuckLakeAdapter, IntermediateTables, StoreView, StoredRow};
use mergus_contracts::text;
use mergus_plan::{Plan, Storage};
use mergus_ports::DuckLakeCatalog;
use mergus_project::{Declaration, Kept, PROD, ReadProject};

use super::computed::Views;
use super::gold::{self, GoldLake};
use super::tables::Tables;
use super::{RunPublication, candidate, unusable};
use crate::IntermediateRows as Rows;
use crate::{Beyond, Intermediate, PublicationStep, PublishError};

/// The step of what this module does.
const STEP: PublicationStep = PublicationStep::Commit;

/// The project of a run, its plan, and the model of each table of gold that its publication writes.
type Run<'r> = (&'r ReadProject, &'r Plan, &'r BTreeMap<String, String>);

/// The intermediates of the plan of `run` whose results are in work and that `gold`, at `location`,
/// does not hold yet: those the run computed, and those that a run which stored nothing left; the
/// views of the store that the run makes, of gold too; and the names that go away. One that another
/// environment stored is left as it is, unless the run is of `prod` (MG-REQ-0531.3). One that only
/// Mergus can compute has no table (MG-REQ-0640.2).
pub(super) fn results<'a>(
    ports: &RunPublication<'a>,
    (read, plan, written): Run<'_>,
    (location, gold): (&str, &GoldLake),
) -> Result<Beyond<'a>, PublishError> {
    let store = IntermediateTables::on(gold.session.clone());
    let unread = || PublishError::gold(location, STEP, text!("publish-to-be-read"));
    let held = by_table(store.rows().map_err(unread())?);
    let of_plan = of_plan(ports, read, plan);
    let has = |row: &StoredRow| held.get(&row.physical).is_some_and(|it| is_same(it, row));
    // Those that only Mergus computes, and those that are read from `prod`.
    let elsewhere = of_plan
        .iter()
        .filter(|(kept, row)| *kept == Some(Kept::Run) || plan.reused(&row.model) && !has(row));
    let mut without: BTreeSet<String> = elsewhere.map(|(_, row)| row.model.clone()).collect();
    let (mut results, mut computed) = (Vec::new(), Vec::new());
    for (kept, row) in of_plan {
        match left(&held, kept, &row, ports.environment) {
            Leaves::Nothing => {}
            Leaves::Row(row) => results.push(Intermediate::held(row)),
            Leaves::View => computed.push(row),
            Leaves::Rows => {
                let rows = candidate::read(ports.files, ports.work, &row.fingerprint);
                if let Some(rows) = rows.map_err(|error| unusable(error.text()))? {
                    let rows = Rows::New(rows.stream(ports.files));
                    results.push(Intermediate { row, rows });
                }
            }
        }
    }
    let rows = held.values().chain(results.iter().map(|it| &it.row));
    let tables = rows.filter(|row| row.has_table()).map(StoredRow::table);
    let tables = tables.chain(written.keys().cloned()).collect();
    let mut views = Views::new((read, plan), &gold.session, tables).of_plan();
    let made = written.values().filter_map(|model| views.remove(model));
    let mut made: Vec<StoreView> = made.collect();
    for row in computed {
        if let Some(view) = views.remove(&row.model) {
            made.push(view);
            results.push(Intermediate::held(row));
        } else {
            without.insert(row.model);
        }
    }
    Ok(Beyond {
        intermediate: results,
        views: made,
        gone: gone(ports, &store, &without).map_err(unread())?,
    })
}

/// Each of `rows` by its table.
fn by_table(rows: Vec<StoredRow>) -> BTreeMap<String, StoredRow> {
    let rows = rows.into_iter();
    rows.map(|row| (row.physical.clone(), row)).collect()
}

/// The names that `store` gives to models of `without`, whose rows it does not have: they would be
/// those of a former result. Who shares the store of `prod` gives no name, and takes none away.
fn gone(
    ports: &RunPublication<'_>,
    store: &IntermediateTables,
    without: &BTreeSet<String>,
) -> Result<BTreeSet<String>, AdapterError> {
    if without.is_empty() || ports.shares_prod {
        return Ok(BTreeSet::new());
    }
    let given = store.given_names()?;
    Ok(given.intersection(without).cloned().collect())
}

/// The row of each intermediate of `plan` with how the store keeps it, in order.
fn of_plan(
    ports: &RunPublication<'_>,
    read: &ReadProject,
    plan: &Plan,
) -> Vec<(Option<Kept>, StoredRow)> {
    let kept = read.kept();
    let steps = plan.document().steps.iter();
    let internal = steps.filter(|step| plan.storage(&step.model) == Some(Storage::Internal));
    let rows = internal.filter_map(|step| {
        let row = StoredRow {
            physical: plan.table(&step.model)?,
            model: step.model.clone(),
            fingerprint: step.fingerprint.clone(),
            environment: ports.environment.to_owned(),
            written_at: ports.clock.now(),
            shape: shape(read, &step.model),
        };
        Some((kept.get(step.model.as_str()).copied(), row))
    });
    rows.collect()
}

/// What a run leaves in the store of one intermediate.
enum Leaves {
    /// Nothing: the store has it, or another environment does.
    Nothing,
    /// This row alone.
    Row(StoredRow),
    /// A view and its row.
    View,
    /// Its rows, when they are in work, and its row.
    Rows,
}

/// What a run of `environment` leaves of the intermediate of `row`, which the store keeps as `kept`
/// says, when `held` is what the store has.
fn left(
    held: &BTreeMap<String, StoredRow>,
    kept: Option<Kept>,
    row: &StoredRow,
    environment: &str,
) -> Leaves {
    let stored = held.get(&row.physical);
    let is_last = |stored: &StoredRow| is_last(stored, held.values());
    if kept == Some(Kept::Run) {
        let is_said =
            |held: &StoredRow| !held.has_table() && held.shape == row.shape && is_last(held);
        return if stored.is_some_and(is_said) {
            Leaves::Nothing
        } else {
            let fingerprint = String::new();
            Leaves::Row(StoredRow {
                fingerprint,
                ..row.clone()
            })
        };
    }
    if let Some(stored) = stored {
        let own = stored.environment == environment;
        if !own && environment != PROD || own && is_same(stored, row) && is_last(stored) {
            return Leaves::Nothing;
        }
    }
    match kept {
        // Its name is given again too: it can be that of another view.
        Some(Kept::View) => Leaves::View,
        // A model that goes back to what it was, or that another environment computed, has its
        // table: only its row says whose it is, and that it is the last.
        _ if stored.is_some_and(|stored| is_same(stored, row)) => Leaves::Row(row.clone()),
        _ => Leaves::Rows,
    }
}

/// Whether both rows are of one result.
fn is_same(one: &StoredRow, two: &StoredRow) -> bool {
    one.fingerprint == two.fingerprint
}

/// What the declaration of `model` promises to who reads its table.
fn shape(read: &ReadProject, model: &str) -> String {
    let shape = read.declaration(model).map(Declaration::shape);
    shape.map(|shape| shape.to_text()).unwrap_or_default()
}

/// Whether no other of `rows` is of the same model and environment as `row` and was written after
/// it.
fn is_last<'r>(row: &StoredRow, mut rows: impl Iterator<Item = &'r StoredRow>) -> bool {
    let same =
        |other: &StoredRow| (&other.model, &other.environment) == (&row.model, &row.environment);
    !rows.any(|other| same(other) && other.written_at > row.written_at)
}

/// Stores the intermediates of the run of `read`, whose stage 5 executed `plan` with no failed step
/// and which publishes nothing, in the `store` at `location`, in one transaction. Nothing is written
/// when it holds them all, or once the run is cancelled.
///
/// # Errors
///
/// Fails when the store cannot be read or written.
pub fn store_results(
    ports: &RunPublication<'_>,
    (read, plan): (&ReadProject, &Plan),
    (location, store): (&str, &DuckLakeCatalog),
) -> Result<(), PublishError> {
    let mut steps = plan.document().steps.iter();
    let none = !steps.any(|step| plan.storage(&step.model) == Some(Storage::Internal));
    if none || ports.cancel.is_cancelled() {
        return Ok(());
    }
    let gold = gold::open(ports, (location, store), (&Tables::default(), None))?;
    let none = BTreeMap::new();
    let beyond = results(ports, (read, plan, &none), (location, &gold))?;
    if beyond.intermediate.is_empty() && beyond.gone.is_empty() {
        return Ok(());
    }
    let mut adapter = DuckLakeAdapter::on(gold.session.clone(), Arc::clone(&ports.adapter_clock));
    let mut stored = Vec::new();
    for it in beyond.intermediate {
        stored.push(it.write(&mut adapter, (location, !ports.shares_prod))?);
    }
    adapter.beside(Beside {
        stored,
        replaces_others: ports.environment == PROD,
        views: beyond.views,
        gone: beyond.gone,
        takes: ports.accepted.clone(),
        publication: None,
    });
    let committing = PublishError::gold(location, STEP, text!("publish-to-commit"));
    adapter.commit().map(|_| ()).map_err(committing)
}

#[cfg(test)]
mod tests;
