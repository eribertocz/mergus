//! The `mergus_lineage` contract, version 1, generated from `schemas/mergus_lineage/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// What `mergus lineage --json` prints: the lineage of a model or of one of its columns, with the version each node came from (MG-REQ-1122.5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusLineage {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The environment whose current manifest is read.
    pub environment: String,
    /// The current manifest of the environment.
    pub manifest_id: String,
    /// Whether the walk goes to the inputs or to the outputs of the root.
    pub direction: MergusLineageDirection,
    /// The `id` of the node the walk starts from.
    pub root: String,
    /// Every node the walk reaches, the root included, sorted by `id`.
    pub nodes: Vec<Node>,
    /// Every edge between two nodes, sorted by `from` then `to`.
    pub edges: Vec<Edge>,
}

/// Whether the walk goes to the inputs or to the outputs of the root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergusLineageDirection {
    /// `upstream`.
    #[serde(rename = "upstream")]
    Upstream,
    /// `downstream`.
    #[serde(rename = "downstream")]
    Downstream,
}

/// A model or a raw table, or one of its columns (MG-REQ-1122.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    /// The name, with `.` and the column when the node is a column.
    pub id: String,
    /// Whether the node is a model or a raw table.
    pub kind: NodeKind,
    /// The model name, or the raw table as `raw.<table>`.
    pub name: String,
    /// The column; absent when the node is the whole table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    /// The version the node came from; absent when none is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<Version>,
    /// Why the node is followed differently, such as `column lineage not available for Python models`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The tables of raw it comes from whose rows are of an earlier load than the others, sorted by `table`; absent when there is none (MG-REQ-0755.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older_inputs: Option<Vec<OlderInput>>,
    /// How far the lineage of the node can be trusted: `complete` when every table it comes from is known, back to raw, and only through SQL; `partial` when some way passes through Python or some part does not come from raw; `none` when nothing comes from raw (MG-REQ-1129).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage: Option<NodeLineage>,
    /// Why it is not complete, in one sentence that names the model and the line; absent when it is (MG-REQ-1129.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage_cause: Option<String>,
}

/// Whether the node is a model or a raw table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind {
    /// `model`.
    #[serde(rename = "model")]
    Model,
    /// `raw`.
    #[serde(rename = "raw")]
    Raw,
}

/// How far the lineage of the node can be trusted: `complete` when every table it comes from is known, back to raw, and only through SQL; `partial` when some way passes through Python or some part does not come from raw; `none` when nothing comes from raw (MG-REQ-1129).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeLineage {
    /// `complete`.
    #[serde(rename = "complete")]
    Complete,
    /// `partial`.
    #[serde(rename = "partial")]
    Partial,
    /// `none`.
    #[serde(rename = "none")]
    None,
}

/// For a model, the `data_version` of its manifest entry; for a raw table, the newest succeeded load that finished before the reading run started.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    /// The `data_version` of the model's manifest entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_version: Option<String>,
    /// The run of the load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// When the load finished, RFC 3339 in UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// The rows of the load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<i64>,
}

/// An input of a node: `from` is the input, `to` the node that reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    /// The `id` of the input node.
    pub from: String,
    /// The `id` of the node that reads it.
    pub to: String,
}

/// A table of raw whose rows are of an earlier load than the others (MG-REQ-0755.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OlderInput {
    /// The table, `raw.<table>`.
    pub table: String,
    /// When its rows were loaded, RFC 3339 in UTC.
    pub loaded_at: String,
}

impl crate::Contract for MergusLineage {
    const NAME: &'static str = "mergus_lineage";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.2.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_lineage/v1/schema.json");
}
