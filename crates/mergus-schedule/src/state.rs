//! The schedule state `schedule/<environment>.json` of the ops directory (MG-REQ-0749): what
//! a restarted scheduler continues from. Every writer reads, changes and renames it while it
//! holds the lock `schedule/<environment>.state.lock`. Its layout is internal.

use mergus_contracts::{Text, text};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_load::ListedFile;
use mergus_ops::Changed;
use mergus_ports::Timestamp;

use super::ScheduleError;
use super::decision::TableDecision;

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
    /// Whether it is a `mergus load`, which computes no model (MG-REQ-0733.8).
    pub loads: bool,
    /// Whether what failed in it is a load, as its `run_finished` said, so that its models are
    /// not to blame (MG-REQ-0737.4).
    pub loads_failed: bool,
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
    /// Whether the computing of models is paused: by the brake, or by a person.
    pub paused: bool,
    /// Whether the loads are paused too, which only a person does (MG-REQ-0737.4).
    pub loads_paused: bool,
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
    /// The loads that wait, whose selections are connections and tables (MG-REQ-0733.8).
    pub pending_loads: Option<Pending>,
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

/// Where the state of each schedule is kept: a row of operations (MG-REQ-0536.2).
pub trait StateStore {
    /// The text of the state of `environment`; `None` before it has one.
    ///
    /// # Errors
    ///
    /// Fails when it cannot be read.
    fn read(&self, environment: &str) -> Result<Option<String>, Text>;

    /// Replaces the state of `environment` with what `change` makes of it, called again when
    /// another command changed it meanwhile (MG-REQ-0749.2).
    ///
    /// # Errors
    ///
    /// Fails when it cannot be read or written.
    fn update(
        &self,
        environment: &str,
        change: &mut dyn FnMut(Option<&str>) -> Changed,
    ) -> Result<(), Text>;
}

/// The schedule of one environment: its state, and the lock of its one scheduler.
#[derive(Clone)]
pub struct ScheduleFiles<'a> {
    /// The folder of the lock.
    pub dir: PathBuf,
    /// The environment.
    pub environment: String,
    /// Where its state is kept.
    pub states: &'a dyn StateStore,
}

impl<'a> ScheduleFiles<'a> {
    /// The schedule of `environment`, whose state is in `states`, of the project with the work
    /// folder `work`.
    #[must_use]
    pub fn new(work: &Path, environment: &str, states: &'a dyn StateStore) -> Self {
        Self {
            dir: work.join("schedule"),
            environment: environment.to_owned(),
            states,
        }
    }

    /// `schedule/<environment>.lock`, which the one scheduler holds (MG-REQ-0748.2).
    #[must_use]
    pub fn scheduler_lock(&self) -> PathBuf {
        self.dir.join(format!("{}.lock", self.environment))
    }

    /// Reads the state, changes it with `change` and writes it, in one transaction
    /// (MG-REQ-0749.2). An unreadable state is kept as that of `<environment>.broken` and the
    /// state starts empty; the warning says so (MG-REQ-0749.4).
    ///
    /// # Errors
    ///
    /// Fails with [`ScheduleError::State`] when it cannot be read or written.
    pub fn update<R>(
        &self,
        mut change: impl FnMut(&mut ScheduleState) -> R,
    ) -> Result<(R, Option<Text>), ScheduleError> {
        let mut result = None;
        let mut broken = false;
        let changed = self.states.update(&self.environment, &mut |former| {
            let read = former.map(|text| ScheduleState::parse(text.as_bytes()));
            broken = matches!(read, Some(None));
            let mut state = read.flatten().unwrap_or_default();
            result = Some(change(&mut state));
            Changed {
                state: state.to_json().to_string(),
                broken,
            }
        });
        changed.map_err(ScheduleError::State)?;
        let result = result.ok_or_else(|| ScheduleError::State(text!("schedule-not-changed")))?;
        let environment = &self.environment;
        Ok((
            result,
            broken.then(|| text!("schedule-broken", environment)),
        ))
    }

    /// Reads the state, for `schedule status`: an unreadable one is empty.
    ///
    /// # Errors
    ///
    /// Fails with [`ScheduleError::State`] when it cannot be read.
    pub fn read(&self) -> Result<ScheduleState, ScheduleError> {
        let state = self
            .states
            .read(&self.environment)
            .map_err(ScheduleError::State)?;
        Ok(state
            .and_then(|text| ScheduleState::parse(text.as_bytes()))
            .unwrap_or_default())
    }
}

impl ScheduleState {
    /// Adds `reason`, with its `selection`, `None` for the whole environment, to the one
    /// pending run, created at `now` when there is none (MG-REQ-0735.1).
    pub fn add_pending(&mut self, now: Timestamp, reason: &str, selection: Option<&str>) {
        let selection = selection.map(|selection| vec![selection.to_owned()]);
        join(&mut self.pending, now, reason, selection);
    }

    /// Adds `reason`, with the connections and tables `names` it loads, `None` for every one, to
    /// the loads that wait, created at `now` when there is none (MG-REQ-0733.8).
    pub fn add_loads(&mut self, now: Timestamp, reason: &str, names: Option<&[String]>) {
        join(
            &mut self.pending_loads,
            now,
            reason,
            names.map(<[String]>::to_vec),
        );
    }
}

/// Adds `reason` with `selections`, `None` for all, to what waits in `pending` since `now`.
fn join(
    pending: &mut Option<Pending>,
    now: Timestamp,
    reason: &str,
    selections: Option<Vec<String>>,
) {
    let pending = pending.get_or_insert_with(|| Pending {
        since: now,
        reasons: Vec::new(),
        selections: Some(BTreeSet::new()),
    });
    if !pending.reasons.iter().any(|known| known == reason) {
        pending.reasons.push(reason.to_owned());
    }
    match (selections, pending.selections.as_mut()) {
        (Some(added), Some(selections)) => selections.extend(added),
        (None, _) => pending.selections = None,
        (Some(_), None) => {}
    }
}
