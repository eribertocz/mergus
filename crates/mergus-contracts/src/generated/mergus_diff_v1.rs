//! The `mergus_diff` contract, version 1, generated from `schemas/mergus_diff/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// What `mergus diff <from> <to> --json` prints: how the current manifests of two environments differ (MG-REQ-1221.8).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusDiff {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The environment compared from, whose manifest is the older one.
    pub from: Side,
    /// The environment compared to.
    pub to: Side,
    /// Each model whose definition differs between the two manifests, or that only one names, sorted by name (MG-REQ-1221.2).
    pub models: Vec<Model>,
    /// Each column of a table of `models` added, removed, or whose logical type or nullability changed, sorted by table then column (MG-REQ-1221.3).
    pub schema: Vec<ColumnChange>,
    /// The Ossie model hash of each manifest (MG-REQ-1221.4).
    pub schema_gate: SchemaGate,
    /// Each table whose physical table or pin differs, sorted by name (MG-REQ-1221.5).
    pub rows: Vec<TableRows>,
    /// Each test of a model of `models`, with its status on each side, sorted by model then test (MG-REQ-1221.6).
    pub tests: Vec<Test>,
    /// What rebuilding the tables of `to` that `from` does not share would cost (MG-REQ-1221.7).
    pub cost: Cost,
}

/// An environment and its current manifest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Side {
    /// The name of the environment.
    pub environment: String,
    /// The current manifest of the environment.
    pub manifest_id: String,
}

/// A model whose definition differs (MG-REQ-1221.2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// The name of its table in the manifests.
    pub name: String,
    /// The class of the change (MG-REQ-1204.3), or `added` or `removed` when only `to` or only `from` names it.
    pub class: ModelClass,
}

/// The class of the change (MG-REQ-1204.3), or `added` or `removed` when only `to` or only `from` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelClass {
    /// `compatible`.
    #[serde(rename = "compatible")]
    Compatible,
    /// `breaking`.
    #[serde(rename = "breaking")]
    Breaking,
    /// `added`.
    #[serde(rename = "added")]
    Added,
    /// `removed`.
    #[serde(rename = "removed")]
    Removed,
}

/// A column that changed, from the `catalog_schema` documents of the two manifests (MG-REQ-1221.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnChange {
    /// The table of the column.
    pub table: String,
    /// The name of the column.
    pub column: String,
    /// Whether only `to` has it, only `from` has it, or its logical type or nullability changed.
    pub change: ColumnChangeChange,
    /// The column in `from`; absent when it is added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Column>,
    /// The column in `to`; absent when it is removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Column>,
}

/// Whether only `to` has it, only `from` has it, or its logical type or nullability changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColumnChangeChange {
    /// `added`.
    #[serde(rename = "added")]
    Added,
    /// `removed`.
    #[serde(rename = "removed")]
    Removed,
    /// `changed`.
    #[serde(rename = "changed")]
    Changed,
}

/// The logical type and nullability of a column.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    /// Its `logical_type` in the `catalog_schema` document, as canonical JSON.
    pub logical_type: String,
    /// Whether it is nullable.
    pub nullable: bool,
}

/// The schema gate of each manifest, which passed before it was published (MG-REQ-1221.4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchemaGate {
    /// The `model_hash` of the manifest of `from`.
    pub from_model_hash: String,
    /// The `model_hash` of the manifest of `to`.
    pub to_model_hash: String,
    /// Whether the two differ.
    pub differs: bool,
}

/// The rows of a table on each side, read at its pinned version (MG-REQ-1221.5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableRows {
    /// The name of the table in the manifests.
    pub table: String,
    /// Its rows in `from`; absent when `from` does not name it or does not pin it at a DuckLake snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Rows>,
    /// Its rows in `to`; absent when `to` does not name it or does not pin it at a DuckLake snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Rows>,
}

/// The row count and sums of one side of a table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rows {
    /// The number of rows. An integer from 0.
    pub row_count: i64,
    /// The sum of each numeric column present on both sides without a PII label (MG-REQ-1035), sorted by column.
    pub sums: Vec<Sum>,
}

/// The sum of a numeric column.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sum {
    /// The name of the column.
    pub column: String,
    /// The sum, as DuckDB writes it as text; absent when the column holds no value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sum: Option<String>,
}

/// A test of a model and its status on each side, from the `ops.quality` rows of the run that published each manifest (MG-REQ-1221.6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Test {
    /// The name of the table of the model in the manifests.
    pub model: String,
    /// The name of the test.
    pub test: String,
    /// Its `status` in the run that published `from`; absent when that run has no row of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_status: Option<String>,
    /// Its `status` in the run that published `to`; absent when that run has no row of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_status: Option<String>,
}

/// The tables `to` shares with `from` and what recomputing the others cost (MG-REQ-1221.7).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    /// The number of tables of `to` that `from` names with the same physical table and pin. An integer from 0.
    pub shared: i64,
    /// The number of the other tables of `to`. An integer from 0.
    pub others: i64,
    /// The sum of the `duration_ms` of the `ops.steps` rows of those others in the run that published `to`. An integer from 0.
    pub duration_ms: i64,
}

impl crate::Contract for MergusDiff {
    const NAME: &'static str = "mergus_diff";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.0.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_diff/v1/schema.json");
}
