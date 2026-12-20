//! The `mergus_why` contract, version 1, generated from `schemas/mergus_why/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// What `mergus why <model> --json` prints: the last decision about one model and the facts behind it (MG-REQ-0740.3). A member with no value is absent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusWhy {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The environment.
    pub environment: String,
    /// The model.
    pub model: String,
    /// The last decision about the model (MG-REQ-0740.1); absent when nothing decided about it yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<MergusWhyDecision>,
    /// The run that ran, skipped or failed the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// Why it ran: trigger names, `fresh`, or `manual` for a run the schedule did not start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasons: Option<Vec<String>>,
    /// The inputs of a model that ran whose version differs from the previous run's plan (MG-REQ-0743).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_inputs: Option<Vec<String>>,
    /// The `MG-####` code of the error of the run that failed the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// What holds a waiting model; absent when nothing does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_by: Option<MergusWhyHeldBy>,
    /// When a waiting model becomes due, or the next time of its triggers, RFC 3339 in UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_at: Option<String>,
    /// The freshness target of the model, as declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fresh: Option<String>,
    /// The age of the model's table in whole seconds (MG-REQ-0731.1), when every raw table it reads was checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_seconds: Option<i64>,
    /// The `data_as_of` of the model's table in the current manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_as_of: Option<String>,
    /// Every raw table the model reads through its lineage, by `source` then `table`.
    pub sources: Vec<Source>,
}

/// The last decision about the model (MG-REQ-0740.1); absent when nothing decided about it yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergusWhyDecision {
    /// `ran`.
    #[serde(rename = "ran")]
    Ran,
    /// `skipped`.
    #[serde(rename = "skipped")]
    Skipped,
    /// `failed`.
    #[serde(rename = "failed")]
    Failed,
    /// `waiting`.
    #[serde(rename = "waiting")]
    Waiting,
}

/// What holds a waiting model; absent when nothing does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergusWhyHeldBy {
    /// `pause`.
    #[serde(rename = "pause")]
    Pause,
    /// `lease`.
    #[serde(rename = "lease")]
    Lease,
    /// `run`.
    #[serde(rename = "run")]
    Run,
    /// `retry`.
    #[serde(rename = "retry")]
    Retry,
}

/// One raw table the model reads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// Its source.
    pub source: String,
    /// Its declared table.
    pub table: String,
    /// The `started_at` of its newest succeeded load by a run of the environment (MG-REQ-0731.1), RFC 3339 in UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loaded_at: Option<String>,
    /// The last `watermark_after` of the load registry (MG-REQ-0514).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watermark_after: Option<String>,
}

impl crate::Contract for MergusWhy {
    const NAME: &'static str = "mergus_why";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.0.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_why/v1/schema.json");
}
