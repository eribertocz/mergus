//! Why the scheduler cannot go on, and the environments it runs.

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
