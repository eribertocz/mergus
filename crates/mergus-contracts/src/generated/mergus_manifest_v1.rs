//! The `mergus_manifest` contract, version 1, generated from `schemas/mergus_manifest/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// The publication manifest of an environment: the catalog documents it publishes, the tables a reader may read and the recipe that pins each one, chained to its predecessor by hash (`contracts/manifest.md`). A member that a rule calls null is absent (MG-REQ-0253.6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusManifest {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The identifier of the manifest, drawn from the `Random` port when it is built: 32 lowercase hexadecimal characters, not all zero (MG-REQ-0296.1).
    pub manifest_id: String,
    /// The name of the environment.
    pub environment: String,
    /// The manifest this one replaces; absent for the first manifest of the environment. 32 lowercase hexadecimal characters, not all zero (MG-REQ-0296.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_manifest_id: Option<String>,
    /// The `manifest_id` of the `prod` manifest the run of an environment other than `prod` read when it planned; absent for `prod`, and when `prod` had not published (MG-REQ-1209.2). 32 lowercase hexadecimal characters, not all zero (MG-REQ-0296.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_manifest_id: Option<String>,
    /// The `catalog_schema` document it publishes (MG-REQ-0245.4).
    pub schema_document_id: DocumentId,
    /// The `catalog_state` document it publishes (MG-REQ-0245.4).
    pub state_document_id: DocumentId,
    /// When it was published: RFC 3339 in UTC with milliseconds and `Z`, such as `2026-11-29T12:00:00.000Z` (MG-REQ-0296.3).
    pub published_at: String,
    /// The end of its rollback window (MG-REQ-0255): RFC 3339 in UTC with milliseconds and `Z`, such as `2026-11-29T12:00:00.000Z` (MG-REQ-0296.3).
    pub readable_until: String,
    /// One entry per DuckLake catalog the tables are read from; empty when no table is in a DuckLake catalog (MG-REQ-0258).
    pub catalogs: Vec<Catalog>,
    /// One entry per gold, `connect` and `live` table (MG-REQ-0253).
    pub tables: Vec<Table>,
    /// The Ossie model hash the catalog was validated against: the `model_hash` of `integrity_checks`, copied verbatim (MG-REQ-0214). Absent from a document of version 2, and only from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_hash: Option<String>,
    /// The run that produced it: 32 lowercase hexadecimal characters, not all zero (MG-REQ-0296.1).
    pub run_id: String,
    /// The Mergus version that produced it, as in the plan.
    pub mergus_version: String,
    /// The Git commit the run was built from, when the project is in a Git work tree with no change under the project directory when the run plans; absent otherwise, or when there is no `git` program (MG-REQ-1209.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_commit: Option<String>,
    /// The `hash` of the manifest named by `previous_manifest_id`; absent for the first manifest of the environment (MG-REQ-0250.2). `sha256:` and 64 lowercase hexadecimal digits (MG-REQ-0250.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_hash: Option<String>,
    /// The SHA-256 of the canonical JSON of the manifest without `hash`: `sha256:` and 64 lowercase hexadecimal digits (MG-REQ-0250.1).
    pub hash: String,
}

/// The identifier of a catalog document (MG-REQ-0211).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentId {
    /// The origin of the catalog, such as `ducklake:prod`: a non-empty string (MG-REQ-0211.1).
    pub origin: String,
    /// The snapshot of the catalog. A string of the decimal digits of the storage's integer version, never a JSON number (MG-REQ-0253.7).
    pub snapshot: String,
}

/// A DuckLake catalog the tables are read from (MG-REQ-0258).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    /// The engine of the catalog.
    pub engine: String,
    /// The logical location of the catalog, with no credential (MG-REQ-0254): the attach string of its metadata catalog, such as `ducklake:<file>` or `ducklake:sqlite:<file>` (MG-REQ-0254.8).
    pub location: String,
    /// The directory or object-store prefix of the catalog's data files; absent in a manifest written before it (MG-REQ-0254.8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_path: Option<String>,
    /// The snapshot of the catalog. A string of the decimal digits of the storage's integer version, never a JSON number (MG-REQ-0253.7).
    pub snapshot_id: String,
}

/// One table a reader may read (MG-REQ-0253.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    /// The logical name of the table.
    pub name: String,
    /// The physical name of the table.
    pub physical: String,
    /// The definition hash of the model the table holds: 64 lowercase hexadecimal digits; absent for an entry written before definitions (MG-REQ-1201.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<String>,
    /// The fingerprint of the result the table holds, that of the step it was written from: 64 lowercase hexadecimal digits; absent for a summary and for an entry written before 1.5.0 (MG-REQ-0712).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    /// The publication level of the table.
    pub level: TableLevel,
    /// The engine the table is read with: `ducklake`, `iceberg`, `delta`, `parquet`, or for a `connect` or `live` table the source's engine, such as `postgres` (MG-REQ-0254).
    pub engine: String,
    /// The catalog URL, path or object-store prefix the table is read from, with no credential (MG-REQ-0254).
    pub location: String,
    /// Whether the table is encrypted.
    pub encrypted: bool,
    /// The native version that `pin` reads; absent at levels C, C+ and F (MG-REQ-0253.7). A string of the decimal digits of the storage's integer version, never a JSON number (MG-REQ-0253.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_version: Option<String>,
    /// The data token of the table (MG-REQ-0251); a version for levels A, A-ext and B; absent at level F.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_token: Option<String>,
    /// The number of rows of the table; absent at level F. An integer from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_count: Option<i64>,
    /// Whether the table is read live from its source.
    pub live: bool,
    /// How fresh the data of the table is (MG-REQ-0259).
    pub freshness: Freshness,
    /// The recipe that reads the published version of the table (MG-REQ-0253.2).
    pub pin: Pin,
    /// The quality tests of the table (MG-REQ-0253.3).
    pub quality: Quality,
    /// The health of the table (MG-REQ-0253.3).
    pub health: Health,
    /// The labelled columns of the table and their labels, sorted by column, no column twice; absent when no column is labelled (MG-REQ-1037.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pii: Option<Vec<PiiColumn>>,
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

/// The publication level of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableLevel {
    /// `A`.
    #[serde(rename = "A")]
    A,
    /// `A-ext`.
    #[serde(rename = "A-ext")]
    AExt,
    /// `B`.
    #[serde(rename = "B")]
    B,
    /// `C`.
    #[serde(rename = "C")]
    C,
    /// `C+`.
    #[serde(rename = "C+")]
    CPlus,
    /// `F`.
    #[serde(rename = "F")]
    F,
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

/// The recipe of a table (MG-REQ-0249): `kind` and exactly the members of its kind (MG-REQ-0253.2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    /// The kind of the recipe.
    pub kind: PinKind,
    /// The snapshot read, for `ducklake_snapshot` and `iceberg_snapshot` only. A string of the decimal digits of the storage's integer version, never a JSON number (MG-REQ-0253.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
    /// The version read, for `delta_version`, and for `connect` when the source has one. A string of the decimal digits of the storage's integer version, never a JSON number (MG-REQ-0253.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The files read, for `parquet_files` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    /// The table read, for `clickhouse_table` only (MG-REQ-0244).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
}

/// The kind of the recipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PinKind {
    /// `ducklake_snapshot`.
    #[serde(rename = "ducklake_snapshot")]
    DucklakeSnapshot,
    /// `iceberg_snapshot`.
    #[serde(rename = "iceberg_snapshot")]
    IcebergSnapshot,
    /// `delta_version`.
    #[serde(rename = "delta_version")]
    DeltaVersion,
    /// `parquet_files`.
    #[serde(rename = "parquet_files")]
    ParquetFiles,
    /// `connect`.
    #[serde(rename = "connect")]
    Connect,
    /// `clickhouse_table`.
    #[serde(rename = "clickhouse_table")]
    ClickhouseTable,
    /// `live`.
    #[serde(rename = "live")]
    Live,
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

/// One labelled column of a table and its labels (MG-REQ-1037.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PiiColumn {
    /// The column name.
    pub column: String,
    /// The labels of the column, a non-empty array, sorted, each once.
    pub labels: Vec<PiiColumnLabelsItem>,
}

/// A label: `pii` or `pseudonymized` (MG-REQ-1035.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PiiColumnLabelsItem {
    /// `pii`.
    #[serde(rename = "pii")]
    Pii,
    /// `pseudonymized`.
    #[serde(rename = "pseudonymized")]
    Pseudonymized,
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

impl crate::Contract for MergusManifest {
    const NAME: &'static str = "mergus_manifest";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.7.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_manifest/v1/schema.json");
}
