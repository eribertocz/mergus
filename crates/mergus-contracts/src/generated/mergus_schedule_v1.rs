//! The `mergus_schedule` contract, version 1, generated from `schemas/mergus_schedule/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// What `mergus schedule status --json` prints: what the schedule of an environment will do next and why (MG-REQ-0750.1). A member with no value is absent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusSchedule {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The environment of the schedule.
    pub environment: String,
    /// Whether a scheduler of the environment runs with this ops directory.
    pub scheduler_running: bool,
    /// Whether the computing of models is paused.
    pub paused: bool,
    /// Why it is paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_reason: Option<String>,
    /// The count of consecutive runs whose models failed.
    pub failed_runs: i64,
    /// The live publisher lease of the environment (MG-REQ-0734).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease: Option<Lease>,
    /// The run the scheduler started and has not seen end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_in_progress: Option<RunInProgress>,
    /// The one pending run (MG-REQ-0735).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
    /// The retry planned (MG-REQ-0736).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<Retry>,
    /// Every trigger of `project.toml`, sorted by name.
    pub triggers: Vec<Trigger>,
    /// Every gold table with `fresh`, sorted by model.
    pub tables: Vec<Table>,
    /// Whether the loads are paused too: a person pauses both, and the brake only the computing of models (MG-REQ-0756.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loads_paused: Option<bool>,
    /// The tables and connections of the loads that wait, `all` for every one; absent when none waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_loads: Option<Vec<String>>,
}

/// A publisher lease.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lease {
    /// The run that holds it.
    pub run_id: String,
    /// Its command.
    pub command: String,
    /// Its host.
    pub host: String,
    /// When it expires, RFC 3339 in UTC.
    pub expires_at: String,
}

/// A run in progress.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunInProgress {
    /// Its run, once its `run_started` event was seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

/// The pending run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    /// When its first reason came, RFC 3339 in UTC.
    pub since: String,
    /// Its reasons, in the order they came.
    pub reasons: Vec<String>,
}

/// A retry planned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Retry {
    /// When it is due, RFC 3339 in UTC.
    pub at: String,
    /// The retries left.
    pub retries_left: i64,
}

/// One trigger.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    /// Its name.
    pub name: String,
    /// What fires it.
    pub kind: TriggerKind,
    /// Its next time for a `cron` trigger, its next check for a `source` trigger, RFC 3339 in UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_at: Option<String>,
    /// When it last fired, RFC 3339 in UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_fired_at: Option<String>,
    /// The connections and tables it loads, `all` for every one, computing no model; absent when it runs the models (MG-REQ-0733.8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<Vec<String>>,
}

/// What fires it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerKind {
    /// `cron`.
    #[serde(rename = "cron")]
    Cron,
    /// `source`.
    #[serde(rename = "source")]
    Source,
}

/// One gold table with `fresh` (MG-REQ-0731).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    /// Its model.
    pub model: String,
    /// Its target, as declared.
    pub fresh: String,
    /// Its age in whole seconds, when every raw table it reads was checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_seconds: Option<i64>,
    /// When it becomes due, RFC 3339 in UTC; absent when it reads no raw table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_at: Option<String>,
}

impl crate::Contract for MergusSchedule {
    const NAME: &'static str = "mergus_schedule";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.1.0";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_schedule/v1/schema.json");
}
