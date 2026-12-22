//! The stored intermediates of a run (MG-REQ-0526): read for its plan, given to the models that
//! read them, and written as its steps end.

use std::path::Path;

use mergus_plan::{Plan, PlanRequest};
use mergus_runtime::{
    Adopted, InputError, IntermediatePorts, Intermediates, ReadProject, RunError, StepFailure,
    first_stored, needed_results,
};

use super::of_run;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::inputs::{of_input, secrets};
use crate::work::Context;

/// The raw store of `read`, for a run or a preview in the environment of `context`; `None` when
/// the project declares none, or no model asks to be stored, so that nothing is attached.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] for a failure without a code.
pub(crate) fn open<'a>(
    context: &Context<'a>,
    read: &ReadProject,
) -> Result<Result<Option<Intermediates<'a>>, Diagnostic>, CliError> {
    let asks = |options: &mergus_project::ModelOptions| {
        mergus_plan::effective_config(options).get("materialize")
            == Some(&serde_json::Value::Bool(true))
    };
    if !read.models.iter().any(|model| asks(&model.options)) {
        return Ok(Ok(None));
    }
    let ports = context.ports;
    let intermediate = IntermediatePorts {
        database: context.database,
        files: ports.files,
        clock: ports.clock,
    };
    let place = (read.root.as_path(), &read.configuration);
    match Intermediates::open(intermediate, &secrets(ports), place, ports.env) {
        Ok(store) => Ok(Ok(store)),
        Err(error) => of_input(&error).map(Err),
    }
}

/// `adopted` with the stored tables its computed steps read, copied into `scratch`, each
/// marked as used now (MG-REQ-0526.3); `request` is what the plan was made from. Fails when the
/// plan stores a model and there is no `store`.
pub(super) fn given<'p>(
    store: Option<&Intermediates<'_>>,
    request: &PlanRequest,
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
    let wanted = needed_results(plan);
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
