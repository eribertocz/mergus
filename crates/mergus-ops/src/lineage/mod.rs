//! `mergus lineage`: the lineage of a model or one of its columns in the current manifest of
//! an environment, upstream to raw tables or downstream to the last models, with the version
//! each node came from (MG-REQ-1122). Nothing is written.

mod read;
mod walk;

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_lineage_v1::{
    Edge, MergusLineage, MergusLineageDirection, Node, NodeKind,
};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::{Contract, Text, ValidDocument, validate};
use mergus_ports::{Database, FileSystem};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::store::OpsStore;
use read::{Reader, raw_version, readings};
use walk::{Found, Walk};

/// Whether the walk goes to the inputs or to the outputs (MG-REQ-1122.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// To the inputs, down to raw tables.
    Upstream,
    /// To the outputs, up to the last models.
    Downstream,
}

/// What `mergus lineage` traces: the current manifest of an environment, its models, and the
/// model or column the walk starts from.
#[derive(Clone, Copy, Debug)]
pub struct Traced<'a> {
    /// The current manifest of the environment.
    pub manifest: &'a MergusManifest,
    /// The model of each table, by its name; a table it does not name is its own model.
    pub models: &'a BTreeMap<String, String>,
    /// The models built by a Polars step (MG-REQ-1122.4).
    pub polars: &'a BTreeSet<String>,
    /// The model the walk starts from.
    pub model: &'a str,
    /// Its column, when the walk starts from one.
    pub column: Option<&'a str>,
    /// Where the walk goes.
    pub direction: Direction,
}

/// The lineage of `traced`, against the ops tables of `settings` (MG-REQ-1122). Without an
/// ops database, which is then not created, the root has no input and no output. The caller
/// checks that the model and the column exist (MG-REQ-1122.1).
///
/// # Errors
///
/// Fails with [`OpsError::File`] when the ops directory cannot be read, with
/// [`OpsError::Database`] when the ops database cannot be opened or queried, and with
/// [`OpsError::Journal`] when the document does not match its contract.
pub fn lineage(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    traced: &Traced<'_>,
) -> Result<ValidDocument, OpsError> {
    let path = settings.database();
    let mut store = existing(database, files, settings)?;
    let readings = match store.as_mut() {
        Some(store) => readings(store, traced.manifest)?,
        None => BTreeMap::new(),
    };
    let mut walk = Walk::new(traced, &readings);
    let root = walk.run();
    let Found {
        mut nodes,
        edges,
        raw,
    } = walk.finish();
    if let Some(store) = store.as_mut() {
        versioned(store, &mut nodes, &raw)?;
    }
    let document = MergusLineage {
        contract: MergusLineage::NAME.to_owned(),
        contract_version: i64::from(MergusLineage::VERSION),
        environment: traced.manifest.environment.clone(),
        manifest_id: traced.manifest.manifest_id.clone(),
        direction: match traced.direction {
            Direction::Upstream => MergusLineageDirection::Upstream,
            Direction::Downstream => MergusLineageDirection::Downstream,
        },
        root,
        nodes,
        edges: edges
            .into_iter()
            .map(|(from, to)| Edge { from, to })
            .collect(),
    };
    validate(&document).map_err(|error| OpsError::Journal {
        path: path.display().to_string(),
        line: 0,
        reason: Text::verbatim(error.to_string()),
    })
}

/// The raw tables upstream of `model` in the lineage the entries of `manifest` were
/// published with, at table level, each with the load it read (MG-REQ-1122.3), sorted by
/// name; `models` gives the model of each table.
pub(crate) fn raw_upstream(
    store: &mut OpsStore,
    manifest: &MergusManifest,
    models: &BTreeMap<String, String>,
    model: &str,
) -> Result<Vec<Node>, OpsError> {
    let readings = readings(store, manifest)?;
    let polars = BTreeSet::new();
    let traced = Traced {
        manifest,
        models,
        polars: &polars,
        model,
        column: None,
        direction: Direction::Upstream,
    };
    let mut walk = Walk::new(&traced, &readings);
    walk.run();
    let Found { nodes, raw, .. } = walk.finish();
    let mut nodes: Vec<Node> = nodes
        .into_iter()
        .filter(|node| node.kind == NodeKind::Raw)
        .collect();
    versioned(store, &mut nodes, &raw)?;
    Ok(nodes)
}

/// Gives each raw node of `nodes` the version of its load, that of the run that reads it, as
/// `raw` gives it by node id.
fn versioned(
    store: &mut OpsStore,
    nodes: &mut [Node],
    raw: &BTreeMap<String, Reader>,
) -> Result<(), OpsError> {
    for node in nodes.iter_mut() {
        if let Some(reader) = raw.get(&node.id) {
            node.version = raw_version(store, &node.name, reader)?;
        }
    }
    Ok(())
}

/// The ops database of `settings`, or `None` when it does not exist, which is then not
/// created.
pub(crate) fn existing(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
) -> Result<Option<OpsStore>, OpsError> {
    let path = settings.database();
    let exists = files.exists(&path).map_err(|source| OpsError::File {
        path: path.display().to_string(),
        source,
    })?;
    if exists {
        OpsStore::open(database, files, settings).map(Some)
    } else {
        Ok(None)
    }
}
