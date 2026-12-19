//! The gold tables in breach of their `fresh` target (MG-REQ-0732.1), as the publication
//! (MG-REQ-0259.3), `mergus status` (MG-REQ-1121.2) and the end of a run (MG-REQ-1124.2) judge
//! them, from the ops tables and the loads of the run that the ops tables do not hold yet.

use std::collections::BTreeMap;

use mergus_ops::{OpsSettings, freshness_facts};
use mergus_runtime::{ReadProject, breaches as judged, fresh_tables, with_loads};
use serde_json::{Map, Value};

use crate::run::Ports;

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
