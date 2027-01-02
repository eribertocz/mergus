//! The stored results of a run (MG-REQ-0531): read for its plan, and given to the models that read
//! them. Its publication writes them.

use std::collections::BTreeSet;
use std::path::Path;

use mergus_plan::{Plan, PlanRequest};
use mergus_ports::Database;
use mergus_project::ReadProject;

use crate::{Adopted, CyclePorts, Stop, StoredResults, needed_results};

/// The store of the project `read`, for a command in the environment of `ports`. Nothing is attached
/// yet.
///
/// # Errors
///
/// Stops with why the store cannot be opened.
pub(crate) fn of_project<'a>(
    ports: &CyclePorts<'a>,
    database: &'a dyn Database,
    read: &ReadProject,
) -> Result<StoredResults<'a>, Stop> {
    let place = (read.root.as_path(), &read.configuration);
    Ok(StoredResults::open(
        (database, ports.files),
        &ports.catalog_secrets(),
        place,
    )?)
}

/// `adopted` with the stored tables its computed steps read, and those of `others`, which the tests
/// of the run name (MG-REQ-0803.4) or its publication writes, copied into `scratch`; `request` is
/// what the plan was made from. A result in work is read there.
pub(crate) fn given<'p>(
    store: &StoredResults<'_>,
    (request, others): (&PlanRequest, &BTreeSet<String>),
    adopted: Adopted<'p>,
    scratch: &Path,
) -> Result<Adopted<'p>, Stop> {
    let plan: &Plan = adopted.plan();
    let mut wanted = needed_results(plan);
    wanted.extend(others.iter().cloned());
    for step in &plan.document().steps {
        if request.available.contains(&step.fingerprint) {
            wanted.remove(&step.model);
        }
    }
    let files = store.stored_files(plan, &request.stored, &wanted, scratch)?;
    Ok(adopted.with_pinned(files))
}
