//! The check of alerts at the end of a run (MG-REQ-1124, MG-REQ-1125): what the run opens
//! and resolves, recorded in the ops tables, and the events sent to the webhook of
//! `[alerts]`, before `run_finished` (MG-REQ-1124.6).

use std::collections::BTreeMap;

use mergus_ops::alerts::{
    ALERT_NOT_SENT, AlertPorts, AlertSecret, Check, RunFacts, Webhook, check, run_findings,
};
use mergus_ops::{JournalLines, LOAD_FAILED, OpsSettings};
use mergus_plan::Plan;
use mergus_ports::{Clock, Database, Environment, FileSystem, Keychain, Network, Random};
use mergus_project::Effective;
use mergus_runtime::ReadProject;
use mergus_security::{SecretRef, resolve};
use serde_json::Value;

use super::{Ops, shown};
use crate::catalog;
use crate::diagnostic::Diagnostic;
use crate::run::Ports;

/// The secret references of `[alerts]`: `webhook` and `signing_key`, each `None` when it is
/// not a reference.
type Declared = (Option<SecretRef>, Option<Option<SecretRef>>);

/// What the check of a run needs beside its journal.
pub(crate) struct Alerts<'a> {
    network: &'a dyn Network,
    random: &'a dyn Random,
    environment: &'a dyn Environment,
    keychain: &'a dyn Keychain,
    /// The project's `name`.
    project: String,
    /// `[alerts]`, when declared.
    declared: Option<Declared>,
    /// The input tables of each model, by model.
    inputs: BTreeMap<String, Vec<String>>,
    /// The declared `owner` of each model that has one.
    owners: BTreeMap<String, String>,
}

/// Where a check reads and writes.
struct Place<'p> {
    database: &'p dyn Database,
    files: &'p dyn FileSystem,
    clock: &'p dyn Clock,
    settings: &'p OpsSettings,
    run_id: &'p str,
    environment: &'p str,
}

impl Ops<'_> {
    /// Keeps the model graph of `plan` and the owners of its models in `read` for the check
    /// of alerts.
    pub(crate) fn keep_models(&mut self, plan: &Plan, read: &ReadProject) {
        self.alerts.keep(plan, read);
    }

    /// The check of alerts at the end of a `run` or `backfill` on `environment`, which ends
    /// with exit `code` after `duration_ms`, before `run_finished` (MG-REQ-1124.6): its
    /// warnings. Nothing without a journal or a database to read it into.
    pub(crate) fn alerts(&self, code: u8, environment: &str, duration_ms: i64) -> Vec<Diagnostic> {
        let (Some(database), Some(journal), None) =
            (self.database, self.journal.as_ref(), self.broken.as_ref())
        else {
            return Vec::new();
        };
        if !matches!(self.action.as_str(), "run" | "backfill") {
            return Vec::new();
        }
        let lines = self.files.read(journal.path()).ok().and_then(|bytes| {
            JournalLines::parse(&shown(journal.path()), &String::from_utf8_lossy(&bytes)).ok()
        });
        let Some(lines) = lines else {
            return Vec::new();
        };
        let place = Place {
            database,
            files: self.files,
            clock: self.clock,
            settings: &self.settings,
            run_id: &self.run_id,
            environment,
        };
        self.alerts.check(&place, &lines, code, duration_ms)
    }
}

impl<'a> Alerts<'a> {
    /// The alerts of the project whose `project.toml` is `project`.
    pub(crate) fn of_project(ports: &Ports<'a>, project: Option<&Value>) -> Self {
        let text =
            |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let declared = project
            .and_then(|project| project.get("alerts"))
            .map(|alerts| {
                let reference =
                    |key: &str| text(alerts, key).and_then(|text| SecretRef::parse(&text));
                let signing_key = alerts.get("signing_key").map(|_| reference("signing_key"));
                (reference("webhook"), signing_key)
            });
        Self {
            network: ports.network,
            random: ports.random,
            environment: ports.environment,
            keychain: ports.keychain,
            project: project
                .and_then(|project| text(project, "name"))
                .unwrap_or_default(),
            declared,
            inputs: BTreeMap::new(),
            owners: BTreeMap::new(),
        }
    }

    /// Keeps the model graph of `plan`, each model with its input tables (MG-REQ-1124.7),
    /// and the declared owner of each of its models in `read` (MG-REQ-1125.4).
    fn keep(&mut self, plan: &Plan, read: &ReadProject) {
        self.inputs = plan
            .document()
            .steps
            .iter()
            .map(|step| (step.model.clone(), step.inputs.clone()))
            .collect();
        self.owners = read
            .models
            .iter()
            .filter(|model| self.inputs.contains_key(&model.options.name))
            .filter_map(|model| match model.options.options.get("owner") {
                Some(Effective::Single(owner)) => owner
                    .value
                    .as_str()
                    .map(|owner| (model.options.name.clone(), owner.to_owned())),
                _ => None,
            })
            .collect();
    }

    /// The check at the end of the run of `lines` in `place`, which ends with exit `code`
    /// after `duration_ms`: the warnings `MG-1104` of the events not sent, or the warning
    /// `MG-1101` when the ops database could not record the run's decisions
    /// (MG-REQ-1124.4, MG-REQ-1124.6).
    fn check(
        &self,
        place: &Place<'_>,
        lines: &JournalLines,
        code: u8,
        duration_ms: i64,
    ) -> Vec<Diagnostic> {
        let title = |code: &str| catalog::title(code);
        let facts = RunFacts {
            exit_code: code,
            duration_ms,
            inputs: &self.inputs,
            owners: &self.owners,
            title: &title,
        };
        let webhook = self
            .declared
            .as_ref()
            .map(|declared| self.webhook(declared));
        let checked = Check {
            project: &self.project,
            environment: place.environment,
            run_id: place.run_id,
            findings: run_findings(lines, &facts),
            webhook: webhook.as_ref(),
        };
        let ports = AlertPorts {
            database: place.database,
            files: place.files,
            network: self.network,
            clock: place.clock,
            random: self.random,
        };
        match check(ports, place.settings, &checked) {
            Ok(warnings) => warnings
                .iter()
                .map(|warning| warn(ALERT_NOT_SENT, warning.message()))
                .collect(),
            Err(error) => vec![warn(
                LOAD_FAILED,
                format!("the alerts of this run were not recorded: {error}"),
            )],
        }
    }

    /// Records `findings` of a check that is not the end of a run in the ops database of
    /// `settings`, for the environment of `ports`, the incidents opened with `run_id`, and
    /// sends their events (MG-REQ-0748.7, MG-REQ-1124.5): the messages of the events not sent.
    ///
    /// # Errors
    ///
    /// Fails with what is wrong when the ops database cannot record them; nothing is recorded
    /// then, and the next check tries again.
    pub(crate) fn record(
        &self,
        ports: &Ports<'_>,
        settings: &OpsSettings,
        run_id: &str,
        findings: mergus_ops::alerts::Findings,
    ) -> Result<Vec<String>, String> {
        let database = ports
            .ops_database
            .ok_or_else(|| "no database opens `ops.duckdb`".to_owned())?;
        let webhook = self
            .declared
            .as_ref()
            .map(|declared| self.webhook(declared));
        let checked = Check {
            project: &self.project,
            environment: ports.env,
            run_id,
            findings,
            webhook: webhook.as_ref(),
        };
        let alert_ports = AlertPorts {
            database,
            files: ports.files,
            network: self.network,
            clock: ports.clock,
            random: self.random,
        };
        check(alert_ports, settings, &checked)
            .map(|warnings| {
                warnings
                    .iter()
                    .map(mergus_ops::alerts::AlertWarning::message)
                    .collect()
            })
            .map_err(|error| error.to_string())
    }

    /// The webhook of `declared`, its secrets resolved (MG-REQ-1001).
    fn webhook(&self, (url, signing_key): &Declared) -> Webhook {
        let secret = |reference: &Option<SecretRef>| {
            reference
                .as_ref()
                .and_then(|reference| resolve(reference, self.environment, self.keychain).ok())
                .map_or(AlertSecret::Unresolved, AlertSecret::Resolved)
        };
        Webhook {
            url: secret(url),
            signing_key: signing_key.as_ref().map(secret),
        }
    }
}

/// The warning `code` saying `message`.
fn warn(code: &'static str, message: String) -> Diagnostic {
    let mut diagnostic = Diagnostic::of_code(code, message);
    diagnostic.warning = true;
    diagnostic
}
