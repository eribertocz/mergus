//! The ops of a command run in a project: its journal and its log in the ops directory, the
//! journals other runs left, and the finalizer's load of its own journal (MG-REQ-1101 to
//! MG-REQ-1104, MG-REQ-0277, MG-REQ-0278).

pub(crate) mod alerts;

use std::collections::BTreeMap;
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

use recovery::recovered;
pub(crate) use recovery::settings;

use crate::commands::error::CommandError;
use crate::commands::ports::Ports;
use crate::commands::project;
use alerts::Alerts;
use mergus_contracts::Diagnostic;

/// The journal and the log of one command.
pub(crate) struct Ops<'a> {
    files: &'a dyn FileSystem,
    database: Option<&'a dyn Database>,
    clock: &'a dyn Clock,
    settings: OpsSettings,
    run_id: String,
    /// The lock of the journal, held until the finalizer ends (MG-REQ-1102.6).
    lock: Option<JournalLock>,
    journal: Option<Journal<'a>>,
    /// Why the journal stopped being written, when it did.
    broken: Option<String>,
    log: Log<'a>,
    /// The engine and the start of each step started, by step id.
    steps: BTreeMap<String, (String, String)>,
    /// The `timestamp` of the run's `run_started` event, once emitted.
    started_at: Option<String>,
    /// The warnings of opening: journals kept again, a journal not created.
    warnings: Vec<Diagnostic>,
    /// The `command` of the run's `run_started` event, the `action` of its audit entry
    /// (MG-REQ-1055.1).
    action: String,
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
    /// creates its journal; `None` outside a project, which has no ops directory
    /// (MG-REQ-0278.1). A lock that cannot be taken is a journal that cannot be created
    /// (MG-REQ-1102.5). A project whose configuration is not valid gets no retention
    /// (MG-REQ-1104.1). State of another state version gets no ops: the command writes
    /// nothing (MG-REQ-1541.2).
    pub(crate) fn open(ports: &Ports<'a>, run_id: &str) -> Option<Self> {
        let root = project::find(ports.environment, ports.files).ok()?;
        if !crate::commands::migrate::current(ports, &root) {
            return None;
        }
        let settings = settings(ports, &root);
        let mut warnings = Vec::new();
        let lock = take_lock(ports.files, &settings, run_id, &mut warnings);
        if let Some(database) = ports.ops_database {
            let now = ports.clock.now();
            warnings.extend(recovered(database, ports.files, &settings, run_id, now));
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
            database: ports.ops_database,
            clock: ports.clock,
            log: Log::new(ports.files, ports.clock, &settings, run_id),
            settings,
            run_id: run_id.to_owned(),
            lock,
            journal,
            broken: None,
            steps: BTreeMap::new(),
            started_at: None,
            warnings,
            action: String::new(),
            host: ports.environment.host_name(),
            witness: ports.witness,
            planned: Planned::default(),
            alerts: Alerts::of_project(ports, recovery::project_toml(ports, &root).as_ref()),
        })
    }

    /// Keeps, for the run report, what the run takes from its plan and stage 4.
    pub(crate) fn planned(&mut self) -> &mut Planned {
        &mut self.planned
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
                .insert(text("step_id"), (text("engine"), text("timestamp")));
        }
        self.append(LineKind::Event, event)?;
        if event["type"] == "step_finished" {
            self.step(event)?;
        }
        Ok(())
    }

    /// Appends the `ops.steps` row of the `step_finished` event `event`, and logs it.
    fn step(&mut self, event: &Value) -> Result<(), CommandError> {
        let step_id = event["step_id"].as_str().unwrap_or_default();
        let (engine, started_at) = self.steps.remove(step_id).unwrap_or_default();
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
        let model = event["model"].as_str().unwrap_or_default();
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

    /// Appends `row`, a row of the ops table of `kind`, with the run's `run_id` and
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

    /// The monitor history of `model` in the ops tables, for this run (MG-REQ-0817); empty
    /// when the ops database cannot be read, which never blocks a run (MG-REQ-0277).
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
                self.broken.get_or_insert(error.to_string());
                Ok(())
            }
        }
    }

    /// The finalizer's load: loads the journal with `finished` into the ops tables, appends
    /// `finished` to it and commits (MG-REQ-1102.3, MG-REQ-1102.6). Returns the runs whose
    /// detail retention removed. Nothing to do without a journal (MG-REQ-1102.5).
    ///
    /// # Errors
    ///
    /// Fails with the cause when the journal cannot be loaded or the load committed; the
    /// journal is kept (MG-REQ-0277.1).
    pub(crate) fn load(&mut self, finished: &Value) -> Result<Vec<String>, String> {
        if let Some(cause) = &self.broken {
            return Err(cause.clone());
        }
        let Some(journal) = self.journal.as_ref() else {
            return Ok(Vec::new());
        };
        let Some(database) = self.database else {
            return Err("no database can open the ops database".to_owned());
        };
        let pending = [(LineKind::Event, finished.clone())];
        let now = self.clock.now();
        let prepared = prepare(
            database,
            self.files,
            &self.settings,
            journal.path(),
            &pending,
            now,
        )
        .map_err(|error| error.to_string())?;
        self.append(LineKind::Event, finished)
            .map_err(|error| error.to_string())?;
        if let Some(cause) = &self.broken {
            return Err(cause.clone());
        }
        prepared.commit().map_err(|error| error.to_string())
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
    /// Nothing is appended when the ops directory cannot hold the journal, whose warning was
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
        if self.journal.is_none() {
            return Ok(None);
        }
        let entry = AuditEntry {
            time: self.clock.now(),
            action: &self.action,
            run_id: &self.run_id,
            environment,
            actor: actor.as_ref(),
            host: self.host.as_deref(),
            exit_code: code,
        };
        match append_audit(self.files, &self.settings, &entry, self.witness, self.clock) {
            Ok(()) => Ok(None),
            Err(OpsError::SecretLeak(leak)) => Err(CommandError::Internal(leak)),
            Err(error) => Ok(Some(warning(format!(
                "the audit log `{}` was not appended to: {error}",
                shown(&self.settings.audit())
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
        write_report(self.files, &self.settings, &report)
    }

    /// The warning `MG-1101` of a journal kept because of `cause` (MG-REQ-0277.1).
    pub(crate) fn kept(&self, cause: &str) -> Diagnostic {
        warning(format!(
            "the journal `{}` was kept: {cause}",
            shown(&self.settings.journal(&self.run_id))
        ))
    }

    /// Appends the incident of a journal not loaded (MG-REQ-0277.2), naming `cause`.
    pub(crate) fn incident(&mut self, cause: &str) -> Result<(), CommandError> {
        let Some(journal) = self.journal.as_ref() else {
            return Ok(());
        };
        let affected = self
            .files
            .read(journal.path())
            .ok()
            .and_then(|bytes| JournalLines::parse("", &String::from_utf8_lossy(&bytes)).ok())
            .map_or_else(|| vec!["ops.runs".to_owned()], |lines| lines.tables());
        let opened_at = rfc3339(self.clock.now());
        let row = load_incident(&self.run_id, cause, &affected, &opened_at);
        self.append(LineKind::Incident, &row)
    }
}

/// Takes the lock of the journal of `run_id` (MG-REQ-1102.6); `None`, with the warning of a
/// journal that cannot be created, when it cannot be taken (MG-REQ-1102.5).
fn take_lock(
    files: &dyn FileSystem,
    settings: &OpsSettings,
    run_id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> Option<JournalLock> {
    let error = match JournalLock::take(files, settings, run_id) {
        Ok(Some(lock)) => return Some(lock),
        Ok(None) => OpsError::File {
            path: shown(&settings.journal_lock(run_id)),
            source: mergus_ports::PortError::Conflict("held by another command".into()),
        },
        Err(error) => error,
    };
    warnings.push(not_created(settings, &error));
    None
}

/// The warning `MG-1101` of a journal the ops directory cannot hold (MG-REQ-1102.5).
fn not_created(settings: &OpsSettings, error: &OpsError) -> Diagnostic {
    warning(format!(
        "the ops directory `{}` cannot hold the journal of this run, which goes on without \
         one: {error}",
        shown(&settings.dir)
    ))
}

/// A warning `MG-1101` saying `message`.
fn warning(message: String) -> Diagnostic {
    let mut diagnostic = Diagnostic::of_code(LOAD_FAILED, message);
    diagnostic.warning = true;
    diagnostic
}

/// `path` as a diagnostic shows it.
fn shown(path: &Path) -> String {
    path.display().to_string()
}
