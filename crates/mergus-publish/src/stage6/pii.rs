//! The PII labels of stage 6: the checks of step 1 for the models that are not resolved
//! (MG-REQ-1035.7, MG-REQ-1036.2), and the `pii` member of each manifest table
//! (MG-REQ-1037.1).

use std::collections::BTreeMap;

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::{Plan, StepFailure};
use mergus_ports::{FileSystem, SqlParser};
use mergus_project::ReadProject;

use super::candidate;
use crate::{GoldTable, ProjectPii, PublicationStep, PublishError};

/// The labels of the project of `read`, with the real output columns of each model `plan`
/// computed, read from its candidate.
///
/// # Errors
///
/// Fails with [`PublishError::Pii`] holding every `MG-1011`, `MG-1012` and `MG-1010` error
/// of the models that are not resolved, before any commit, and with an internal error when
/// the parser cannot be reached.
pub(super) fn labels(
    files: &dyn FileSystem,
    parser: &dyn SqlParser,
    read: &ReadProject,
    plan: &Plan,
) -> Result<ProjectPii, PublishError> {
    let columns: BTreeMap<String, Vec<String>> = plan
        .document()
        .steps
        .iter()
        .filter(|step| step.action == StepAction::Compute)
        .filter_map(|step| {
            let columns = candidate::columns(files, &read.root, &step.fingerprint).ok()?;
            Some((step.model.clone(), columns))
        })
        .collect();
    let pii = ProjectPii::of_read(read, parser, &columns).map_err(|error| {
        super::failed(
            PublicationStep::Tests,
            "pii",
            super::INTERNAL,
            error.to_string(),
        )
    })?;
    let pii = match pii {
        Ok(pii) => pii,
        Err(errors) => {
            return Err(PublishError::Pii(
                errors
                    .iter()
                    .map(|error| failure(error.code(), error.to_string()))
                    .collect(),
            ));
        }
    };
    let (unknown, gate) = pii.stage6_errors(&columns);
    let failures: Vec<StepFailure> = unknown
        .iter()
        .map(|error| failure(error.code(), error.to_string()))
        .chain(
            gate.iter()
                .map(|error| failure(error.code, error.to_string())),
        )
        .collect();
    if failures.is_empty() {
        Ok(pii)
    } else {
        Err(PublishError::Pii(failures))
    }
}

/// A failure of the PII checks of step 1.
fn failure(code: &'static str, message: String) -> StepFailure {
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
