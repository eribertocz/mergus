//! Where the ops directory lies (MG-REQ-0278.1) and how long ops are kept (MG-REQ-1104.1).

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The ops database file (MG-REQ-0278).
pub const OPS_FILE: &str = "ops.duckdb";

/// The directory of the journals, in the ops directory (MG-REQ-1102.1).
pub const JOURNAL_DIR: &str = "journal";

/// The directory of the log files, in the ops directory (MG-REQ-1103.1).
pub const LOGS_DIR: &str = "logs";

/// The days of ops detail kept when `[ops]` sets none (MG-REQ-1104.1).
pub const DEFAULT_DETAIL_DAYS: u32 = 30;

/// The months of daily summary kept when `[ops]` sets none (MG-REQ-1104.1).
pub const DEFAULT_SUMMARY_MONTHS: u32 = 13;

/// The ops directory of a project and its retention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpsSettings {
    /// The ops directory: it holds `ops.duckdb`, `journal/` and `logs/`.
    pub dir: PathBuf,
    /// `detail_days` of `[ops]`.
    pub detail_days: u32,
    /// `summary_months` of `[ops]`.
    pub summary_months: u32,
}

impl OpsSettings {
    /// The settings of the project at `root`, whose `project.toml`, converted to JSON, is
    /// `project`. The ops directory is the `location` of `[ops]`, relative to `root`, when
    /// its `profile` is `local` or `shared`, and `.mergus/ops/` under `root` otherwise
    /// (MG-REQ-0278.1). A retention key that is missing or out of its range takes its
    /// default: its schema reports it as a configuration error (MG-REQ-1104.1).
    #[must_use]
    pub fn of_project(root: &Path, project: Option<&Value>) -> Self {
        let ops = project.and_then(|project| project.get("ops"));
        let text = |key: &str| ops.and_then(|ops| ops.get(key)).and_then(Value::as_str);
        let dir = match (text("profile"), text("location")) {
            (Some("local" | "shared"), Some(location)) => root.join(location),
            _ => root.join(".mergus").join("ops"),
        };
        let number = |key: &str, max: u64, default: u32| {
            ops.and_then(|ops| ops.get(key))
                .and_then(Value::as_u64)
                .filter(|value| (1..=max).contains(value))
                .and_then(|value| u32::try_from(value).ok())
                .unwrap_or(default)
        };
        Self {
            dir,
            detail_days: number("detail_days", 3650, DEFAULT_DETAIL_DAYS),
            summary_months: number("summary_months", 120, DEFAULT_SUMMARY_MONTHS),
        }
    }

    /// The path of `ops.duckdb`.
    #[must_use]
    pub fn database(&self) -> PathBuf {
        self.dir.join(OPS_FILE)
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

    /// The log file of the run `run_id` (MG-REQ-1103.1).
    #[must_use]
    pub fn log(&self, run_id: &str) -> PathBuf {
        self.dir.join(LOGS_DIR).join(format!("{run_id}.jsonl"))
    }
}
