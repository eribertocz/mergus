//! The stored intermediates of a run (MG-REQ-0526): read for its plan, given to the models that
//! read them, and written as its steps end.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_cycle::{
    Adopted, IntermediatePorts, Intermediates, RunError, first_stored, needed_results,
};
use mergus_load::InputError;
use mergus_plan::{Plan, PlanRequest, StepFailure, StoredTable};
use mergus_ports::Database;
use mergus_project::{Configuration, ModelOptions, ReadProject};

use super::of_run;
use crate::diagnostic::Diagnostic;
use crate::environment;
use crate::error::CliError;
use crate::inputs::{of_input, secrets};
use crate::models::Project;
use crate::run::Ports;
use crate::work::Context;

/// The raw store of the project at `place`, its root and its configuration, for a command in the
/// environment of `ports`; `None` when the project declares none, or none of `models` asks to be
/// stored, so that nothing is attached.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] for a failure without a code.
fn open<'a, 'm>(
    (ports, database): (&'a Ports<'_>, &'a dyn Database),
    place: (&Path, &Configuration),
    models: impl IntoIterator<Item = &'m ModelOptions>,
) -> Result<Result<Option<Intermediates<'a>>, Diagnostic>, CliError> {
    let asks = |options: &ModelOptions| {
        mergus_plan::effective_config(options).get("materialize")
            == Some(&serde_json::Value::Bool(true))
    };
    if !models.into_iter().any(asks) {
        return Ok(Ok(None));
    }
    let intermediate = IntermediatePorts {
        database,
        files: ports.files,
        clock: ports.clock,
    };
    match Intermediates::open(intermediate, &secrets(ports), place, ports.env) {
        Ok(store) => Ok(Ok(store)),
        Err(error) => of_input(&error).map(Err),
    }
}

/// [`open`] for the project `read` a run or a preview computes in `context`.
///
/// # Errors
///
/// As [`open`].
pub(crate) fn of_project<'a>(
    context: &Context<'a>,
    read: &ReadProject,
) -> Result<Result<Option<Intermediates<'a>>, Diagnostic>, CliError> {
    open(
        (context.ports, context.database),
        (&read.root, &read.configuration),
        read.models.iter().map(|model| &model.options),
    )
}

/// The intermediates of `project` its raw store holds, by table (MG-REQ-0526.3): only read, so
/// none is marked as used.
///
/// # Errors
///
/// Fails when the environment is not declared.
pub(crate) fn tables(
    ports: &Ports<'_>,
    project: &Project,
    configuration: &Configuration,
) -> Result<Result<BTreeMap<String, StoredTable>, Diagnostic>, CliError> {
    let Some(database) = ports.database else {
        return Ok(Ok(BTreeMap::new()));
    };
    let seen = environment::seen(ports, &project.root, configuration)
        .map_err(|error| CliError::Internal(error.to_string()))?;
    let options = project.models.iter().map(|model| &model.options);
    let store = match open((ports, database), (&project.root, &seen), options)? {
        Ok(store) => store,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    match store.map(|store| store.stored()).transpose() {
        Ok(found) => Ok(Ok(found.unwrap_or_default())),
        Err(failure) => of_failure(failure).map(Err),
    }
}

/// `adopted` with the stored tables its computed steps read, and those of `tested`, which the
/// tests of the run name (MG-REQ-0803.4), copied into `scratch`, each marked as used now
/// (MG-REQ-0526.3); `request` is what the plan was made from. Fails when the plan stores a model
/// and there is no `store`.
pub(super) fn given<'p>(
    store: Option<&Intermediates<'_>>,
    (request, tested): (&PlanRequest, &BTreeSet<String>),
    adopted: Adopted<'p>,
    scratch: &Path,
) -> Result<Result<Adopted<'p>, Diagnostic>, CliError> {
    let Some(store) = store else {
        return match first_stored(adopted.plan()) {
            Some(model) => of_input(&InputError::NoStore(model)).map(Err),
            None => Ok(Ok(adopted)),
        };
    };
    let plan: &Plan = adopted.plan();
    let mut wanted = needed_results(plan);
    wanted.extend(tested.iter().cloned());
    let read = store
        .stored_files(plan, &request.stored, &wanted, scratch)
        .and_then(|files| store.mark_used(plan, &request.stored).map(|()| files));
    match read {
        Ok(files) => Ok(Ok(adopted.with_pinned(files))),
        Err(failure) => of_failure(failure).map(Err),
    }
}

/// The diagnostic of a raw store that cannot be read or written; a failure without a code is a
/// defect of Mergus.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] for a failure without a code.
pub(crate) fn of_failure(failure: StepFailure) -> Result<Diagnostic, CliError> {
    of_run(&RunError::RawSnapshot(failure))
}
