//! The `mergus_alert` contract, version 1, generated from `schemas/mergus_alert/v1/schema.json` by `cargo xtask contracts-generate`.
//! Do not edit.

use serde::{Deserialize, Serialize};

/// One alert event sent to the webhook of `[alerts]`: an incident opened or resolved, with its probable cause and no data value or secret (MG-REQ-1124.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergusAlert {
    /// The name of the contract.
    pub contract: String,
    /// The major version of the contract.
    pub contract_version: i64,
    /// The incident the event is about, 32 lowercase hexadecimal characters; a receiver drops an `incident_id` and `event` it already has.
    pub incident_id: String,
    /// Whether the incident was opened or resolved.
    pub event: MergusAlertEvent,
    /// What the incident is about.
    pub kind: MergusAlertKind,
    /// The name of the project.
    pub project: String,
    /// The environment of the incident.
    pub environment: String,
    /// The run that opened the incident, 32 lowercase hexadecimal characters.
    pub run_id: String,
    /// The first failing point found by walking lineage up.
    pub root: Root,
    /// The `MG-####` code of the probable cause.
    pub code: String,
    /// The probable cause: the English catalog title of `code`, or `test <test> failed` for a blocking test; for a table that raw lacks, also since when it fails and the date of the data that the reports show (MG-REQ-0754.3).
    pub cause: String,
    /// The root and the tables downstream of it that are affected, unique, in ascending UTF-8 byte order; empty for an environment or schedule root.
    pub affected_tables: Vec<String>,
    /// The `owner` of the root model; absent when it declares none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// When the incident was opened, RFC 3339 in UTC with milliseconds.
    pub opened_at: String,
    /// When the incident was resolved, RFC 3339 in UTC with milliseconds; absent in an `opened` event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<String>,
}

/// Whether the incident was opened or resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergusAlertEvent {
    /// `opened`.
    #[serde(rename = "opened")]
    Opened,
    /// `resolved`.
    #[serde(rename = "resolved")]
    Resolved,
}

/// What the incident is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergusAlertKind {
    /// `run_failed`.
    #[serde(rename = "run_failed")]
    RunFailed,
    /// `quality_blocked`.
    #[serde(rename = "quality_blocked")]
    QualityBlocked,
    /// `freshness_breach`.
    #[serde(rename = "freshness_breach")]
    FreshnessBreach,
    /// `volume_anomaly`.
    #[serde(rename = "volume_anomaly")]
    VolumeAnomaly,
    /// `abnormal_duration`.
    #[serde(rename = "abnormal_duration")]
    AbnormalDuration,
    /// `emergency_brake`.
    #[serde(rename = "emergency_brake")]
    EmergencyBrake,
}

/// The root of an incident.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Root {
    /// What the root is.
    pub kind: RootKind,
    /// The name of the model or table, or of the environment, which also names its schedule.
    pub name: String,
}

/// What the root is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RootKind {
    /// `model`.
    #[serde(rename = "model")]
    Model,
    /// `table`.
    #[serde(rename = "table")]
    Table,
    /// `environment`.
    #[serde(rename = "environment")]
    Environment,
    /// `schedule`.
    #[serde(rename = "schedule")]
    Schedule,
}

impl crate::Contract for MergusAlert {
    const NAME: &'static str = "mergus_alert";
    const VERSION: u32 = 1;
    const SEMANTIC_VERSION: &'static str = "1.0.1";
    const SCHEMA: &'static str = include_str!("../../../../schemas/mergus_alert/v1/schema.json");
}
