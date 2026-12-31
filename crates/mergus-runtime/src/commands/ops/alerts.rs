//! The check of alerts at the end of a run (MG-REQ-1124, MG-REQ-1125): what the run opens
//! and resolves, recorded in operations, and the events sent to the webhook of
//! `[alerts]`, before `run_finished` (MG-REQ-1124.6).

use std::collections::BTreeMap;
use std::path::PathBuf;

use mergus_cycle::Missing;
use mergus_ops::alerts::{
    ALERT_NOT_SENT, AlertPorts, AlertSecret, Check, Lacking, RunFacts, Webhook, check, run_findings,
};
use mergus_ops::{
    FreshnessFacts, JournalLines, LOAD_FAILED, LineKind, OpsSettings, freshness_facts,
};
use mergus_plan::Plan;
use mergus_ports::{Clock, Database, Environment, FileSystem, Keychain, Network, Random};
use mergus_project::{Effective, ReadProject, SecretForm};
use mergus_publish::{breach_findings, current_manifest, fresh_tables, in_breach, with_loads};
use mergus_security::{Reference, SecretPlaces, Witness};
use serde_json::Value;

use super::{Ops, shown};
use crate::commands::catalog;
use crate::commands::ports::Ports;
use crate::commands::project;
use mergus_contracts::{Diagnostic, Text, Told, text};

/// The secret references of `[alerts]`: `webhook` and `signing_key`, each `None` when it is
/// not a reference.
type Declared = (Option<Reference>, Option<Option<Reference>>);

/// What the check of a run needs beside its journal.
pub(crate) struct Alerts<'a> {
    network: &'a dyn Network,
    random: &'a dyn Random,
    environment: &'a dyn Environment,
    keychain: &'a dyn Keychain,
    /// The files and the project root a secret file is read from (MG-REQ-1008.4).
    files: &'a dyn FileSystem,
    root: PathBuf,
    /// The witness of the values read (MG-REQ-0145).
    witness: Option<&'a Witness>,
    /// The project's `name`.
    project: String,
    /// `[alerts]`, when declared.
    declared: Option<Declared>,
    /// The input tables of each model, by model.
    inputs: BTreeMap<String, Vec<String>>,
    /// The declared `owner` of each model that has one.
    owners: BTreeMap<String, String>,
    /// The tables that raw lacks, by name.
    missing: BTreeMap<String, Lacking>,
    /// The project the run read, whose gold tables with `fresh` are checked for a breach at
    /// the end of the run (MG-REQ-0732.1).
    read: Option<ReadProject>,
    /// The retries that follow the run, from `--retries-left` (MG-REQ-0736.2).
    retries_left: u64,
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
    /// Keeps the project `read`, for the check of alerts of a run that plans nothing because raw is
    /// not complete.
    pub(crate) fn keep_project(&mut self, read: &ReadProject) {
        let models = read.models.iter();
        let inputs = models.map(|model| (model.options.name.clone(), model.inputs.clone()));
        self.alerts.keep(inputs.collect(), read);
    }

    /// Keeps the tables that raw lacks, for what their alerts say (MG-REQ-0754.3).
    pub(crate) fn keep_missing(&mut self, missing: &[Missing]) {
        let tables = missing.iter();
        let tables = tables.map(|table| {
            let lacking = Lacking {
                since: table.failing_since,
                shown: table.shown,
                code: table.code.map(str::to_owned),
            };
            (table.table.clone(), lacking)
        });
        self.alerts.missing = tables.collect();
    }

    /// Keeps the model graph of `plan` and the owners of its models in `read` for the check
    /// of alerts.
    pub(crate) fn keep_models(&mut self, plan: &Plan, read: &ReadProject) {
        let steps = plan.document().steps.iter();
        let inputs = steps.map(|step| (step.model.clone(), step.inputs.clone()));
        self.alerts.keep(inputs.collect(), read);
    }

    /// The ops of a run followed by `retries_left` retries, from `--retries-left`, for the
    /// check of alerts (MG-REQ-0736.2).
    #[must_use]
    pub(crate) fn with_retries_left(mut self, retries_left: u64) -> Self {
        self.alerts.retries_left = retries_left;
        self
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
        if !matches!(self.action.as_str(), "run" | "backfill" | "load") {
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
    /// The alerts of the project whose `project.toml` is `project`, whose references are read
    /// in any form: the project may not have been validated.
    pub(crate) fn of_project(ports: &Ports<'a>, project: Option<&Value>) -> Self {
        let text =
            |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let declared = project
            .and_then(|project| project.get("alerts"))
            .map(|alerts| {
                let reference = |key: &str| {
                    let form = SecretForm::of_value(alerts.get(key)?)?;
                    Reference::parse(&form.text())
                };
                let signing_key = alerts.get("signing_key").map(|_| reference("signing_key"));
                (reference("webhook"), signing_key)
            });
        Self {
            network: ports.network,
            random: ports.random,
            environment: ports.environment,
            keychain: ports.keychain,
            files: ports.files,
            root: project::find(ports.environment, ports.files).unwrap_or_default(),
            witness: ports.witness,
            project: project
                .and_then(|project| text(project, "name"))
                .unwrap_or_default(),
            declared,
            inputs: BTreeMap::new(),
            owners: BTreeMap::new(),
            missing: BTreeMap::new(),
            read: None,
            retries_left: 0,
        }
    }

    /// Keeps the model graph `inputs`, each model with its input tables (MG-REQ-1124.7),
    /// and the declared owner of each of its models in `read` (MG-REQ-1125.4).
    fn keep(&mut self, inputs: BTreeMap<String, Vec<String>>, read: &ReadProject) {
        self.inputs = inputs;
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
        self.read = Some(read.clone());
    }

    /// The check at the end of the run of `lines` in `place`, which ends with exit `code`
    /// after `duration_ms`: the warnings `MG-1104` of the events not sent, or the warning
    /// `MG-1101` when operations could not record the run's decisions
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
            retries_left: self.retries_left,
            now: place.clock.now(),
            missing: &self.missing,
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
        let mut warnings = match check(ports, place.settings, &checked) {
            Ok(warnings) => warnings
                .iter()
                .map(|warning| warn(ALERT_NOT_SENT, warning.message()))
                .collect(),
            Err(error) => vec![warn(
                LOAD_FAILED,
                text!("runtime-alerts-not-recorded", error = &error),
            )],
        };
        warnings.extend(self.breaches(place, ports, lines, webhook.as_ref()));
        warnings
    }

    /// The breach check at the end of the run of `lines` (MG-REQ-0732.1, MG-REQ-1124.2): each
    /// gold table with `fresh` in breach opens a `freshness_breach` incident whose `run_id` is
    /// the current manifest's, each one out of breach resolves its own; nothing when the
    /// environment never published.
    fn breaches(
        &self,
        place: &Place<'_>,
        ports: AlertPorts<'_>,
        lines: &JournalLines,
        webhook: Option<&Webhook>,
    ) -> Vec<Diagnostic> {
        let Some(read) = &self.read else {
            return Vec::new();
        };
        let tables = fresh_tables(read);
        if tables.is_empty() {
            return Vec::new();
        }
        let Ok(Some(manifest)) = current_manifest(
            place.files,
            &read.root,
            &read.configuration,
            place.environment,
        ) else {
            return Vec::new();
        };
        let (breached, fresh) = in_breach(&tables, &facts(place, lines), place.clock.now());
        let checked = Check {
            project: &self.project,
            environment: place.environment,
            run_id: &manifest.run_id,
            findings: breach_findings(&manifest, &breached, &fresh),
            webhook,
        };
        match check(ports, place.settings, &checked) {
            Ok(warnings) => warnings
                .iter()
                .map(|warning| warn(ALERT_NOT_SENT, warning.message()))
                .collect(),
            Err(error) => vec![warn(
                LOAD_FAILED,
                text!("runtime-breaches-not-recorded", error = &error),
            )],
        }
    }

    /// Records `findings` of a check that is not the end of a run in operations of
    /// `settings`, for the environment of `ports`, the incidents opened with `run_id`, and
    /// sends their events (MG-REQ-0748.7, MG-REQ-1124.5): the messages of the events not sent.
    ///
    /// # Errors
    ///
    /// Fails with what is wrong when operations cannot record them; nothing is recorded
    /// then, and the next check tries again.
    pub(crate) fn record(
        &self,
        ports: &Ports<'_>,
        settings: &OpsSettings,
        run_id: &str,
        findings: mergus_ops::alerts::Findings,
    ) -> Result<Vec<Text>, Text> {
        let database = ports
            .ops_database
            .ok_or_else(|| text!("runtime-no-ops-database"))?;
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
            .map_err(|error| error.text())
    }

    /// The webhook of `declared`, its secrets resolved (MG-REQ-1001).
    fn webhook(&self, (url, signing_key): &Declared) -> Webhook {
        let places = SecretPlaces {
            environment: self.environment,
            keychain: self.keychain,
            files: self.files,
            root: &self.root,
            witness: self.witness,
        };
        let secret = |reference: &Option<Reference>| {
            reference
                .as_ref()
                .and_then(|reference| places.resolve(reference, "alerts").ok())
                .map_or(AlertSecret::Unresolved, AlertSecret::Resolved)
        };
        Webhook {
            url: secret(url),
            signing_key: signing_key.as_ref().map(secret),
        }
    }
}

/// What operations of `place` know of the loads of each table, and the run's own `load` lines
/// (MG-REQ-0731.1).
fn facts(place: &Place<'_>, lines: &JournalLines) -> FreshnessFacts {
    let rows = lines.lines.iter();
    let rows: Vec<serde_json::Map<String, Value>> = rows
        .filter(|(kind, _)| *kind == LineKind::Load)
        .filter_map(|(_, data)| data.as_object().cloned())
        .collect();
    let facts = freshness_facts(
        place.database,
        place.files,
        place.settings,
        place.environment,
    );
    with_loads(facts.unwrap_or_default(), &rows)
}

/// The warning `code` saying `message`.
fn warn(code: &'static str, message: Text) -> Diagnostic {
    let mut diagnostic = Diagnostic::of_code(code, message);
    diagnostic.warning = true;
    diagnostic
}
