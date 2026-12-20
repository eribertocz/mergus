//! The gold tables in breach of their `fresh` target (MG-REQ-0732.1), as the publication
//! (MG-REQ-0259.3), `mergus status` (MG-REQ-1121.2) and the end of a run (MG-REQ-1124.2) judge
//! them, from the ops tables and the loads of the run that the ops tables do not hold yet.

use std::collections::BTreeMap;

use std::path::Path;

use mergus_ops::{OpsSettings, freshness_facts};
use mergus_ports::Python;
use mergus_project::{ModelLanguage, read_layout};
use mergus_runtime::{
    ReadProject, breaches as judged, child_environment, fresh_tables, scratch_dir, with_loads,
};
use serde_json::{Map, Value};

use crate::run::Ports;

/// The project's Python, which reads its `.py` models into the lineage that freshness
/// follows; `Ok(None)` when it has no `.py` model. When it has one and no Python is found,
/// the line that says their tables are not judged.
pub(crate) fn project_python(
    ports: &Ports<'_>,
    root: &Path,
    run_id: &str,
) -> Result<Option<Box<dyn Python>>, String> {
    let python_models = read_layout(ports.files, root).is_ok_and(|layout| {
        layout
            .models
            .iter()
            .any(|model| model.language == ModelLanguage::Python)
    });
    if !python_models {
        return Ok(None);
    }
    let scratch = scratch_dir(root, run_id);
    let env = child_environment(&scratch.display().to_string(), ports.environment);
    ports.python.locate(root, env).map(Some).map_err(|error| {
        format!(
            "note: the project's Python is not found ({error}): the `.py` models and the \
             tables that read them are not judged for freshness\n"
        )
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
