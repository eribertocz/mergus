//! The PII labels of stage 6: the checks of step 1 for the models that are not resolved
//! (MG-REQ-1035.7, MG-REQ-1036.2), and the `pii` member of each manifest table
//! (MG-REQ-1037.1).

use mergus_contracts::{Text, Told};
use std::collections::BTreeMap;
use std::path::Path;

use mergus_plan::{Plan, StepFailure, Storage};
use mergus_ports::FileSystem;
use mergus_project::ReadProject;

use super::documents::gold_columns;
use super::gold::GoldLake;
use super::place::Place;
use super::{RunPublication, candidate};
use crate::{GoldTable, ProjectPii, PublicationStep, PublishError};

/// The labels of the project of `read`, with the real output columns of each model of `plan`,
/// read from its candidate: of a skipped one too, which an earlier run may have computed and
/// refused here. `prod` checked a model reused from it.
///
/// # Errors
///
/// Fails with [`PublishError::Pii`] holding every `MG-1011`, `MG-1012` and `MG-1010` error
/// of the models that are not resolved, before any commit; when the columns of a gold
/// model cannot be read; and with an internal error when the parser cannot be reached.
pub(super) fn labels(
    ports: &RunPublication<'_>,
    read: &ReadProject,
    plan: &Plan,
    gold: &GoldLake,
) -> Result<ProjectPii, PublishError> {
    let columns = columns((ports.files, ports.work), plan, gold).map_err(super::unusable)?;
    let pii = ProjectPii::of_read(read, ports.parser, &columns).map_err(|error| {
        super::failed(PublicationStep::Tests, "pii", super::INTERNAL, error.text())
    })?;
    let pii = match pii {
        Ok(pii) => pii,
        Err(errors) => {
            return Err(PublishError::Pii(
                errors
                    .iter()
                    .map(|error| failure(error.code(), error.text()))
                    .collect(),
            ));
        }
    };
    let (unknown, gate) = pii.stage6_errors(&columns);
    let failures: Vec<StepFailure> = unknown
        .iter()
        .map(|error| failure(error.code(), error.text()))
        .chain(gate.iter().map(|error| failure(error.code, error.text())))
        .collect();
    if failures.is_empty() {
        Ok(pii)
    } else {
        Err(PublishError::Pii(failures))
    }
}

/// The real output columns of each model of `plan`, by name, read from its candidate, or from its
/// table in `gold` when the work folder has none (MG-REQ-0531.2).
///
/// # Errors
///
/// Fails when those of a gold model cannot be read: it could not be checked.
fn columns(
    (files, work): (&dyn FileSystem, &Path),
    plan: &Plan,
    gold: &GoldLake,
) -> Result<BTreeMap<String, Vec<String>>, Text> {
    let mut columns = BTreeMap::new();
    for step in &plan.document().steps {
        let model = &step.model;
        // A model reused from `prod` has no candidate, nor has an intermediate the store holds.
        let is_gold = plan.storage(model) == Some(Storage::Published) && !plan.reused(model);
        let found = match candidate::columns(files, work, &step.fingerprint) {
            Ok(Some(found)) => found,
            Ok(None) if is_gold => {
                let physical = plan.table(model).unwrap_or_default();
                let mut connection = gold.session.connection();
                let place = Place::own(&physical);
                let held = gold_columns(connection.as_mut(), place, None, &|_| None)?;
                held.into_iter().map(|column| column.name).collect()
            }
            Err(error) if is_gold => return Err(error.text()),
            Ok(None) | Err(_) => continue,
        };
        columns.insert(model.clone(), found);
    }
    Ok(columns)
}

/// A failure of the PII checks of step 1.
fn failure(code: &'static str, message: Text) -> StepFailure {
    StepFailure {
        rule: None,
        name: "pii".to_owned(),
        code: Some(code),
        message,
    }
}

/// Sets the `pii` member of each table of `tables` this run writes, from the labels of its
/// model on the columns of its candidate (MG-REQ-1037.1); a table not written keeps its entry.
pub(super) fn label_tables(
    pii: &ProjectPii,
    tables: &mut [GoldTable<'_>],
    columns: &BTreeMap<String, Vec<String>>,
) {
    for table in tables.iter_mut().filter(|table| table.write.is_some()) {
        table.entry.pii = columns
            .get(&table.model)
            .and_then(|columns| pii.member(&table.model, columns));
    }
}
