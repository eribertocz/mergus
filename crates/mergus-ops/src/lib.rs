//! Journal, ops tables, logs, OpenTelemetry, OpenLineage.
//!
//! Every event of a run is appended first to its journal, `journal/<run_id>.jsonl` in the
//! ops directory ([`Journal`], MG-REQ-1102). The finalizer loads the journal into the ops
//! tables of `ops.duckdb` and applies retention in one transaction ([`prepare`]), and the
//! next command loads any journal a crashed run left ([`recover`]). The ops tables follow the
//! contract `mergus_ops` 1.0.0 ([`tables`], MG-REQ-0275) and only this crate writes them
//! (MG-REQ-0278). Logs carry metadata only ([`Log`], MG-REQ-1103). The monitors of a table
//! read their run history from them ([`monitor_history`], MG-REQ-0817).
//!
//! Each audited action appends one hash-chained entry to the audit log, `audit.jsonl` in the
//! ops directory ([`append_audit`], MG-REQ-1054, MG-REQ-1055), which is never loaded into the
//! ops tables and never expired.

#![forbid(unsafe_code)]

mod audit;
mod error;
mod finalize;
mod history;
mod journal;
mod load;
mod log;
mod retention;
mod settings;
mod store;
pub mod tables;
mod time;

pub use audit::{AuditEntry, append_audit};
pub use error::OpsError;
pub use finalize::{Prepared, Recovery, clean, prepare, recover};
pub use history::{MonitorHistory, monitor_history};
pub use journal::{Journal, LOAD_FAILED, LineKind, load_incident};
pub use load::JournalLines;
pub use log::{Code, Field, Level, Log, Name};
pub use settings::{
    AUDIT_FILE, DEFAULT_DETAIL_DAYS, DEFAULT_SUMMARY_MONTHS, JOURNAL_DIR, LOGS_DIR, OPS_FILE,
    OpsSettings, Retention,
};
pub use store::OpsStore;
pub use time::{day, rfc3339};
