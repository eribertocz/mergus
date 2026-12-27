//! The PII labels of stage 6: the checks of step 1 for the models that are not resolved
//! (MG-REQ-1035.7, MG-REQ-1036.2), and the `pii` member of each manifest table
//! (MG-REQ-1037.1).

use mergus_contracts::Text;
use std::collections::BTreeMap;

use mergus_plan::{Plan, StepFailure, Storage};
use mergus_ports::{FileSystem, PortError, SqlParser};
use mergus_project::ReadProject;

use super::candidate;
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
    files: &dyn FileSystem,
    parser: &dyn SqlParser,
    read: &ReadProject,
    plan: &Plan,
) -> Result<ProjectPii, PublishError> {
    let columns = columns(files, read, plan).map_err(|error| super::unusable(error.text()))?;
    let pii = ProjectPii::of_read(read, parser, &columns).map_err(|error| {
        super::failed(
            PublicationStep::Tests,
            "pii",
            super::INTERNAL,
            Text::verbatim(error.to_string()),
        )
    })?;
    let pii = match pii {
        Ok(pii) => pii,
        Err(errors) => {
            return Err(PublishError::Pii(
                errors
                    .iter()
                    .map(|error| failure(error.code(), Text::verbatim(error.to_string())))
                    .collect(),
            ));
        }
    };
    let (unknown, gate) = pii.stage6_errors(&columns);
    let failures: Vec<StepFailure> = unknown
        .iter()
        .map(|error| failure(error.code(), Text::verbatim(error.to_string())))
        .chain(
            gate.iter()
                .map(|error| failure(error.code, Text::verbatim(error.to_string()))),
        )
        .collect();
    if failures.is_empty() {
        Ok(pii)
    } else {
        Err(PublishError::Pii(failures))
    }
}

/// The real output columns of each model of `plan`, by name, read from its candidate.
///
/// # Errors
///
/// Fails when those of a gold model cannot be read: it could not be checked.
fn columns(
    files: &dyn FileSystem,
    read: &ReadProject,
    plan: &Plan,
) -> Result<BTreeMap<String, Vec<String>>, PortError> {
    let mut columns = BTreeMap::new();
    for step in &plan.document().steps {
        let model = &step.model;
        // A model reused from `prod` has no candidate, nor has an intermediate the raw store holds.
        let is_gold = plan.storage(model) == Some(Storage::Published) && !plan.reused(model);
        match candidate::columns(files, &read.root, &step.fingerprint) {
            Ok(found) => {
                columns.insert(model.clone(), found);
            }
            Err(error) if is_gold => return Err(error),
            Err(_) => {}
        }
    }
    Ok(columns)
}

/// A failure of the PII checks of step 1.
fn failure(code: &'static str, message: Text) -> StepFailure {
    StepFailure {
        name: "pii".to_owned(),
        code: Some(code),
        message,
    }
}

/// Sets the `pii` member of each table of `tables` this run writes, from the labels of its
/// model on the columns of its candidate (MG-REQ-1037.1); a table not written keeps its entry.
pub(super) fn label_tables(
    pii: &ProjectPii,
    tables: &mut [GoldTable],
    columns: &BTreeMap<String, Vec<String>>,
) {
    for table in tables.iter_mut().filter(|table| table.write.is_some()) {
        table.entry.pii = columns
            .get(&table.model)
            .and_then(|columns| pii.member(&table.model, columns));
    }
}
