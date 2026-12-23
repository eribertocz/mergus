//! The gold tables in breach of their `fresh` target (MG-REQ-0732.1), as the publication
//! (MG-REQ-0259.3), `mergus status` (MG-REQ-1121.2) and the end of a run (MG-REQ-1124.2) judge
//! them, from the ops tables and the loads of the run that the ops tables do not hold yet.

use std::collections::BTreeMap;

use std::path::Path;

use mergus_ops::{OpsSettings, freshness_facts};
use mergus_ports::Python;
use mergus_project::read_layout;
use mergus_runtime::{
    ReadProject, breaches as judged, child_environment, fresh_tables, scratch_dir, with_loads,
};
use serde_json::{Map, Value};

use crate::diagnostic::Diagnostic;
use crate::run::Ports;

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
        .is_ok_and(|layout| crate::python::polars_models(&layout) > 0);
    if !has_models {
        return Ok(None);
    }
    let scratch = scratch_dir(root, run_id);
    let env = child_environment(&scratch.display().to_string(), ports.environment);
    crate::python::existing(ports, root, env)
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

/// The reason of each table of `read` in breach now, by published name, for the environment
/// of `ports`, with `rows` the `ops.loads` rows of the run that ends. An ops database that
/// cannot be read finds no breach: it never blocks a run (MG-REQ-0277).
pub(crate) fn breaches(
    ports: &Ports<'_>,
    read: &ReadProject,
    settings: &OpsSettings,
    rows: &[Map<String, Value>],
) -> BTreeMap<String, String> {
    let tables = fresh_tables(read);
    if tables.is_empty() {
        return BTreeMap::new();
    }
    let facts = ports
        .ops_database
        .and_then(|database| freshness_facts(database, ports.files, settings, ports.env).ok())
        .unwrap_or_default();
    judged(&tables, &with_loads(facts, rows), ports.clock.now())
}
