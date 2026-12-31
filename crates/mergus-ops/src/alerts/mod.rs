//! Alerts (MG-REQ-1124, MG-REQ-1125): at each check, the incidents of an environment are
//! opened and resolved in `incidents` and `alerts`, then the event of each one not yet
//! sent goes to the webhook of `[alerts]` as a `mergus_alert` document.
//!
//! [`run_findings`] decides what the end of a run opens and resolves from its journal and its
//! plan's model graph; [`check`] records it and sends the events.

mod decide;
mod record;
mod rows;
mod send;

use std::time::Duration;

pub use mergus_contracts::generated::mergus_alert_v1::{MergusAlertKind as AlertKind, RootKind};
use mergus_ports::{Clock, Database, FileSystem, Network, Random};
use mergus_security::SecretString;

pub use decide::{Lacking, RunFacts, run_findings};
pub use send::AlertWarning;

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::store::OpsStore;
use crate::time::rfc3339;

/// The warning of an alert event that could not be sent (MG-REQ-1124.4).
pub const ALERT_NOT_SENT: &str = "MG-1104";

/// The code and English catalog title of the kinds whose root is not a model
/// (MG-REQ-1125.1).
const CODED: [(AlertKind, &str, &str); 4] = [
    (
        AlertKind::FreshnessBreach,
        "MG-1105",
        "A table is older than its freshness target",
    ),
    (
        AlertKind::VolumeAnomaly,
        "MG-1106",
        "A volume monitor warned",
    ),
    (
        AlertKind::AbnormalDuration,
        "MG-1107",
        "A run took more than twice its usual time",
    ),
    (
        AlertKind::EmergencyBrake,
        "MG-1108",
        "The schedule paused after repeated failures",
    ),
];

/// How long a check waits for a busy operations before the decisions of the run are lost
/// (MG-REQ-1124.6).
const BUSY: Duration = Duration::from_secs(10);

/// How long a check waits between two tries of a busy operations.
const BUSY_PAUSE: Duration = Duration::from_millis(250);

/// The name of `kind`, as `alerts.kind` and the document write it.
#[must_use]
pub fn kind_name(kind: AlertKind) -> &'static str {
    match kind {
        AlertKind::RunFailed => "run_failed",
        AlertKind::QualityBlocked => "quality_blocked",
        AlertKind::FreshnessBreach => "freshness_breach",
        AlertKind::VolumeAnomaly => "volume_anomaly",
        AlertKind::AbnormalDuration => "abnormal_duration",
        AlertKind::EmergencyBrake => "emergency_brake",
    }
}

/// The kind named `name`, or `None`.
fn kind_of(name: &str) -> Option<AlertKind> {
    [
        AlertKind::RunFailed,
        AlertKind::QualityBlocked,
        AlertKind::FreshnessBreach,
        AlertKind::VolumeAnomaly,
        AlertKind::AbnormalDuration,
        AlertKind::EmergencyBrake,
    ]
    .into_iter()
    .find(|kind| kind_name(*kind) == name)
}

/// The kind of the root of an incident of `kind` (MG-REQ-1125.1).
#[must_use]
pub fn root_kind(kind: AlertKind) -> RootKind {
    match kind {
        AlertKind::RunFailed | AlertKind::QualityBlocked => RootKind::Model,
        AlertKind::FreshnessBreach | AlertKind::VolumeAnomaly => RootKind::Table,
        AlertKind::AbnormalDuration => RootKind::Environment,
        AlertKind::EmergencyBrake => RootKind::Schedule,
    }
}

/// The code and English catalog title of `kind`, for a kind whose root is not a model
/// (MG-REQ-1125.1); `None` for `run_failed` and `quality_blocked`, whose code is the error's.
#[must_use]
pub fn kind_code(kind: AlertKind) -> Option<(&'static str, &'static str)> {
    CODED
        .iter()
        .find(|(coded, _, _)| *coded == kind)
        .map(|(_, code, title)| (*code, *title))
}

/// An incident a check finds: what opens it when no incident of its key is open
/// (MG-REQ-1125.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incident {
    /// Its kind.
    pub kind: AlertKind,
    /// The name of its root: a model or table, or the environment for an environment or
    /// schedule root.
    pub root: String,
    /// The `MG-####` code of its cause.
    pub code: String,
    /// Its probable cause, with no data value.
    pub cause: String,
    /// The root and the tables downstream of it that are affected, unique and sorted.
    pub affected_tables: Vec<String>,
    /// The root model's `owner`, when it declares one (MG-REQ-1125.4).
    pub owner: Option<String>,
}

impl Incident {
    /// The incident of `kind`, a kind with its own code ([`kind_code`]), rooted at `root`;
    /// `None` for `run_failed` and `quality_blocked`.
    #[must_use]
    pub fn coded(
        kind: AlertKind,
        root: &str,
        affected_tables: Vec<String>,
        owner: Option<String>,
    ) -> Option<Self> {
        let (code, cause) = kind_code(kind)?;
        Some(Self {
            kind,
            root: root.to_owned(),
            code: code.to_owned(),
            cause: cause.to_owned(),
            affected_tables: sorted(affected_tables),
            owner,
        })
    }

    /// The `alerts.model` of the incident: its root's name for a model or table root,
    /// else `None` (MG-REQ-1124.5).
    #[must_use]
    pub fn model(&self) -> Option<&str> {
        matches!(root_kind(self.kind), RootKind::Model | RootKind::Table)
            .then_some(self.root.as_str())
    }
}

/// `tables` unique, in ascending UTF-8 byte order (MG-REQ-1124.3).
fn sorted(mut tables: Vec<String>) -> Vec<String> {
    tables.sort();
    tables.dedup();
    tables
}

/// What resolves the open incidents of a kind and an `alerts.model`, whatever their code
/// (MG-REQ-1125.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// The kind.
    pub kind: AlertKind,
    /// The `alerts.model`: the root model or table, `None` for an environment or
    /// schedule root.
    pub model: Option<String>,
}

/// What one check opens and resolves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    /// The incidents found, each opened unless one of its key is open.
    pub opened: Vec<Incident>,
    /// The keys whose open incidents are resolved.
    pub resolved: Vec<Resolved>,
    /// The duration of the run that ends, in milliseconds, which opens or resolves
    /// `abnormal_duration` against the history of `runs` (MG-REQ-1124.2); `None` at a
    /// check that is not the end of a run.
    pub duration_ms: Option<i64>,
}

/// A secret of `[alerts]`, resolved or not (MG-REQ-1124.4).
pub enum AlertSecret {
    /// Its value.
    Resolved(SecretString),
    /// Its reference resolved to nothing.
    Unresolved,
}

/// The webhook of `[alerts]` (MG-REQ-1124.1).
pub struct Webhook {
    /// The URL.
    pub url: AlertSecret,
    /// The signing key, when `signing_key` is declared.
    pub signing_key: Option<AlertSecret>,
}

/// One check of the alerts of an environment (MG-REQ-1124.5).
pub struct Check<'a> {
    /// The project's name.
    pub project: &'a str,
    /// The environment.
    pub environment: &'a str,
    /// The run that opens the incidents found.
    pub run_id: &'a str,
    /// What the check found.
    pub findings: Findings,
    /// The webhook, when `[alerts]` is declared.
    pub webhook: Option<&'a Webhook>,
}

/// The ports a check uses.
#[derive(Clone, Copy)]
pub struct AlertPorts<'a> {
    /// Opens operations.
    pub database: &'a dyn Database,
    /// Holds the work folder.
    pub files: &'a dyn FileSystem,
    /// Sends the events (MG-REQ-1124.4).
    pub network: &'a dyn Network,
    /// Gives the time of the check, and waits between tries.
    pub clock: &'a dyn Clock,
    /// Draws the `incident_id` of each incident opened (MG-REQ-1125.2).
    pub random: &'a dyn Random,
}

/// Whether `environment` records and sends no alert: `dev`, or a name starting with `dev-`
/// (MG-REQ-1124.1).
#[must_use]
pub fn is_silent(environment: &str) -> bool {
    environment == "dev" || environment.starts_with("dev-")
}

/// Runs `check` on the operations of `settings` in the three steps of MG-REQ-1124.5: one
/// transaction opens and resolves the incidents; then, with a webhook, the events not yet
/// sent are sent, oldest first; then each one sent is marked. Returns the warnings `MG-1104`
/// of the events not sent, which wait for a later check. A silent environment does nothing.
///
/// # Errors
///
/// Fails with the error of the operations when the first step cannot be written, after
/// trying again for 10 seconds while another command writes there (MG-REQ-1124.6); nothing is recorded then.
pub fn check(
    ports: AlertPorts<'_>,
    settings: &OpsSettings,
    check: &Check<'_>,
) -> Result<Vec<AlertWarning>, OpsError> {
    if is_silent(check.environment) {
        return Ok(Vec::new());
    }
    let mut store = recorded(ports, settings, check)?;
    let Some(webhook) = check.webhook else {
        return Ok(Vec::new());
    };
    Ok(send::send(&mut store, ports, check, webhook))
}

/// The first step, tried again while operations are busy, for at most [`BUSY`]; the store
/// it wrote.
fn recorded(
    ports: AlertPorts<'_>,
    settings: &OpsSettings,
    check: &Check<'_>,
) -> Result<OpsStore, OpsError> {
    let start = ports.clock.monotonic().elapsed();
    loop {
        let now = rfc3339(ports.clock.now());
        let attempt = OpsStore::open(ports.database, ports.files, settings, ports.clock).and_then(
            |mut store| record::record(&mut store, ports.random, check, &now).map(|()| store),
        );
        match attempt {
            // A wait changes only what another command does: any other error is told at once.
            Err(error)
                if error.met_another_writer()
                    && ports.clock.monotonic().elapsed().saturating_sub(start) < BUSY =>
            {
                ports.clock.sleep(BUSY_PAUSE);
            }
            other => return other,
        }
    }
}
