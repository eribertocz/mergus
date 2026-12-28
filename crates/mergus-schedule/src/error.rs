//! Why the scheduler cannot go on, and the environments it runs.

use mergus_contracts::{Text, Told, displayed, text};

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
    Running {
        /// The environment.
        environment: String,
        /// The host the other scheduler wrote, if any.
        host: Option<String>,
        /// Its process id, if any.
        pid: Option<String>,
    },
    /// The state file or its lock cannot be used.
    State(Text),
    /// A run could not be started.
    Start(Text),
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

impl Told for ScheduleError {
    fn text(&self) -> Text {
        match self {
            Self::Running {
                environment,
                host,
                pid,
            } => {
                let or = |found: &Option<String>, unknown| {
                    found
                        .as_ref()
                        .map_or_else(|| Text::new(unknown), Text::verbatim)
                };
                text!(
                    "schedule-running",
                    environment,
                    host = or(host, "schedule-unknown-host"),
                    pid = or(pid, "schedule-unknown-pid")
                )
            }
            Self::State(detail) => text!("schedule-state", detail),
            Self::Start(detail) => text!("schedule-start", detail),
        }
    }
}

displayed!(ScheduleError);
