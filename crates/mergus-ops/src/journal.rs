//! The journal of a run: one JSON Lines file, appended and flushed line by line, and flushed
//! to the disk at the boundaries of the run's stages (MG-REQ-1102.1, MG-REQ-1102.2).

use mergus_contracts::{Told, text};
use std::io::Write;
use std::path::{Path, PathBuf};

use mergus_ports::{FileSystem, Message};
use mergus_security::Witness;
use serde_json::{Map, Value, json};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::tables::{self, Table};

/// What one journal line holds (MG-REQ-1102.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineKind {
    /// A `mergus_events` document, exactly as emitted.
    Event,
    /// A row of `steps`.
    Step,
    /// A row of `quality`.
    Quality,
    /// A row of `profiles`.
    Profile,
    /// A row of the sample of a failed test (MG-REQ-0815).
    FailingRow,
    /// A row of `loads`.
    Load,
    /// A row of `incidents`.
    Incident,
    /// A row of `lineage`.
    Lineage,
}

impl LineKind {
    /// Every kind.
    pub const ALL: [Self; 8] = [
        Self::Event,
        Self::Step,
        Self::Quality,
        Self::Profile,
        Self::FailingRow,
        Self::Load,
        Self::Incident,
        Self::Lineage,
    ];

    /// The `kind` of the line.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::Step => "step",
            Self::Quality => "quality",
            Self::Profile => "profile",
            Self::FailingRow => "failing_row",
            Self::Load => "load",
            Self::Incident => "incident",
            Self::Lineage => "lineage",
        }
    }

    /// The kind named `name`, or `None`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The table a line of this kind is a row of; `None` for an event, and for a row of a table of
    /// the company, which operations never holds (MG-REQ-0536.3).
    #[must_use]
    pub fn table(self) -> Option<&'static Table> {
        let name = match self {
            Self::Event | Self::FailingRow => return None,
            Self::Step => "steps",
            Self::Quality => "quality",
            Self::Profile => "profiles",
            Self::Load => "loads",
            Self::Incident => "incidents",
            Self::Lineage => "lineage",
        };
        tables::table(name)
    }
}

/// The line of a journal that holds `data` of `kind` (MG-REQ-1102.2).
pub(crate) fn line_text(kind: LineKind, data: &Value) -> String {
    json!({"kind": kind.name(), "data": data}).to_string()
}

/// The journal of one run, open for appending.
pub struct Journal<'a> {
    path: PathBuf,
    files: &'a dyn FileSystem,
    writer: Box<dyn Write + Send>,
    witness: Option<&'a Witness>,
}

/// The events that end a stage of a run, after which the journal is flushed to the disk, so
/// that a crash of the system loses no finished stage.
const STAGE_BOUNDARIES: [&str; 5] = [
    "run_started",
    "plan_ready",
    "step_finished",
    "published",
    "run_finished",
];

impl<'a> Journal<'a> {
    /// Creates the journal of the run `run_id` in the work folder of `settings`, and the
    /// directory when it is missing. Every line is checked by `witness` (MG-REQ-0145).
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::File`] when the directory or the file cannot be created.
    pub fn create(
        files: &'a dyn FileSystem,
        settings: &OpsSettings,
        run_id: &str,
        witness: Option<&'a Witness>,
    ) -> Result<Self, OpsError> {
        let path = settings.journal(run_id);
        let failed = |source| OpsError::File {
            path: path.display().to_string(),
            source,
        };
        files.create_dir_all(&settings.journals()).map_err(failed)?;
        let writer = files.create(&path).map_err(failed)?;
        Ok(Self {
            path,
            files,
            writer,
            witness,
        })
    }

    /// The path of the journal file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends the line `{"kind": <kind>, "data": <data>}` and flushes it, before the caller
    /// does anything else with it (MG-REQ-1102.2). After an event that ends a stage
    /// (`run_started`, `plan_ready`, `step_finished`, `published` or `run_finished`) it also
    /// flushes the file to the disk.
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::SecretLeak`] when the line holds a secret value the process
    /// read, and nothing is written; with [`OpsError::File`] when it cannot be written.
    pub fn append(&mut self, kind: LineKind, data: &Value) -> Result<(), OpsError> {
        let line = line_text(kind, data);
        if let Some(witness) = self.witness {
            let output = text!("ops-the-journal", path = self.path.display());
            witness
                .check(&output, line.as_bytes())
                .map_err(|leak| OpsError::SecretLeak(leak.text()))?;
        }
        let failed = |source| OpsError::File {
            path: self.path.display().to_string(),
            source,
        };
        self.writer
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| self.writer.flush())
            .map_err(|error| failed(mergus_ports::PortError::Failed(Message::said(error))))?;
        let boundary = kind == LineKind::Event
            && data
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|event| STAGE_BOUNDARIES.contains(&event));
        if boundary {
            self.files.sync_file(&self.path).map_err(failed)?;
        }
        Ok(())
    }

    /// Closes the journal and returns its path.
    #[must_use]
    pub fn close(self) -> PathBuf {
        self.path
    }
}

/// The row of `incidents` of a journal that could not be loaded (MG-REQ-0277.2): code
/// `MG-1101`, `cause`, the tables not written and state `open`, opened at `opened_at`
/// (RFC 3339).
#[must_use]
pub fn load_incident(run_id: &str, cause: &str, affected: &[String], opened_at: &str) -> Value {
    let mut row = Map::new();
    row.insert(
        "incident_id".to_owned(),
        json!(format!("{run_id}:{LOAD_FAILED}")),
    );
    row.insert("run_id".to_owned(), json!(run_id));
    row.insert("code".to_owned(), json!(LOAD_FAILED));
    row.insert("cause".to_owned(), json!(cause));
    row.insert("affected_tables".to_owned(), json!(affected));
    row.insert("owner".to_owned(), Value::Null);
    row.insert("state".to_owned(), json!("open"));
    row.insert("opened_at".to_owned(), json!(opened_at));
    row.insert("resolved_at".to_owned(), Value::Null);
    Value::Object(row)
}

/// The code of a journal the finalizer could not load into operations (MG-REQ-0277).
pub const LOAD_FAILED: &str = "MG-1101";
