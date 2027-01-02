//! Where operations is kept (MG-REQ-0536.1), where the runs under way write (MG-REQ-0540), and
//! how long the detail of operations is kept (MG-REQ-1104.1).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_contracts::Text;
use mergus_contracts::hash::sha256_hex;
use mergus_security::SecretString;
use serde_json::Value;

/// The days of detail kept when `[operations]` sets none (MG-REQ-1104.1).
pub const DEFAULT_DETAIL_DAYS: u32 = 30;

/// The months of daily summary kept when `[operations]` sets none (MG-REQ-1104.1).
pub const DEFAULT_SUMMARY_MONTHS: u32 = 13;

/// How long operations is kept (MG-REQ-1104.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retention {
    /// `detail_days` of `[operations]`.
    pub detail_days: u32,
    /// `summary_months` of `[operations]`.
    pub summary_months: u32,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            detail_days: DEFAULT_DETAIL_DAYS,
            summary_months: DEFAULT_SUMMARY_MONTHS,
        }
    }
}

/// Where the tables of operations are, of the same kind as the catalog of the store
/// (MG-REQ-0532).
#[derive(Clone, Debug)]
pub enum OpsPlace {
    /// A SQLite file of the project.
    Sqlite(PathBuf),
    /// The schema `operations` of a PostgreSQL database.
    Postgres {
        /// The resolved connection.
        connection: Arc<SecretString>,
        /// The reference of its secret, the only name errors give it.
        name: String,
    },
    /// A PostgreSQL database whose connection could not be known: nothing can be read or written.
    Unknown {
        /// The reference of its secret.
        name: String,
        /// Why it could not.
        reason: Text,
    },
}

impl OpsPlace {
    /// The file of operations of the project at `root` when its store is in SQLite.
    #[must_use]
    pub fn in_project(root: &Path) -> Self {
        let folder = root.join("mergus").join("operations");
        Self::Sqlite(folder.join("operations.sqlite"))
    }

    /// The name errors give it: its file, or the reference of its secret.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::Sqlite(file) => file.display().to_string(),
            Self::Postgres { name, .. } | Self::Unknown { name, .. } => name.clone(),
        }
    }

    /// Its file, when it is one.
    #[must_use]
    pub fn file(&self) -> Option<&Path> {
        match self {
            Self::Sqlite(file) => Some(file),
            Self::Postgres { .. } | Self::Unknown { .. } => None,
        }
    }
}

/// The operations of a project, its work folder and its retention.
#[derive(Clone, Debug)]
pub struct OpsSettings {
    /// Where its tables are.
    pub place: OpsPlace,
    /// The work folder of the project, with the journals of the runs under way, the logs and the
    /// failing rows of tests (MG-REQ-0536.2, MG-REQ-0536.3).
    pub work: PathBuf,
    /// The retention of `[operations]`; `None` when it is not valid, so that the finalizer loads
    /// journals but expires nothing (MG-REQ-1104.1).
    pub retention: Option<Retention>,
}

impl OpsSettings {
    /// The operations at `place` of a project that works in `work`, whose `project.toml`,
    /// converted to JSON, is `project`. A retention key takes its default when missing; any other
    /// value than an integer in its range leaves no retention, the configuration error being
    /// reported by the schema of `project.toml` (MG-REQ-1104.1, MG-REQ-0316).
    #[must_use]
    pub fn new(place: OpsPlace, work: PathBuf, project: Option<&Value>) -> Self {
        let operations = project.and_then(|project| project.get("operations"));
        let number = |key: &str, max: u64, default: u32| match operations
            .and_then(|operations| operations.get(key))
        {
            None => Some(default),
            Some(value) => value
                .as_u64()
                .filter(|value| (1..=max).contains(value))
                .and_then(|value| u32::try_from(value).ok()),
        };
        let retention = number("detail_days", 3650, DEFAULT_DETAIL_DAYS)
            .zip(number("summary_months", 120, DEFAULT_SUMMARY_MONTHS))
            .map(|(detail_days, summary_months)| Retention {
                detail_days,
                summary_months,
            });
        Self {
            place,
            work,
            retention,
        }
    }

    /// These settings without retention: for a project whose configuration is not valid.
    #[must_use]
    pub fn without_retention(self) -> Self {
        Self {
            retention: None,
            ..self
        }
    }

    /// The folder of the journals of the runs under way.
    #[must_use]
    pub fn journals(&self) -> PathBuf {
        self.work.join("journal")
    }

    /// The journal of the run `run_id` while it lasts (MG-REQ-1102.1).
    #[must_use]
    pub fn journal(&self, run_id: &str) -> PathBuf {
        self.journals().join(format!("{run_id}.jsonl"))
    }

    /// The lock of the journal of the run `run_id` (MG-REQ-1102.6).
    #[must_use]
    pub fn journal_lock(&self, run_id: &str) -> PathBuf {
        self.journals().join(format!("{run_id}.lock"))
    }

    /// The log file of the run `run_id` (MG-REQ-1103.1).
    #[must_use]
    pub fn log(&self, run_id: &str) -> PathBuf {
        self.work.join("logs").join(format!("{run_id}.jsonl"))
    }

    /// The folder of the failing rows of tests (MG-REQ-0536.3).
    #[must_use]
    pub fn failing_rows(&self) -> PathBuf {
        self.work.join("failing_rows")
    }

    /// The first part of the name of each file with failing rows of `test` of `model` in
    /// `environment`.
    pub(crate) fn failing_rows_of(environment: &str, model: &str, test: &str) -> String {
        let mut key = sha256_hex([environment, model, test].join("\n").as_bytes());
        key.truncate(16);
        key.push('.');
        key
    }
}
