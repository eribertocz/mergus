//! The schedule state `schedule/<environment>.json` of the ops directory (MG-REQ-0749): what
//! a restarted scheduler continues from. Every writer reads, changes and renames it while it
//! holds the lock `schedule/<environment>.state.lock`. Its layout is internal.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_catalog::{parse_rfc3339, rfc3339};
use mergus_ports::{Clock, FileSystem, PortError, Timestamp};
use serde_json::{Map, Value, json};

use super::ScheduleError;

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

/// The retry planned (MG-REQ-0736), which #590 fills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retry {
    /// When it is due.
    pub at: Timestamp,
    /// The retries left.
    pub retries_left: u32,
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
    /// The last decision about each gold table with `fresh` or reached by a trigger
    /// (MG-REQ-0740.1), by model.
    pub decisions: BTreeMap<String, Value>,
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

    /// Reads the state without the lock, for a reader that changes nothing: `schedule
    /// status`. An unreadable file reads as empty, with a warning, and is left as it is.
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

fn time(value: &Value) -> Option<Timestamp> {
    value.as_str().and_then(parse_rfc3339)
}

fn times(value: Option<Timestamp>) -> Value {
    value.map_or(Value::Null, |at| Value::from(rfc3339(at)))
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn texts(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(text).collect())
        .unwrap_or_default()
}

fn number(value: &Value) -> Option<u32> {
    value.as_u64().and_then(|value| u32::try_from(value).ok())
}

impl ScheduleState {
    /// The JSON of the state.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let triggers: Map<String, Value> = self
            .triggers
            .iter()
            .map(|(name, trigger)| {
                let files: Vec<Value> = trigger
                    .files
                    .iter()
                    .map(|file| json!({"path": file.path, "size": file.size, "modified": file.modified}))
                    .collect();
                let entry = json!({
                    "last_fired_at": times(trigger.last_fired_at),
                    "last_checked_at": times(trigger.last_checked_at),
                    "files": files,
                });
                (name.clone(), entry)
            })
            .collect();
        json!({
            "paused": self.paused,
            "paused_reason": self.paused_reason,
            "failed_runs": self.failed_runs,
            "last_tick": times(self.last_tick),
            "run_in_progress": self.run_in_progress.as_ref().map(|run| json!({
                "pid": run.pid,
                "started_at": rfc3339(run.started_at),
                "run_id": run.run_id,
                "reasons": run.reasons,
            })),
            "triggers": triggers,
            "pending": self.pending.as_ref().map(|pending| json!({
                "since": rfc3339(pending.since),
                "reasons": pending.reasons,
                "selections": pending.selections,
            })),
            "retry": self.retry.as_ref().map(|retry| json!({
                "at": rfc3339(retry.at),
                "retries_left": retry.retries_left,
            })),
            "decisions": self.decisions,
        })
    }

    /// The state of `bytes`; `None` when they are not one.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        let object = value.as_object()?;
        let run_in_progress = match object.get("run_in_progress") {
            None | Some(Value::Null) => None,
            Some(run) => Some(InProgress {
                pid: number(run.get("pid")?)?,
                started_at: time(run.get("started_at")?)?,
                run_id: run.get("run_id").and_then(text),
                reasons: run.get("reasons").map(texts).unwrap_or_default(),
            }),
        };
        let mut triggers = BTreeMap::new();
        for (name, trigger) in object.get("triggers")?.as_object()? {
            let files = trigger
                .get("files")
                .and_then(Value::as_array)
                .map(|files| {
                    files
                        .iter()
                        .filter_map(|file| {
                            Some(ListedFile {
                                path: text(file.get("path")?)?,
                                size: file.get("size")?.as_u64()?,
                                modified: text(file.get("modified")?)?,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            triggers.insert(
                name.clone(),
                TriggerState {
                    last_fired_at: trigger.get("last_fired_at").and_then(time),
                    last_checked_at: trigger.get("last_checked_at").and_then(time),
                    files,
                },
            );
        }
        let pending = match object.get("pending") {
            None | Some(Value::Null) => None,
            Some(pending) => Some(Pending {
                since: time(pending.get("since")?)?,
                reasons: pending.get("reasons").map(texts).unwrap_or_default(),
                selections: match pending.get("selections") {
                    None | Some(Value::Null) => None,
                    Some(selections) => Some(texts(selections).into_iter().collect()),
                },
            }),
        };
        let retry = match object.get("retry") {
            None | Some(Value::Null) => None,
            Some(retry) => Some(Retry {
                at: time(retry.get("at")?)?,
                retries_left: number(retry.get("retries_left")?)?,
            }),
        };
        Some(Self {
            paused: object.get("paused")?.as_bool()?,
            paused_reason: object.get("paused_reason").and_then(text),
            failed_runs: number(object.get("failed_runs")?)?,
            last_tick: object.get("last_tick").and_then(time),
            run_in_progress,
            triggers,
            pending,
            retry,
            decisions: object
                .get("decisions")
                .and_then(Value::as_object)
                .map(|decisions| {
                    decisions
                        .iter()
                        .map(|(model, decision)| (model.clone(), decision.clone()))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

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
