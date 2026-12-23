//! `mergus schedule` (MG-REQ-0748): the one process that starts runs by itself, for one
//! environment. Once a minute it evaluates freshness (MG-REQ-0731, MG-REQ-0732) and the
//! triggers (MG-REQ-0733), and starts at most one run at a time as a child process; triggers
//! that fire while it cannot start one coalesce into one pending run (MG-REQ-0735). Its state
//! survives a restart (MG-REQ-0749); `schedule status`, `pause` and `resume` read and change
//! it (MG-REQ-0750). A run that ends with a transient error is retried (MG-REQ-0736), and
//! repeated failed runs pause the schedule (MG-REQ-0737).

mod checks;
mod child;
mod codec;
mod decision;
mod driver;
mod outcome;
mod sources;
mod state;
mod status;
mod tick;
mod why;

use mergus_catalog::Lease;
use mergus_ports::Timestamp;
use mergus_project::Schedule;

pub use decision::{HeldBy, ScheduledTable, TableDecision};
pub use driver::{ScheduleOutput, Scheduler, SchedulerPorts, Signals};
pub use sources::{AttachSource, Registry, TriggerCheck, check_source, check_source_in};
pub use state::{
    InProgress, ListedFile, Pending, Retry, ScheduleFiles, ScheduleState, TriggerState,
};
pub use status::{StatusFacts, schedule_status};
pub use tick::{Decision, DueCheck, RETRIES, Tick, due_checks, tick};
pub use why::{WhyFacts, WhyRun, why_document};

use crate::{FreshTable, Judged};

/// The code of an environment other than `prod` and `staging` (MG-REQ-0748.1).
pub const NOT_SCHEDULED: &str = "MG-0716";
/// The code of a second scheduler of an environment (MG-REQ-0748.2).
pub const SCHEDULER_RUNNING: &str = "MG-0717";

/// The environments a schedule runs (MG-REQ-1227).
pub const SCHEDULED: [&str; 2] = ["prod", "staging"];

/// Why the scheduler cannot go on.
#[derive(Debug, thiserror::Error)]
pub enum ScheduleError {
    /// Another scheduler of the environment holds its lock (MG-REQ-0748.2).
    #[error("a scheduler of `{environment}` already runs on `{host}` with process id {pid}")]
    Running {
        /// The environment.
        environment: String,
        /// The host the other scheduler wrote, or `unknown`.
        host: String,
        /// Its process id, or `unknown`.
        pid: String,
    },
    /// The state file or its lock cannot be used.
    #[error("the schedule state cannot be used: {0}")]
    State(String),
    /// A run could not be started.
    #[error("the run could not be started: {0}")]
    Start(String),
}

impl ScheduleError {
    /// The `MG-####` code of the error; `None` for a defect or a failure of a port.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Running { .. } => Some(SCHEDULER_RUNNING),
            Self::State(_) | Self::Start(_) => None,
        }
    }
}

/// What a `source` trigger's check found (MG-REQ-0733.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceCheck {
    /// The source has new data; for a files source, the listing of this firing.
    Fired(Vec<ListedFile>),
    /// Nothing new.
    Quiet,
    /// The check failed; it fires nothing and is tried again after `every`.
    Failed(String),
}

/// What the scheduler asks of the project, its ops tables, its sources and its gold.
pub trait ScheduleWorld {
    /// The schedule of `project.toml`, read at every tick.
    ///
    /// # Errors
    ///
    /// Fails with what is wrong when the project cannot be read.
    fn schedule(&self) -> Result<Schedule, String>;

    /// Each gold table with `fresh`, judged at `now` (MG-REQ-0731).
    ///
    /// # Errors
    ///
    /// Fails with what is wrong when the project or the ops tables cannot be read.
    fn freshness(&self, now: Timestamp) -> Result<Vec<(FreshTable, Judged)>, String>;

    /// Opens a `freshness_breach` incident for each table of `breached` and resolves those
    /// of `fresh`, in one transaction of the ops database (MG-REQ-0732.1, MG-REQ-0748.7).
    ///
    /// # Errors
    ///
    /// Fails with what is wrong when the ops database is busy or cannot be written; the
    /// check is tried again at the next tick.
    fn record_breaches(
        &self,
        breached: &[&FreshTable],
        fresh: &[&FreshTable],
    ) -> Result<(), String>;

    /// Opens the `emergency_brake` incident of the environment, with `run_id` the last
    /// scheduled run's when one is known, in one transaction of the ops database
    /// (MG-REQ-0737.2, MG-REQ-0748.7).
    ///
    /// # Errors
    ///
    /// Fails with what is wrong when the ops database is busy or cannot be written; the
    /// brake's incident is tried again at the next tick.
    fn record_brake(&self, run_id: Option<&str>) -> Result<(), String>;

    /// Checks the source `source`, whose previous firing listed `previous`
    /// (MG-REQ-0733.4).
    fn check_source(&self, source: &str, previous: &[ListedFile]) -> SourceCheck;

    /// The lease of the environment, when a reader counts it live (MG-REQ-0734.4).
    fn live_lease(&self, now: Timestamp) -> Option<Lease>;

    /// The gold tables of the project, each with the sources its lineage reads, which the
    /// triggers reach (MG-REQ-0749.1).
    ///
    /// # Errors
    ///
    /// Fails with what is wrong when the project cannot be read.
    fn gold_tables(&self) -> Result<Vec<ScheduledTable>, String>;

    /// Whether the run `run_id` of the project is alive (MG-REQ-0503.3).
    fn run_alive(&self, run_id: &str) -> bool;
}
