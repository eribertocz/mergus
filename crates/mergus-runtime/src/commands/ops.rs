//! The ops of a command run in a project: its journal and its log in the work folder, the
//! journals other runs left, and the finalizer's load of its own journal (MG-REQ-1101 to
//! MG-REQ-1104, MG-REQ-0277).

pub(crate) mod alerts;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use mergus_contracts::generated::mergus_events_v1::Actor;
use mergus_ops::{
    AuditEntry, Field, Journal, JournalLines, JournalLock, LOAD_FAILED, Level, LineKind, Log,
    MonitorHistory, Name, OpsError, OpsSettings, Planned, append_audit, clean, load_incident,
    monitor_history, prepare, rfc3339, run_report, write_report,
};
use mergus_ports::{Clock, Database, FileSystem};
use mergus_security::Witness;
use serde_json::{Map, Value, json};

mod log_lines;
mod recovery;
pub(crate) mod start;

use recovery::{not_created, recovered, take_lock};
pub(crate) use recovery::{settings, settings_of};

use crate::commands::error::CommandError;
use crate::commands::ports::Ports;
use crate::commands::{project, trace};
use alerts::Alerts;
use mergus_contracts::{Diagnostic, Text, Told, text};

/// The journal and the log of one command.
pub(crate) struct Ops<'a> {
    files: &'a dyn FileSystem,
    /// What opens operations.
    database: Option<&'a dyn Database>,
    clock: &'a dyn Clock,
    settings: OpsSettings,
    run_id: String,
    /// The lock of the journal, held until the finalizer ends (MG-REQ-1102.6).
    lock: Option<JournalLock>,
    journal: Option<Journal<'a>>,
    /// Why the journal stopped being written, when it did.
    broken: Option<Text>,
    log: Log<'a>,
    /// The engine and the start of each step started, by model: two models with the same code and
    /// the same inputs have one step id.
    steps: BTreeMap<String, (String, String)>,
    /// The `timestamp` of the run's `run_started` event, once emitted.
    started_at: Option<String>,
    /// The warnings of opening: journals kept again, a journal not created.
    warnings: Vec<Diagnostic>,
    /// The `command` of the run's `run_started` event, the `action` of its audit entry
    /// (MG-REQ-1055.1).
    action: String,
    /// The tables of raw it goes on without, and why (MG-REQ-0755.5).
    without: Option<(Vec<String>, Option<String>)>,
    /// The host name the operating system reports, the `host` of its audit entry.
    host: Option<String>,
    /// The witness that checks the audit entry (MG-REQ-0145).
    witness: Option<&'a Witness>,
    /// What the run report takes from the plan and stage 4 (MG-REQ-1106).
    planned: Planned,
    /// What the check of alerts at the end of the run needs (MG-REQ-1124).
    alerts: Alerts<'a>,
}

impl<'a> Ops<'a> {
    /// The ops of the run `run_id` of the project the command works on: it takes the lock of
    /// its journal (MG-REQ-1102.6), loads the journals other runs left (MG-REQ-1102.4), then
    /// creates its journal; `None` outside a project, or without a cache
    /// directory for the work folder. A lock that cannot be taken is a journal that cannot be created
    /// (MG-REQ-1102.5). A project whose configuration is not valid gets no retention
    /// (MG-REQ-1104.1). State of another state version gets no ops: the command writes
    /// nothing (MG-REQ-1541.2).
    pub(crate) fn open(ports: &Ports<'a>, run_id: &str) -> Option<Self> {
        let root = project::find(ports.environment, ports.files).ok()?;
        if !crate::commands::state::current(ports, &root) {
            return None;
        }
        let settings = settings(ports, &root).ok()?;
        let mut warnings = Vec::new();
        let lock = take_lock(ports.files, &settings, run_id, &mut warnings);
        let database = ports.ops_database;
        if let Some(database) = database {
            let left = recovered(database, ports.files, &settings, run_id, ports.clock);
            warnings.extend(left);
        }
        let journal = match lock
            .as_ref()
            .map(|_| Journal::create(ports.files, &settings, run_id, ports.witness))
        {
            Some(Ok(journal)) => Some(journal),
            Some(Err(error)) => {
                warnings.push(not_created(&settings, &error));
                None
            }
            None => None,
        };
        Some(Self {
            files: ports.files,
            database,
            clock: ports.clock,
            log: Log::new(ports.files, ports.clock, &settings, run_id)
                .traced(trace::of(ports.environment)),
            settings,
            run_id: run_id.to_owned(),
            lock,
            journal,
            broken: None,
            steps: BTreeMap::new(),
            started_at: None,
            warnings,
            action: String::new(),
            without: None,
            host: ports.environment.host_name(),
            witness: ports.witness,
            planned: Planned::default(),
            alerts: Alerts::of_project(ports, recovery::project_toml(ports.files, &root).as_ref()),
        })
    }

    /// Keeps, for the run report, what the run takes from its plan and stage 4.
    pub(crate) fn planned(&mut self) -> &mut Planned {
        &mut self.planned
    }

    /// Keeps, for its audit entry, the `tables` that a person goes on without, and the `reason`
    /// they gave (MG-REQ-0755.5).
    pub(crate) fn goes_on_without(&mut self, tables: &BTreeSet<String>, reason: Option<&str>) {
        let tables: Vec<String> = tables.iter().cloned().collect();
        self.without = (!tables.is_empty()).then(|| (tables, reason.map(str::to_owned)));
    }

    /// The warnings of opening, once.
    pub(crate) fn take_warnings(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.warnings)
    }

    /// Appends `event`, as emitted, to the journal (MG-REQ-1102.2).
    ///
    /// # Errors
    ///
    /// Fails with [`CommandError::Internal`] when the event holds a secret value (MG-REQ-0145).
    pub(crate) fn event(&mut self, event: &Value) -> Result<(), CommandError> {
        if event["type"] == "run_started" {
            self.started_at = event["timestamp"].as_str().map(str::to_owned);
            event["command"]
                .as_str()
                .unwrap_or_default()
                .clone_into(&mut self.action);
        }
        if event["type"] == "step_started" {
            let text = |key: &str| event[key].as_str().unwrap_or_default().to_owned();
            self.steps
                .insert(text("model"), (text("engine"), text("timestamp")));
        }
        self.append(LineKind::Event, event)?;
        if event["type"] == "step_finished" {
            self.step(event)?;
        }
        Ok(())
    }

    /// Appends the `steps` row of the `step_finished` event `event`, and logs it.
    fn step(&mut self, event: &Value) -> Result<(), CommandError> {
        let step_id = event["step_id"].as_str().unwrap_or_default();
        let model = event["model"].as_str().unwrap_or_default();
        let (engine, started_at) = self.steps.remove(model).unwrap_or_default();
        let row = json!({
            "run_id": self.run_id,
            "step_id": step_id,
            "model": event["model"],
            "engine": engine,
            "status": event["status"],
            "rows": event["rows"],
            "bytes": event["bytes"],
            "duration_ms": event["duration_ms"],
            "peak_memory_bytes": null,
            "spill_bytes": null,
            "started_at": started_at,
            "finished_at": event["timestamp"],
        });
        self.append(LineKind::Step, &row)?;
        let count = |key: &str| event[key].as_u64().unwrap_or_default();
        if let (Ok(event), Ok(model), Ok(key), Ok(rows), Ok(took)) = (
            Name::new("step_finished"),
            Name::new(model),
            Name::new("model"),
            Name::new("rows"),
            Name::new("duration_ms"),
        ) {
            let fields = [
                (key, Field::Name(model)),
                (rows, Field::Count(count("rows"))),
                (
                    took,
                    Field::Duration(Duration::from_millis(count("duration_ms"))),
                ),
            ];
            // A log line that cannot be written changes nothing of the run.
            let _ = self.log.write(Level::Info, &event, &fields);
        }
        Ok(())
    }

    /// Appends `row`, a row of the table of `kind`, with the run's `run_id` and
    /// `recorded_at` now (MG-REQ-1102.2).
    ///
    /// # Errors
    ///
    /// Fails with [`CommandError::Internal`] when the row holds a secret value (MG-REQ-0145).
    pub(crate) fn row(
        &mut self,
        kind: LineKind,
        mut row: Map<String, Value>,
    ) -> Result<(), CommandError> {
        row.insert("run_id".to_owned(), json!(self.run_id));
        row.insert("recorded_at".to_owned(), json!(rfc3339(self.clock.now())));
        self.append(kind, &Value::Object(row))
    }

    /// The monitor history of `model` in operations, for this run (MG-REQ-0817); empty
    /// when operations cannot be read, which never blocks a run (MG-REQ-0277).
    pub(crate) fn history(&self, model: &str) -> MonitorHistory {
        let (Some(database), Some(started_at)) = (self.database, self.started_at.as_deref()) else {
            return MonitorHistory::default();
        };
        monitor_history(database, self.files, &self.settings, model, started_at).unwrap_or_default()
    }

    /// Appends one line, or remembers why the journal cannot be written.
    fn append(&mut self, kind: LineKind, data: &Value) -> Result<(), CommandError> {
        let Some(journal) = self.journal.as_mut() else {
            return Ok(());
        };
        match journal.append(kind, data) {
            Ok(()) => Ok(()),
            Err(OpsError::SecretLeak(leak)) => Err(CommandError::Internal(leak)),
            Err(error) => {
                self.broken.get_or_insert(error.text());
                Ok(())
            }
        }
    }

    /// The finalizer's load: loads the journal with `finished` into operations, appends
    /// `finished` to it and commits (MG-REQ-1102.3, MG-REQ-1102.6). Returns the runs whose
    /// detail retention removed. Nothing to do without a journal (MG-REQ-1102.5).
    ///
    /// # Errors
    ///
    /// Fails with the cause when the journal cannot be loaded or the load committed; the
    /// journal is kept (MG-REQ-0277.1).
    pub(crate) fn load(&mut self, finished: &Value) -> Result<Vec<String>, Text> {
        if let Some(cause) = &self.broken {
            return Err(cause.clone());
        }
        let Some(journal) = self.journal.as_ref() else {
            return Ok(Vec::new());
        };
        let Some(database) = self.database else {
            return Err(text!("runtime-cannot-open-ops"));
        };
        let pending = [(LineKind::Event, finished.clone())];
        let prepared = prepare(
            database,
            self.files,
            &self.settings,
            journal.path(),
            &pending,
            self.clock,
        )
        .map_err(|error| error.text())?;
        self.append(LineKind::Event, finished)
            .map_err(|error| error.text())?;
        if let Some(cause) = &self.broken {
            return Err(cause.clone());
        }
        prepared
            .commit(self.files, &self.settings)
            .map_err(|error| error.text())
    }

    /// The end of the finalizer, once `run_finished` is in the journal: writes the run report
    /// of the journal (MG-REQ-1106.1), then deletes the journal, and the details of
    /// `expired`, only when it was `loaded` and the report written (MG-REQ-1102.6). Returns
    /// the lock of the journal, which the caller releases last.
    pub(crate) fn close(&mut self, loaded: Option<&[String]>) -> Option<JournalLock> {
        if let Some(journal) = self.journal.take() {
            let reported = self.report(journal.path()).is_ok();
            let path = journal.close();
            if let (Some(expired), true) = (loaded, reported) {
                clean(self.files, &self.settings, &path, expired);
            }
        }
        self.lock.take()
    }

    /// Appends the audit entry of the command, which ends with exit `code` on `environment`,
    /// started by `actor` (MG-REQ-1055.1, MG-REQ-1107.2).
    /// Nothing is appended when the work folder cannot hold the journal, whose warning was
    /// given (MG-REQ-1055.2). Returns the warning `MG-1101` of an entry that could not be
    /// appended.
    ///
    /// # Errors
    ///
    /// Fails with [`CommandError::Internal`] when the entry holds a secret value (MG-REQ-0145).
    pub(crate) fn audit(
        &self,
        code: u8,
        environment: &str,
        actor: Option<&Actor>,
    ) -> Result<Option<Diagnostic>, CommandError> {
        let actor = actor.and_then(|actor| serde_json::to_value(actor).ok());
        let (Some(_), Some(database)) = (&self.journal, self.database) else {
            return Ok(None);
        };
        let entry = AuditEntry {
            time: self.clock.now(),
            action: &self.action,
            run_id: &self.run_id,
            environment,
            actor: actor.as_ref(),
            host: self.host.as_deref(),
            exit_code: code,
            without: self
                .without
                .as_ref()
                .map(|(tables, reason)| (tables.as_slice(), reason.as_deref())),
        };
        match append_audit(
            (database, self.files, self.clock),
            &self.settings,
            &entry,
            self.witness,
        ) {
            Ok(()) => Ok(None),
            Err(OpsError::SecretLeak(leak)) => Err(CommandError::Internal(leak)),
            Err(error) => Ok(Some(warning(text!(
                "runtime-audit-not-appended",
                path = self.settings.place.name(),
                error = &error
            )))),
        }
    }

    /// Writes the run report of the journal at `journal` (MG-REQ-1106.1).
    fn report(&self, journal: &Path) -> Result<(), OpsError> {
        let shown = shown(journal);
        let bytes = self.files.read(journal).map_err(|source| OpsError::File {
            path: shown.clone(),
            source,
        })?;
        let lines = JournalLines::parse(&shown, &String::from_utf8_lossy(&bytes))?;
        let report = run_report(&lines, &self.planned)?;
        self.database.map_or(Ok(()), |database| {
            write_report((database, self.files, self.clock), &self.settings, &report)
        })
    }

    /// The warning `MG-1101` of a journal kept because of `cause` (MG-REQ-0277.1).
    pub(crate) fn kept(&self, cause: &Text) -> Diagnostic {
        warning(text!(
            "runtime-journal-kept",
            path = shown(&self.settings.journal(&self.run_id)),
            error = cause
        ))
    }

    /// Appends the incident of a journal not loaded (MG-REQ-0277.2), naming `cause`.
    pub(crate) fn incident(&mut self, cause: &Text) -> Result<(), CommandError> {
        let Some(journal) = self.journal.as_ref() else {
            return Ok(());
        };
        let affected = self
            .files
            .read(journal.path())
            .ok()
            .and_then(|bytes| JournalLines::parse("", &String::from_utf8_lossy(&bytes)).ok())
            .map_or_else(|| vec!["runs".to_owned()], |lines| lines.tables());
        let opened_at = rfc3339(self.clock.now());
        let row = load_incident(&self.run_id, &cause.to_string(), &affected, &opened_at);
        self.append(LineKind::Incident, &row)
    }
}

/// A warning `MG-1101` saying `message`.
fn warning(message: Text) -> Diagnostic {
    let mut diagnostic = Diagnostic::of_code(LOAD_FAILED, message);
    diagnostic.warning = true;
    diagnostic
}

/// `path` as a diagnostic shows it.
fn shown(path: &Path) -> String {
    path.display().to_string()
}
