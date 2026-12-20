//! Where the ops directory lies (MG-REQ-0278.1) and how long ops are kept (MG-REQ-1104.1).

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The ops database file (MG-REQ-0278).
pub const OPS_FILE: &str = "ops.duckdb";

/// The directory of the journals, in the ops directory (MG-REQ-1102.1).
pub const JOURNAL_DIR: &str = "journal";

/// The directory of the log files, in the ops directory (MG-REQ-1103.1).
pub const LOGS_DIR: &str = "logs";

/// The audit log, in the ops directory (MG-REQ-1054.1).
pub const AUDIT_FILE: &str = "audit.jsonl";

/// The directory of the run reports, in the ops directory (MG-REQ-1106.1).
pub const REPORTS_DIR: &str = "reports";

/// The directory of the copies of the ops database made before its migrations, in the ops
/// directory (MG-REQ-1547.1).
pub const BACKUP_DIR: &str = "backup";

/// The days of ops detail kept when `[ops]` sets none (MG-REQ-1104.1).
pub const DEFAULT_DETAIL_DAYS: u32 = 30;

/// The months of daily summary kept when `[ops]` sets none (MG-REQ-1104.1).
pub const DEFAULT_SUMMARY_MONTHS: u32 = 13;

/// How long ops are kept (MG-REQ-1104.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retention {
    /// `detail_days` of `[ops]`.
    pub detail_days: u32,
    /// `summary_months` of `[ops]`.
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

/// The ops directory of a project and its retention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpsSettings {
    /// The ops directory: it holds `ops.duckdb`, `journal/`, `logs/` and `reports/`.
    pub dir: PathBuf,
    /// The retention of `[ops]`; `None` when it is not valid, so that the finalizer loads
    /// journals but expires nothing (MG-REQ-1104.1).
    pub retention: Option<Retention>,
}

impl OpsSettings {
    /// The settings of the project at `root`, whose `project.toml`, converted to JSON, is
    /// `project`. The ops directory is the `location` of `[ops]`, relative to `root`, when
    /// its `profile` is `local` or `shared`, and `.mergus/ops/` under `root` otherwise
    /// (MG-REQ-0278.1). A retention key takes its default when missing; any other value
    /// than an integer in its range leaves no retention, the configuration error being
    /// reported by the schema of `project.toml` (MG-REQ-1104.1, MG-REQ-0316).
    #[must_use]
    pub fn of_project(root: &Path, project: Option<&Value>) -> Self {
        let ops = project.and_then(|project| project.get("ops"));
        let text = |key: &str| ops.and_then(|ops| ops.get(key)).and_then(Value::as_str);
        let dir = match (text("profile"), text("location")) {
            (Some("local" | "shared"), Some(location)) => root.join(location),
            _ => root.join(".mergus").join("ops"),
        };
        let number = |key: &str, max: u64, default: u32| match ops.and_then(|ops| ops.get(key)) {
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
        Self { dir, retention }
    }

    /// These settings without retention: for a project whose configuration is not valid.
    #[must_use]
    pub fn without_retention(self) -> Self {
        Self {
            retention: None,
            ..self
        }
    }
    /// The path of `ops.duckdb`.
    #[must_use]
    pub fn database(&self) -> PathBuf {
        self.dir.join(OPS_FILE)
    }

    /// The copy of `ops.duckdb` made before migrating it from the `mergus_ops` version
    /// `from` (MG-REQ-1547.1): `backup/ops-<from>.duckdb` in the ops directory.
    #[must_use]
    pub fn database_backup(&self, from: &str) -> PathBuf {
        self.dir.join(BACKUP_DIR).join(format!("ops-{from}.duckdb"))
    }

    /// The path of the audit log (MG-REQ-1054.1).
    #[must_use]
    pub fn audit(&self) -> PathBuf {
        self.dir.join(AUDIT_FILE)
    }

    /// The directory of the journals.
    #[must_use]
    pub fn journals(&self) -> PathBuf {
        self.dir.join(JOURNAL_DIR)
    }

    /// The journal of the run `run_id` (MG-REQ-1102.1).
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
        self.dir.join(LOGS_DIR).join(format!("{run_id}.jsonl"))
    }

    /// The directory of the run reports.
    #[must_use]
    pub fn reports(&self) -> PathBuf {
        self.dir.join(REPORTS_DIR)
    }

    /// The report of the run `run_id` (MG-REQ-1106.1).
    #[must_use]
    pub fn report(&self, run_id: &str) -> PathBuf {
        self.reports().join(format!("{run_id}.json"))
    }
}
