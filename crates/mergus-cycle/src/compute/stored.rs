//! The stored intermediates of a run (MG-REQ-0526): read for its plan, given to the models that
//! read them, and written as its steps end.

use std::collections::BTreeSet;
use std::path::Path;

use mergus_load::InputError;
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::Database;
use mergus_project::{ModelOptions, ReadProject};

use crate::{
    Adopted, CyclePorts, IntermediatePorts, Intermediates, Stop, first_stored, needed_results,
};

/// The raw store of the project `read`, for a command in the environment of `ports`; `None` when
/// the project declares none, or none of its models asks to be stored, so that nothing is
/// attached.
///
/// # Errors
///
/// Stops with why the store cannot be opened.
pub(crate) fn of_project<'a>(
    ports: &CyclePorts<'a>,
    database: &'a dyn Database,
    read: &ReadProject,
) -> Result<Option<Intermediates<'a>>, Stop> {
    let asks = |options: &ModelOptions| {
        mergus_plan::effective_config(options).get("materialize")
            == Some(&serde_json::Value::Bool(true))
    };
    if !read.models.iter().any(|model| asks(&model.options)) {
        return Ok(None);
    }
    let intermediate = IntermediatePorts {
        database,
        files: ports.files,
        clock: ports.clock,
    };
    let place = (read.root.as_path(), &read.configuration);
    let store = Intermediates::open(intermediate, &ports.catalog_secrets(), place, ports.env);
    Ok(store?)
}

/// `adopted` with the stored tables its computed steps read, and those of `tested`, which the
/// tests of the run name (MG-REQ-0803.4), copied into `scratch`, each marked as used now
/// (MG-REQ-0526.3); `request` is what the plan was made from. Fails when the plan stores a model
/// and there is no `store`.
pub(crate) fn given<'p>(
    store: Option<&Intermediates<'_>>,
    (request, tested): (&PlanRequest, &BTreeSet<String>),
    adopted: Adopted<'p>,
    scratch: &Path,
) -> Result<Adopted<'p>, Stop> {
    let Some(store) = store else {
        return match first_stored(adopted.plan()) {
            Some(model) => Err(InputError::NoStore(model).into()),
            None => Ok(adopted),
        };
    };
    let plan: &Plan = adopted.plan();
    let mut wanted = needed_results(plan);
    wanted.extend(tested.iter().cloned());
    let files = store.stored_files(plan, &request.stored, &wanted, scratch)?;
    store.mark_used(plan, &request.stored)?;
    Ok(adopted.with_pinned(files))
}
