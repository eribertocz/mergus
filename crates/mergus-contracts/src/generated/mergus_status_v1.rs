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

impl crate::Contract for MergusStatus {
    const NAME: &'static str = "mergus_status";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.0.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_status/v1/schema.json");
}
