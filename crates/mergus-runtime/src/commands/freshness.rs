//! The gold tables in breach of their `fresh` target (MG-REQ-0732.1), as the publication
//! (MG-REQ-0259.3), `mergus status` (MG-REQ-1121.2) and the end of a run (MG-REQ-1124.2) judge
//! them, from operations and the loads of the run that operations do not hold yet.

use std::collections::BTreeMap;

use std::path::Path;

use mergus_engine_polars::child_environment;
use mergus_ops::{FreshnessFacts, freshness_facts};
use mergus_ports::Python;
use mergus_project::{Layout, ReadProject, read_layout};
use mergus_publish::{breaches as judged, fresh_tables, scratch_dir, with_loads};
use serde_json::{Map, Value};

use crate::commands::ops::settings;
use crate::commands::ports::Ports;
use crate::commands::project;
use mergus_contracts::{Diagnostic, Text, Told, text};

/// The code of a project's Python that cannot be started (MG-REQ-0731.5).
const NO_PYTHON: &str = "MG-0719";

/// The Python that reads the `.py` models of the project at `root` into the lineage that
/// freshness follows; `Ok(None)` when it has none. The commands that call it only read, so
/// they never create the managed environment (MG-REQ-0681.1). When there is no Python to use,
/// the warning `MG-0719` says why: the tables whose lineage passes through a `.py` model are
/// then not judged (MG-REQ-0731.5).
pub(crate) fn project_python(
    ports: &Ports<'_>,
    root: &Path,
    run_id: &str,
) -> Result<Option<Box<dyn Python>>, Box<Diagnostic>> {
    let layout = read_layout(ports.files, root).ok();
    python_of(ports, (root, layout.as_ref()), run_id)
}

/// The Python of [`project_python`] for the project at `root`, whose layout is `layout` when it
/// is valid.
pub(crate) fn python_of(
    ports: &Ports<'_>,
    (root, layout): (&Path, Option<&Layout>),
    run_id: &str,
) -> Result<Option<Box<dyn Python>>, Box<Diagnostic>> {
    let has_models =
        layout.is_some_and(|layout| crate::commands::python::polars_models(layout) > 0);
    if !has_models {
        return Ok(None);
    }
    let scratch = match project::work_of(ports.environment, ports.files, root) {
        Ok(work) => scratch_dir(&work, run_id),
        Err(error) => return Err(no_python(&error.text())),
    };
    let env = child_environment(&scratch.display().to_string(), ports.environment);
    crate::commands::python::existing(ports, root, env)
        .map(Some)
        .map_err(|error| no_python(&error.text()))
}

/// The warning of a Python that cannot be used because of `error`.
fn no_python(error: &Text) -> Box<Diagnostic> {
    Box::new(Diagnostic::warning_of_code(
        NO_PYTHON,
        text!("runtime-no-python", error),
    ))
}

/// What operations of the project at `root` know of the loads and the runs of the environment of
/// `ports`, and the rows of `loads` `rows` of the run that ends. Operations that cannot be read say
/// nothing: they never block a run (MG-REQ-0277).
pub(crate) fn facts(ports: &Ports<'_>, root: &Path, rows: &[Map<String, Value>]) -> FreshnessFacts {
    let known = ports.operations().ok().and_then(|database| {
        let settings = settings(ports, root).ok()?;
        freshness_facts(database, ports.files, &settings, ports.env).ok()
    });
    with_loads(known.unwrap_or_default(), rows)
}

/// The reason of each table of `read` in breach now, by published name (MG-REQ-0732.1),
/// judged from `facts`.
pub(crate) fn breaches(
    ports: &Ports<'_>,
    read: &ReadProject,
    facts: &FreshnessFacts,
) -> BTreeMap<String, String> {
    judged(&fresh_tables(read), facts, ports.clock.now())
}
