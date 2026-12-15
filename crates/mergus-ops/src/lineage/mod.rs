//! `mergus lineage`: the lineage of a model or one of its columns in the current manifest of
//! an environment, upstream to raw tables or downstream to the last models, with the version
//! each node came from (MG-REQ-1122). Nothing is written.

mod read;
mod walk;

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_lineage_v1::{Edge, MergusLineage, MergusLineageDirection};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::{Contract, ValidDocument, validate};
use mergus_ports::{Database, FileSystem};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::store::OpsStore;
use read::{raw_version, readings};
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

/// What [`lineage`] finds.
#[derive(Debug)]
pub enum Lineage {
    /// The `mergus_lineage` document (MG-REQ-1122.5).
    Document(ValidDocument),
    /// The column is not one the lineage of the model names: the columns it names
    /// (MG-REQ-1122.1).
    UnknownColumn(BTreeSet<String>),
}

/// The lineage of `traced`, against the ops tables of `settings` (MG-REQ-1122). Without an
/// ops database, which is then not created, the root has no input and no output.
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
) -> Result<Lineage, OpsError> {
    let path = settings.database();
    let exists = files.exists(&path).map_err(|source| OpsError::File {
        path: path.display().to_string(),
        source,
    })?;
    let mut store = if exists {
        Some(OpsStore::open(database, files, settings)?)
    } else {
        None
    };
    let readings = match store.as_mut() {
        Some(store) => readings(store, traced.manifest)?,
        None => BTreeMap::new(),
    };
    if let Some(column) = traced.column {
        let columns: BTreeSet<String> = readings
            .get(traced.model)
            .map(|reading| {
                reading
                    .rows
                    .iter()
                    .filter_map(|row| row.column.clone())
                    .collect()
            })
            .unwrap_or_default();
        if !columns.is_empty() && !columns.contains(column) {
            return Ok(Lineage::UnknownColumn(columns));
        }
    }
    let mut walk = Walk::new(traced, &readings);
    let root = walk.run();
    let Found {
        mut nodes,
        edges,
        raw,
    } = walk.finish();
    if let Some(store) = store.as_mut() {
        for node in nodes.iter_mut() {
            if let Some(started_at) = raw.get(&node.id) {
                node.version = raw_version(store, &node.name, started_at)?;
            }
        }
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
    validate(&document)
        .map(Lineage::Document)
        .map_err(|error| OpsError::Journal {
            path: path.display().to_string(),
            line: 0,
            reason: error.to_string(),
        })
}
