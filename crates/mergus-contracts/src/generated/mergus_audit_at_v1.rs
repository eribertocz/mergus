//! The `mergus_audit_at` contract, version 1, generated from `schemas/mergus_audit_at/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// What `mergus audit <table> --at <time> --json` prints: the manifest, version, quality and source loads a table had at that time (MG-REQ-1123.5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusAuditAt {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The environment whose pointer is read.
    pub environment: String,
    /// The table audited, as the manifest names it.
    pub table: String,
    /// The manifest the pointer of the environment named at the time (MG-REQ-1123.2).
    pub manifest_id: String,
    /// When that manifest was published, as the manifest writes it.
    pub published_at: String,
    /// Whether that manifest was withdrawn later (MG-REQ-0256).
    pub withdrawn: bool,
    /// The entry of the table in that manifest.
    pub entry: Entry,
    /// Whether the ops tables still hold the run of that manifest; when false, `quality` and `loads` are empty because retention removed them (MG-REQ-1123.4).
    pub retained: bool,
    /// The `ops.quality` rows of the manifest's run for the model of the table, sorted by `test` then `recorded_at`.
    pub quality: Vec<Test>,
    /// The raw tables upstream of the model in that run, sorted by `table`, each with the load it read (MG-REQ-1122.3).
    pub loads: Vec<Load>,
}

/// The members of the table's manifest entry that MG-REQ-1123.3 names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// The physical name of the table.
    pub physical: String,
    /// The native version of the table; absent when the entry has none (MG-REQ-0253.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_version: Option<String>,
    /// How fresh the data of the table was (MG-REQ-0259).
    pub freshness: Freshness,
    /// The quality tests of the table (MG-REQ-0253.3).
    pub quality: Quality,
    /// The health of the table (MG-REQ-0253.3).
    pub health: Health,
}

/// How fresh the data of a table is (MG-REQ-0259).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Freshness {
    /// When its data was extracted: `_extracted_at` truncated to milliseconds, RFC 3339 in UTC with milliseconds and `Z`, such as `2026-11-29T12:00:00.000Z` (MG-REQ-0296.3). Absent for `connect` and `live` tables, and without a raw load (MG-REQ-0259.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_as_of: Option<String>,
    /// The freshness the model declares: a positive integer followed by `m`, `h` or `d` (MG-REQ-0366.5). Absent when the model declares none (MG-REQ-0259.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fresh: Option<String>,
}

/// The quality tests of a table (MG-REQ-0253.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quality {
    /// The outcome of its tests.
    pub status: QualityStatus,
    /// The number of tests that passed. An integer from 0.
    pub passed: i64,
    /// The number of tests that warned. An integer from 0.
    pub warned: i64,
    /// The number of tests that failed. An integer from 0.
    pub failed: i64,
}

/// The outcome of its tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityStatus {
    /// `passed`.
    #[serde(rename = "passed")]
    Passed,
    /// `warned`.
    #[serde(rename = "warned")]
    Warned,
    /// `failed`.
    #[serde(rename = "failed")]
    Failed,
}

/// The health of a table (MG-REQ-0253.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health {
    /// The health status.
    pub status: HealthStatus,
    /// Why the table has this status; absent when the status has no reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The health status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HealthStatus {
    /// `healthy`.
    #[serde(rename = "healthy")]
    Healthy,
    /// `stale`.
    #[serde(rename = "stale")]
    Stale,
    /// `degraded`.
    #[serde(rename = "degraded")]
    Degraded,
}

/// One `ops.quality` row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Test {
    /// The test.
    pub test: String,
    /// The kind of the test.
    pub kind: String,
    /// Its outcome.
    pub status: String,
    /// The rows that failed it; absent when not recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failing_rows: Option<i64>,
    /// The value it measured; absent when not recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured: Option<i64>,
    /// When it was recorded, RFC 3339 in UTC.
    pub recorded_at: String,
}

/// A raw table upstream of the model, and the newest succeeded load of it that finished before the run started (MG-REQ-1122.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Load {
    /// The raw table, as `raw.<table>`.
    pub table: String,
    /// The run of the load; absent when no load is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// When the load finished, RFC 3339 in UTC; absent when no load is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// The rows of the load; absent when not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<i64>,
}

impl crate::Contract for MergusAuditAt {
    const NAME: &'static str = "mergus_audit_at";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.0.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_audit_at/v1/schema.json");
}
