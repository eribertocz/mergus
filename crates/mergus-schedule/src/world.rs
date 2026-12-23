//! What the scheduler asks of its environment (MG-REQ-0748).

use mergus_catalog::Lease;
use mergus_load::{ListedFile, SourceCheck};
use mergus_ports::Timestamp;
use mergus_project::Schedule;
use mergus_publish::{FreshTable, Judged};

use super::decision::ScheduledTable;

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
