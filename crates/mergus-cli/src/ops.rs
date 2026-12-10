//! The ops of a command run in a project: its journal and its log in the ops directory, the
//! journals other runs left, and the finalizer's load of its own journal (MG-REQ-1101 to
//! MG-REQ-1104, MG-REQ-0277, MG-REQ-0278).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use mergus_ops::{
    Field, Journal, JournalLines, LOAD_FAILED, Level, LineKind, Log, Name, OpsError, OpsSettings,
    Prepared, clean, load_incident, prepare, recover, rfc3339,
};
use mergus_ports::{Clock, Database, FileSystem};
use serde_json::{Value, json};

use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::project;
use crate::run::Ports;

/// The journal and the log of one command.
pub(crate) struct Ops<'a> {
    files: &'a dyn FileSystem,
    database: Option<&'a dyn Database>,
    clock: &'a dyn Clock,
    settings: OpsSettings,
    run_id: String,
    journal: Option<Journal<'a>>,
    /// Why the journal stopped being written, when it did.
    broken: Option<String>,
    log: Log<'a>,
    /// The engine and the start of each step started, by step id.
    steps: BTreeMap<String, (String, String)>,
}

impl<'a> Ops<'a> {
    /// The ops of the run `run_id` of the project the command works on, after loading the
    /// journals other runs left (MG-REQ-1102.4); `None` outside a project, which has no ops
    /// directory (MG-REQ-0278.1).
    pub(crate) fn open(ports: &Ports<'a>, run_id: &str) -> Option<Self> {
        let root = project::find(ports.environment, ports.files).ok()?;
        let project = ports
            .files
            .read(&root.join("project.toml"))
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|text| mergus_project::toml_to_json("project.toml", &text).ok());
        let settings = OpsSettings::of_project(&root, project.as_ref());
        if let Some(database) = ports.ops_database {
            // A journal that cannot be loaded now is kept for a later command.
            let _ = recover(database, ports.files, &settings, run_id);
        }
        let (journal, broken) = match Journal::create(ports.files, &settings, run_id, ports.witness)
        {
            Ok(journal) => (Some(journal), None),
            Err(error) => (None, Some(error.to_string())),
        };
        Some(Self {
            files: ports.files,
            database: ports.ops_database,
            clock: ports.clock,
            log: Log::new(ports.files, ports.clock, &settings, run_id),
            settings,
            run_id: run_id.to_owned(),
            journal,
            broken,
            steps: BTreeMap::new(),
        })
    }

    /// Appends `event`, as emitted, to the journal (MG-REQ-1102.2).
    ///
    /// # Errors
    ///
    /// Fails with [`CliError::Internal`] when the event holds a secret value (MG-REQ-0145).
    pub(crate) fn event(&mut self, event: &Value) -> Result<(), CliError> {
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
    fn step(&mut self, event: &Value) -> Result<(), CliError> {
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

    /// Appends one line, or remembers why the journal cannot be written.
    fn append(&mut self, kind: LineKind, data: &Value) -> Result<(), CliError> {
        let Some(journal) = self.journal.as_mut() else {
            return Ok(());
        };
        match journal.append(kind, data) {
            Ok(()) => Ok(()),
            Err(OpsError::SecretLeak(leak)) => Err(CliError::Internal(leak)),
            Err(error) => {
                self.broken.get_or_insert(error.to_string());
                Ok(())
            }
        }
    }

    /// Loads the journal, with `finished` about to be appended to it, and applies retention,
    /// uncommitted (MG-REQ-1102.3); the warning `MG-1101` when that fails (MG-REQ-0277.1).
    pub(crate) fn prepare(&mut self, finished: &Value) -> Result<Prepared, Box<Diagnostic>> {
        let failed = |ops: &Self, cause: String| Box::new(ops.warning(&cause));
        if let Some(cause) = &self.broken {
            return Err(failed(self, cause.clone()));
        }
        let (Some(journal), Some(database)) = (self.journal.as_ref(), self.database) else {
            return Err(failed(
                self,
                "no database can open the ops database".to_owned(),
            ));
        };
        let pending = [(LineKind::Event, finished.clone())];
        let now = self.clock.now();
        prepare(
            database,
            self.files,
            &self.settings,
            journal.path(),
            &pending,
            now,
        )
        .map_err(|error| failed(self, error.to_string()))
    }

    /// Appends the incident of a journal not loaded (MG-REQ-0277.2), naming `cause`.
    pub(crate) fn incident(&mut self, cause: &str) -> Result<(), CliError> {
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

    /// Commits `prepared`, then deletes the journal and the log files of the runs retention
    /// removed; keeps the journal with its incident when the commit fails.
    pub(crate) fn commit(mut self, prepared: Prepared) -> Result<(), CliError> {
        match prepared.commit() {
            Ok(expired) => {
                let path = self.journal.take().map(Journal::close);
                if let Some(path) = path {
                    clean(self.files, &self.settings, &path, &expired);
                }
                Ok(())
            }
            Err(error) => self.incident(&error.to_string()),
        }
    }

    /// The warning `MG-1101`: the journal is kept, and why (MG-REQ-0277.1).
    fn warning(&self, cause: &str) -> Diagnostic {
        let journal = self.settings.journal(&self.run_id);
        let mut diagnostic = Diagnostic::of_code(
            LOAD_FAILED,
            format!("the journal `{}` was kept: {cause}", shown(&journal)),
        );
        diagnostic.warning = true;
        diagnostic
    }
}

/// `path` as a diagnostic shows it.
fn shown(path: &PathBuf) -> String {
    path.display().to_string()
}
