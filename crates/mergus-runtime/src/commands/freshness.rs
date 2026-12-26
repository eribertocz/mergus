//! The gold tables in breach of their `fresh` target (MG-REQ-0732.1), as the publication
//! (MG-REQ-0259.3), `mergus status` (MG-REQ-1121.2) and the end of a run (MG-REQ-1124.2) judge
//! them, from the ops tables and the loads of the run that the ops tables do not hold yet.

use std::collections::BTreeMap;

use std::path::Path;

use mergus_engine_polars::child_environment;
use mergus_ops::{FreshnessFacts, OpsSettings, freshness_facts};
use mergus_ports::Python;
use mergus_project::{Configuration, ReadProject, read_layout};
use mergus_publish::{breaches as judged, fresh_tables, scratch_dir, with_loads};
use serde_json::{Map, Value};

use crate::commands::ports::Ports;
use mergus_contracts::Diagnostic;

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
    let has_models = read_layout(ports.files, root)
        .is_ok_and(|layout| crate::commands::python::polars_models(&layout) > 0);
    if !has_models {
        return Ok(None);
    }
    let scratch = scratch_dir(root, run_id);
    let env = child_environment(&scratch.display().to_string(), ports.environment);
    crate::commands::python::existing(ports, root, env)
        .map(Some)
        .map_err(|error| {
            Box::new(Diagnostic::warning_of_code(
                NO_PYTHON,
                format!(
                    "no Python can read the `.py` models ({error}): the inputs of those \
                     models are not known, and the tables whose lineage passes through one are \
                     not judged for freshness"
                ),
            ))
        })
}

/// What the ops tables of the project know of the loads and the runs of the environment of
/// `ports`, and the `ops.loads` rows `rows` of the run that ends. An ops database that cannot
/// be read says nothing: it never blocks a run (MG-REQ-0277).
///
/// `every` is the configuration of the project at `root` as `project.toml` declares it: a
/// `dev-*` environment has its own registry of loads, but its run history is in the ops
/// directory of the project (MG-REQ-1205.1).
pub(crate) fn facts(
    ports: &Ports<'_>,
    (root, every): (&Path, &Configuration),
    rows: &[Map<String, Value>],
) -> FreshnessFacts {
    let settings = OpsSettings::of_project(root, Some(&every.project.value));
    let known = ports
        .ops_waiting()
        .and_then(|database| freshness_facts(&database, ports.files, &settings, ports.env).ok())
        .unwrap_or_default();
    with_loads(known, rows)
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
