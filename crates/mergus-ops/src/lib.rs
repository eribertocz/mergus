//! Journal, ops tables, logs, OpenTelemetry, OpenLineage
//!
//! Every event of a run is appended first to its journal, a file of the work folder of the project
//! while the run lasts ([`Journal`], MG-REQ-1102). The finalizer loads the journal into operations
//! and applies retention in one transaction ([`prepare`]), and the next command loads any journal a
//! crashed run left ([`recover`]). Operations is a SQLite file of the project or a schema of its
//! PostgreSQL ([`OpsPlace`], MG-REQ-0536), follows the contract `mergus_operations` 1.0.0
//! ([`tables`]), and only this crate writes it, several commands at once ([`OpsStore`]). It holds no
//! row of a table of the company: the failing rows of a test stay in the work folder. Logs carry
//! metadata only ([`Log`], MG-REQ-1103). The monitors of a table read their run history from
//! operations ([`monitor_history`], MG-REQ-0817). The finalizer writes the run report
//! ([`run_report`], [`write_report`], MG-REQ-1106).
//!
//! `mergus status` reads the health of every table of a manifest from its freshness, its
//! quality and the steps of the runs after it ([`status`], MG-REQ-1121); a table's health at
//! publication combines the first two ([`publication_health`]). `mergus lineage` walks the
//! rows of `lineage` of the runs that published the entries of a manifest, with the version each
//! node came from ([`lineage`], MG-REQ-1122). `mergus audit <table> --at <time>` reads the
//! entry of a table in the manifest the pointer named then, with the quality and the source
//! loads of its run while retention keeps them ([`audit_at`], MG-REQ-1123).
//!
//! At the end of each run, [`alerts::check`] opens and resolves the incidents of its
//! environment, grouped by root cause, and sends each event not yet sent to the webhook of
//! `[alerts]` (MG-REQ-1124, MG-REQ-1125).
//!
//! A command that writes a journal holds its lock until its finalizer ends ([`JournalLock`],
//! MG-REQ-1102.6), and `mergus run status` reads how a run goes from that lock, its report,
//! its journal or its row of `runs` ([`run_state`], MG-REQ-1316).
//!
//! A process that watches a project follows the journals of its runs without a lock, and reads the
//! state of its incidents ([`Follower`], [`Watched`], [`incident_states`], MG-REQ-1432.1).
//!
//! Operations carries its state version in its table `contract`: one of another version is kept
//! beside a new one (MG-REQ-0536.4).
//!
//! Each audited action appends one hash-chained line to the audit log ([`append_audit`],
//! [`audit_log`], MG-REQ-1054, MG-REQ-1055), which never expires. The state of the schedule is a
//! row of operations too ([`read_schedule`], [`update_schedule`], MG-REQ-0749).

#![forbid(unsafe_code)]

pub mod alerts;
mod apart;
mod audit;
mod audit_at;
mod error;
mod failing;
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
mod long_loads;
mod report;
mod retention;
mod run_state;
mod schedule;
mod settings;
mod status;
mod store;
pub mod tables;
mod time;
mod views;
mod why;

pub use audit::{AuditEntry, append_audit, audit_log};
pub use audit_at::{Audited, audit_at};
pub use error::OpsError;
pub use finalize::{Prepared, Recovery, clean, prepare, recover};
pub use follow::{Followed, Follower, Watched, incident_states};
pub use freshness::{FreshnessFacts, RawTable, freshness_facts};
pub use health::{breach_reason, publication_health};
pub use history::{MonitorHistory, monitor_history};
pub use journal::{Journal, LOAD_FAILED, LineKind, load_incident};
pub use lineage::{Direction, LoadedNames, Traced, lineage};
pub use load::JournalLines;
pub use lock::{JournalLock, journal_locked};
pub use log::{Code, Field, Level, Log, Name, log_line};
pub use long_loads::long_loads;
pub use report::{
    CANCELLED, NO_GOLD, NOTHING_TO_PUBLISH, Planned, read_report, run_report, write_report,
};
pub use run_state::{CurrentStep, RunState, run_state};
pub use schedule::{Changed, read_schedule, update_schedule};
pub use settings::{DEFAULT_DETAIL_DAYS, DEFAULT_SUMMARY_MONTHS, OpsPlace, OpsSettings, Retention};
pub use status::{Checked, MissingTable, status};
pub use store::OpsStore;
pub use time::{day, rfc3339};
pub use why::{EarlierRun, NewestRun, RunStep, newest_run};
