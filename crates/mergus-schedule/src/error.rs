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
    Running {
        /// The environment.
        environment: String,
        /// The host the other scheduler wrote, or `unknown`.
        host: String,
        /// Its process id, or `unknown`.
        pid: String,
    },
    /// The state file or its lock cannot be used.
    State(String),
    /// A run could not be started.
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

impl ScheduleError {
    /// What happened, for a person.
    #[must_use]
    pub fn text(&self) -> mergus_contracts::Text {
        use mergus_contracts::Text;
        match self {
            Self::Running {
                environment,
                host,
                pid,
            } => Text::new("schedule-running")
                .with("environment", environment)
                .with("host", host)
                .with("pid", pid),
            Self::State(detail) => Text::new("schedule-state").with("detail", detail),
            Self::Start(detail) => Text::new("schedule-start").with("detail", detail),
        }
    }
}

/// English, for logs and records (MG-REQ-1320.2).
impl std::fmt::Display for ScheduleError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.text().render(mergus_contracts::Language::English))
    }
}
