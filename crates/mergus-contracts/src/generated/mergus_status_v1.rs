//! The `mergus_status` contract, version 1, generated from `schemas/mergus_status/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// What `mergus status --json` prints: the health of every table of the current manifest of an environment (MG-REQ-1121.4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusStatus {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The environment whose current manifest is read.
    pub environment: String,
    /// The current manifest of the environment.
    pub manifest_id: String,
    /// When the health was computed, RFC 3339 in UTC.
    pub checked_at: String,
    /// Every table of the manifest, sorted by name.
    pub tables: Vec<Table>,
    /// The tables that raw lacks to be complete, sorted by `table`; absent when there is none (MG-REQ-0754.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_tables: Option<Vec<MissingTable>>,
    /// When the raw that the tables come from was complete, RFC 3339 in UTC; absent before the first one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_completed_at: Option<String>,
}

/// The health of one table (MG-REQ-1121.2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    /// The name of the table in the manifest.
    pub name: String,
    /// The state of the table.
    pub state: TableState,
    /// Why the table has this state, in the order last run, freshness, quality; empty when it is healthy.
    pub reasons: Vec<String>,
    /// The tables of raw it comes from whose rows are of an earlier load than the others, sorted by `table`; absent when there is none (MG-REQ-0755.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older_inputs: Option<Vec<OlderInput>>,
    /// How far the lineage of the table can be trusted: `complete` when every table it comes from is known, back to raw, and only through SQL; `partial` when some way passes through Python or some part does not come from raw; `none` when nothing comes from raw (MG-REQ-1129).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage: Option<TableLineage>,
    /// Why it is not complete, in one sentence that names the model and the line; absent when it is (MG-REQ-1129.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage_cause: Option<String>,
}

/// The state of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableState {
    /// `healthy`.
    #[serde(rename = "healthy")]
    Healthy,
    /// `warning`.
    #[serde(rename = "warning")]
    Warning,
    /// `failing`.
    #[serde(rename = "failing")]
    Failing,
}

/// How far the lineage of the table can be trusted: `complete` when every table it comes from is known, back to raw, and only through SQL; `partial` when some way passes through Python or some part does not come from raw; `none` when nothing comes from raw (MG-REQ-1129).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableLineage {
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

/// A table of raw whose rows are of an earlier load than the others (MG-REQ-0755.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OlderInput {
    /// The table, `raw.<table>`.
    pub table: String,
    /// When its rows were loaded, RFC 3339 in UTC.
    pub loaded_at: String,
}

/// A table of raw that did not load, so that no model is computed (MG-REQ-0754.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MissingTable {
    /// The table, `raw.<table>`.
    pub table: String,
    /// Since when it fails, RFC 3339 in UTC.
    pub failing_since: String,
    /// The `MG-####` code of its last error; absent when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl crate::Contract for MergusStatus {
    const NAME: &'static str = "mergus_status";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.2.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_status/v1/schema.json");
}
