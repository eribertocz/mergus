//! Journal, ops tables, logs, OpenTelemetry, OpenLineage.
//!
//! Every event of a run is appended first to its journal, `journal/<run_id>.jsonl` in the
//! ops directory ([`Journal`], MG-REQ-1102). The finalizer loads the journal into the ops
//! tables of `ops.duckdb` and applies retention in one transaction ([`prepare`]), and the
//! next command loads any journal a crashed run left ([`recover`]). The ops tables follow the
//! contract `mergus_ops` 1.1.0 ([`tables`], MG-REQ-0275) and only this crate writes them
//! (MG-REQ-0278). Logs carry metadata only ([`Log`], MG-REQ-1103). The monitors of a table
//! read their run history from them ([`monitor_history`], MG-REQ-0817). The finalizer writes
//! the run report ([`run_report`], [`write_report`], MG-REQ-1106).
//!
//! `mergus status` reads the health of every table of a manifest from its freshness, its
//! quality and the steps of the runs after it ([`status`], MG-REQ-1121); a table's health at
//! publication combines the first two ([`publication_health`]). `mergus lineage` walks the
//! `ops.lineage` rows of the runs that published the entries of a manifest, with the version each
//! node came from ([`lineage`], MG-REQ-1122). `mergus audit <table> --at <time>` reads the
//! entry of a table in the manifest the pointer named then, with the quality and the source
//! loads of its run while retention keeps them ([`audit_at`], MG-REQ-1123).
//!
//! At the end of each run, [`alerts::check`] opens and resolves the incidents of its
//! environment in `ops.incidents` and `ops.alerts`, grouped by root cause, and sends each
//! event not yet sent to the webhook of `[alerts]` (MG-REQ-1124, MG-REQ-1125).
//!
//! A command that writes a journal holds its lock until its finalizer ends ([`JournalLock`],
//! MG-REQ-1102.6), and `mergus run status` reads how a run goes from that lock, its report,
//! its journal or its `ops.runs` row ([`run_state`], MG-REQ-1316).
//!
//! A process that watches a project follows the journals of its runs without a lock, and reads the
//! state of its incidents ([`Follower`], [`incident_states`], MG-REQ-1432.1). A command that finds
//! the ops database held for a moment waits for it ([`Waiting`]).
//!
//! The ops database carries its `mergus_ops` version in `ops.contract`: opening one of an
//! older version copies it, then applies the missing [`migrations`] in order in one
//! transaction, and one of a newer version is refused untouched (MG-REQ-1547);
//! [`ops_version`] reads the version without writing.
//!
//! Each audited action appends one hash-chained entry to the audit log, `audit.jsonl` in the
//! ops directory ([`append_audit`], MG-REQ-1054, MG-REQ-1055), which is never loaded into the
//! ops tables and never expired.

#![forbid(unsafe_code)]

pub mod alerts;
mod audit;
mod audit_at;
mod error;
mod finalize;
mod follow;
mod freshness;
mod health;
mod history;
mod journal;
mod lineage;
mod load;
mod lock;
mod log;
pub mod migrations;
mod report;
mod retention;
mod run_state;
mod settings;
mod status;
mod store;
pub mod tables;
mod time;
mod waiting;
mod why;

pub use audit::{AuditEntry, append_audit};
pub use audit_at::{Audited, audit_at};
pub use error::OpsError;
pub use finalize::{Prepared, Recovery, clean, prepare, recover};
pub use follow::{Followed, Follower, incident_states};
pub use freshness::{FreshnessFacts, RawTable, freshness_facts};
pub use health::{breach_reason, publication_health};
pub use history::{MonitorHistory, monitor_history};
pub use journal::{Journal, LOAD_FAILED, LineKind, load_incident};
pub use lineage::{Direction, Traced, lineage};
pub use load::JournalLines;
pub use lock::{JournalLock, journal_locked};
pub use log::{Code, Field, Level, Log, Name, log_line};
pub use report::{CANCELLED, NO_GOLD, NOTHING_TO_PUBLISH, Planned, run_report, write_report};
pub use run_state::{CurrentStep, RunState, run_state};
pub use settings::{
    AUDIT_FILE, BACKUP_DIR, DEFAULT_DETAIL_DAYS, DEFAULT_SUMMARY_MONTHS, JOURNAL_DIR, LOGS_DIR,
    OPS_FILE, OpsSettings, REPORTS_DIR, Retention,
};
pub use status::{Checked, status};
pub use store::{OpsStore, ops_version};
pub use time::{day, rfc3339};
pub use waiting::Waiting;
pub use why::{EarlierRun, NewestRun, RunStep, newest_run};
