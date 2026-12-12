//! The `mergus_run_report` contract, version 1, generated from `schemas/mergus_run_report/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// The report of one run, written by its finalizer as `reports/<run_id>.json` in the ops directory (MG-REQ-1106). It holds names, counts, durations and codes, never a row value. It has either `manifest_id` or `not_published`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusRunReport {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The run, as its events name it (MG-REQ-0296.1).
    pub run_id: String,
    /// The command of the run, as `run_started` names it.
    pub command: String,
    /// The environment of the run (MG-REQ-0296.5).
    pub environment: String,
    /// Who started the run (MG-REQ-0264, MG-REQ-1108).
    pub actor: Actor,
    /// When the run started: the `timestamp` of `run_started`, RFC 3339 in UTC.
    pub started_at: String,
    /// When the run finished: the `timestamp` of `run_finished`, RFC 3339 in UTC.
    pub finished_at: String,
    /// How the run ended, as `run_finished` says.
    pub status: MergusRunReportStatus,
    /// The exit code of the run, as `run_finished` says.
    pub exit_code: i64,
    /// The `MG-####` code of the error that ended a failed run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// The plan the run executed (MG-REQ-0743); absent when no plan was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<String>,
    /// One object per plan step, in plan order (MG-REQ-1106.3).
    pub models: Vec<Model>,
    /// One object per gate checked (MG-REQ-1106.4).
    pub gates: Vec<Gate>,
    /// One object per `quality_result` event, in order (MG-REQ-1106.4).
    pub tests: Vec<Test>,
    /// One object per test with a failing-row sample (MG-REQ-0815), never a row value (MG-REQ-1106.4).
    pub failing_row_samples: Vec<Sample>,
    /// The manifest the run published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_id: Option<String>,
    /// Why the run published nothing: the code of the cause, an `MG-####` error code or `nothing_to_publish` when every step was skipped (MG-REQ-1106.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_published: Option<String>,
}

/// How the run ended, as `run_finished` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergusRunReportStatus {
    /// `succeeded`.
    #[serde(rename = "succeeded")]
    Succeeded,
    /// `failed`.
    #[serde(rename = "failed")]
    Failed,
}

/// Who started a command (MG-REQ-0264).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    /// The identifier of the actor.
    pub id: String,
    /// What the actor is.
    pub kind: ActorKind,
    /// The identifier of the person an agent or a service acts for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<String>,
}

/// What the actor is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorKind {
    /// `person`.
    #[serde(rename = "person")]
    Person,
    /// `agent`.
    #[serde(rename = "agent")]
    Agent,
    /// `service`.
    #[serde(rename = "service")]
    Service,
}

/// One plan step (MG-REQ-1106.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// The model of the step.
    pub model: String,
    /// What the plan decided: `skip`, `full` or `incremental`.
    pub action: ModelAction,
    /// The periods the plan computed for the step, as the plan writes them; empty for `skip` and `full`.
    pub periods: Vec<Period>,
    /// The rows the step wrote; absent for a step that did not run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<i64>,
    /// How long the step took, in milliseconds; absent for a step that did not run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    /// The boundaries of the step (MG-REQ-0747.1), as the plan writes them.
    pub boundaries: Vec<Boundary>,
}

/// What the plan decided: `skip`, `full` or `incremental`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelAction {
    /// `skip`.
    #[serde(rename = "skip")]
    Skip,
    /// `full`.
    #[serde(rename = "full")]
    Full,
    /// `incremental`.
    #[serde(rename = "incremental")]
    Incremental,
}

/// One period a step recomputes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Period {
    /// The start of the period, an RFC 3339 timestamp in UTC.
    pub start: String,
    /// The end of the period, an RFC 3339 timestamp in UTC.
    pub end: String,
}

/// Where data crosses from one segment to another (MG-REQ-0633).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Boundary {
    /// The index of the segment the data leaves.
    pub from: i64,
    /// The index of the segment the data enters.
    pub to: i64,
    /// The names of the columns crossing, in their output order.
    pub columns: Vec<String>,
    /// How the data crosses (MG-REQ-0633).
    pub transport: BoundaryTransport,
}

/// How the data crosses (MG-REQ-0633).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoundaryTransport {
    /// `arrow`.
    #[serde(rename = "arrow")]
    Arrow,
    /// `parquet`.
    #[serde(rename = "parquet")]
    Parquet,
}

/// One gate checked (MG-REQ-1106.4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    /// The name of the gate.
    pub gate: String,
    /// Whether the gate passed or blocked the run.
    pub status: GateStatus,
}

/// Whether the gate passed or blocked the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GateStatus {
    /// `passed`.
    #[serde(rename = "passed")]
    Passed,
    /// `blocked`.
    #[serde(rename = "blocked")]
    Blocked,
}

/// One `quality_result` event (MG-REQ-1106.4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Test {
    /// The model tested.
    pub model: String,
    /// The test.
    pub test: String,
    /// The status of the test, as the event says.
    pub status: String,
    /// The number of failing rows, as the event says.
    pub failing_rows: i64,
}

/// The failing-row sample of one test (MG-REQ-1106.4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    /// The model tested.
    pub model: String,
    /// The test.
    pub test: String,
    /// The number of rows stored in `ops.failing_rows`.
    pub rows: i64,
}

impl crate::Contract for MergusRunReport {
    const NAME: &'static str = "mergus_run_report";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.0.0";
    const SCHEMA: &'static str =
        include_str!("../../../../schemas/mergus_run_report/v1/schema.json");
}
