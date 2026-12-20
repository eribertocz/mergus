//! The schedule state `schedule/<environment>.json` of the ops directory (MG-REQ-0749): what
//! a restarted scheduler continues from. Every writer reads, changes and renames it while it
//! holds the lock `schedule/<environment>.state.lock`. Its layout is internal.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_ports::{Clock, FileSystem, PortError, Timestamp};

use super::ScheduleError;
use super::decision::TableDecision;

/// How many times a writer tries the state lock before it gives up.
const LOCK_ATTEMPTS: u32 = 500;
/// How long it waits between two tries.
const LOCK_PAUSE: Duration = Duration::from_millis(10);

/// The run the scheduler started and has not seen end (MG-REQ-0748.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InProgress {
    /// The child's process id.
    pub pid: u32,
    /// When it started.
    pub started_at: Timestamp,
    /// The `run_id` of its `run_started` event, once seen.
    pub run_id: Option<String>,
    /// Why it started.
    pub reasons: Vec<String>,
    /// Its selection, empty for the whole environment.
    pub selection: Vec<String>,
    /// The retries that follow it, its `--retries-left` (MG-REQ-0736.2).
    pub retries_left: u32,
}

/// One file of the listing of a files source (MG-REQ-0733.4).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ListedFile {
    /// Its path.
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
    /// Its modification time.
    pub modified: String,
}

/// What the scheduler remembers of one trigger.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TriggerState {
    /// When it last fired.
    pub last_fired_at: Option<Timestamp>,
    /// When a `source` trigger was last checked.
    pub last_checked_at: Option<Timestamp>,
    /// For a files source, the files of its last firing listing.
    pub files: Vec<ListedFile>,
}

/// The one pending run (MG-REQ-0735.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// When the first reason was added.
    pub since: Timestamp,
    /// Its reasons, in the order they came.
    pub reasons: Vec<String>,
    /// The union of its selections; `None` when one of its reasons had none.
    pub selections: Option<BTreeSet<String>>,
}

/// The retry planned (MG-REQ-0736.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retry {
    /// When it is due.
    pub at: Timestamp,
    /// The retries left after it: its `--retries-left`.
    pub retries_left: u32,
    /// The reasons of the run it retries.
    pub reasons: Vec<String>,
    /// The selection of the run it retries, empty for the whole environment.
    pub selection: Vec<String>,
}

/// The schedule state (MG-REQ-0749.1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScheduleState {
    /// Whether the schedule is paused.
    pub paused: bool,
    /// Why.
    pub paused_reason: Option<String>,
    /// The count of consecutive failed runs.
    pub failed_runs: u32,
    /// The time of the last tick.
    pub last_tick: Option<Timestamp>,
    /// The run in progress.
    pub run_in_progress: Option<InProgress>,
    /// Each trigger, by name.
    pub triggers: BTreeMap<String, TriggerState>,
    /// The pending run.
    pub pending: Option<Pending>,
    /// The retry planned.
    pub retry: Option<Retry>,
    /// The `run_id` of the last scheduled run whose `run_started` was seen, which the brake's
    /// incident carries (MG-REQ-0737.2).
    pub last_run_id: Option<String>,
    /// Whether the brake paused the schedule and its incident is not recorded yet; it is
    /// tried again at the next tick (MG-REQ-0748.7).
    pub brake_unrecorded: bool,
    /// The last decision about each gold table with `fresh` or reached by a trigger
    /// (MG-REQ-0740.1), by model.
    pub decisions: BTreeMap<String, TableDecision>,
}

/// The files of the schedule of one environment in the ops directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleFiles {
    /// `schedule/` of the ops directory.
    pub dir: PathBuf,
    /// The environment.
    pub environment: String,
}

impl ScheduleFiles {
    /// The files of `environment` under the ops directory `ops_dir`.
    #[must_use]
    pub fn new(ops_dir: &Path, environment: &str) -> Self {
        Self {
            dir: ops_dir.join("schedule"),
            environment: environment.to_owned(),
        }
    }

    /// `schedule/<environment>.json`.
    #[must_use]
    pub fn state(&self) -> PathBuf {
        self.dir.join(format!("{}.json", self.environment))
    }

    /// `schedule/<environment>.state.lock`.
    #[must_use]
    pub fn state_lock(&self) -> PathBuf {
        self.dir.join(format!("{}.state.lock", self.environment))
    }

    /// `schedule/<environment>.lock`, which the one scheduler holds (MG-REQ-0748.2).
    #[must_use]
    pub fn scheduler_lock(&self) -> PathBuf {
        self.dir.join(format!("{}.lock", self.environment))
    }

    /// Reads the state, changes it with `change` and writes it, under the state lock
    /// (MG-REQ-0749.2). An unreadable file is renamed with the suffix `.broken` and the state
    /// starts empty; the warning says so (MG-REQ-0749.4).
    ///
    /// # Errors
    ///
    /// Fails with [`ScheduleError::State`] when the lock stays held or a file cannot be read
    /// or written.
    pub fn update<R>(
        &self,
        files: &dyn FileSystem,
        clock: &dyn Clock,
        change: impl FnOnce(&mut ScheduleState) -> R,
    ) -> Result<(R, Option<String>), ScheduleError> {
        let failed = |error: PortError| ScheduleError::State(error.to_string());
        files.create_dir_all(&self.dir).map_err(failed)?;
        let lock = self.state_lock();
        let mut held = None;
        for attempt in 0..LOCK_ATTEMPTS {
            held = files.lock(&lock).map_err(failed)?;
            if held.is_some() || attempt + 1 == LOCK_ATTEMPTS {
                break;
            }
            clock.sleep(LOCK_PAUSE);
        }
        let Some(_held) = held else {
            return Err(ScheduleError::State(format!(
                "`{}` stays locked by another writer",
                lock.display()
            )));
        };
        let (mut state, warning) = self.read_unlocked(files)?;
        let result = change(&mut state);
        let temporary = self.dir.join(format!(".{}.json.tmp", self.environment));
        files
            .write(&temporary, state.to_json().to_string().as_bytes())
            .map_err(failed)?;
        files.rename(&temporary, &self.state()).map_err(failed)?;
        Ok((result, warning))
    }

    /// Reads the state without the lock, for `schedule status`: an unreadable file is empty.
    ///
    /// # Errors
    ///
    /// Fails with [`ScheduleError::State`] when the file cannot be read.
    pub fn read(&self, files: &dyn FileSystem) -> Result<ScheduleState, ScheduleError> {
        match files.read(&self.state()) {
            Ok(bytes) => Ok(ScheduleState::parse(&bytes).unwrap_or_default()),
            Err(PortError::NotFound(_)) => Ok(ScheduleState::default()),
            Err(error) => Err(ScheduleError::State(error.to_string())),
        }
    }

    fn read_unlocked(
        &self,
        files: &dyn FileSystem,
    ) -> Result<(ScheduleState, Option<String>), ScheduleError> {
        let path = self.state();
        let bytes = match files.read(&path) {
            Ok(bytes) => bytes,
            Err(PortError::NotFound(_)) => return Ok((ScheduleState::default(), None)),
            Err(error) => return Err(ScheduleError::State(error.to_string())),
        };
        if let Some(state) = ScheduleState::parse(&bytes) {
            return Ok((state, None));
        }
        let broken = self.dir.join(format!("{}.json.broken", self.environment));
        files
            .rename(&path, &broken)
            .map_err(|error| ScheduleError::State(error.to_string()))?;
        Ok((
            ScheduleState::default(),
            Some(format!(
                "the schedule state `{}` could not be read; it was renamed `{}` and the \
                 schedule starts from an empty state",
                path.display(),
                broken.display()
            )),
        ))
    }
}

impl ScheduleState {
    /// Adds `reason`, with its `selection`, `None` for the whole environment, to the one
    /// pending run, created at `now` when there is none (MG-REQ-0735.1).
    pub fn add_pending(&mut self, now: Timestamp, reason: &str, selection: Option<&str>) {
        let pending = self.pending.get_or_insert_with(|| Pending {
            since: now,
            reasons: Vec::new(),
            selections: Some(BTreeSet::new()),
        });
        if !pending.reasons.iter().any(|known| known == reason) {
            pending.reasons.push(reason.to_owned());
        }
        match (selection, pending.selections.as_mut()) {
            (Some(selection), Some(selections)) => {
                selections.insert(selection.to_owned());
            }
            (None, _) => pending.selections = None,
            (Some(_), None) => {}
        }
    }
}
