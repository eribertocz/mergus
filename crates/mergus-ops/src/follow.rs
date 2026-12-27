//! What the runs of a project write while they run, read by a process that watches them
//! (MG-REQ-1432.1): the events of their journals, and the state of the incidents.

use std::collections::{BTreeMap, VecDeque};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use arrow::array::{Array, StringArray};
use mergus_ports::{Database, DatabaseLocation, FileSystem, PortError, SeekRead, sql};
use serde_json::Value;

use crate::error::OpsError;
use crate::journal::LineKind;
use crate::run_state::table_of;
use crate::settings::OpsSettings;
use crate::tables::INCIDENTS;

/// How many ended runs are remembered, to know the audit entry of each when it comes.
const ENDED: usize = 1_000;

/// What the runs wrote since the last look.
#[derive(Debug, Default, PartialEq)]
pub struct Followed {
    /// The events of `mergus_events`, those of one run in its order.
    pub events: Vec<Value>,
    /// Whether a run started and ended between two looks, so its events were never seen.
    pub missed: bool,
}

/// Follows the journals of an ops directory without taking a lock: a run never knows that it is
/// followed (MG-REQ-1430.3).
pub struct Follower<'a> {
    files: &'a dyn FileSystem,
    settings: OpsSettings,
    /// The journals, each open since it was first seen: its last lines are read even after its
    /// finalizer deleted it (MG-REQ-1102.6).
    journals: BTreeMap<PathBuf, Tail>,
    /// The audit log, once it exists: every run that has a journal ends with an entry there.
    audit: Option<Tail>,
    /// The runs whose journals are gone, the last ones only.
    ended: VecDeque<String>,
}

/// A file read as it grows.
struct Tail {
    reader: Box<dyn SeekRead>,
    /// The start of a line whose end is not written yet.
    rest: Vec<u8>,
}

impl Tail {
    /// The file at `path`, from its start, or from its end when `skip` is true; `None` when it
    /// is not there or cannot be read.
    fn open(files: &dyn FileSystem, path: &Path, skip: bool) -> Option<Self> {
        let mut reader = files.open(path).ok()?;
        if skip {
            reader.seek(SeekFrom::End(0)).ok()?;
        }
        Some(Self {
            reader,
            rest: Vec::new(),
        })
    }

    /// The whole lines written since the last call that are JSON. What follows the middle of a
    /// line, where a file skipped to its end may start, is not.
    fn lines(&mut self) -> Vec<Value> {
        // What was read before a failure is kept, and the rest is read the next time.
        let _ = self.reader.read_to_end(&mut self.rest);
        let read = std::mem::take(&mut self.rest);
        let mut lines: Vec<&[u8]> = read.split(|byte| *byte == b'\n').collect();
        // After the last line feed, a line is not whole yet, or there is none.
        self.rest = lines.pop().unwrap_or_default().to_vec();
        let whole = lines.into_iter();
        whole
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect()
    }
}

impl<'a> Follower<'a> {
    /// Follows the runs of the ops directory of `settings` from now on: what they wrote before
    /// is not told.
    #[must_use]
    pub fn new(files: &'a dyn FileSystem, settings: OpsSettings) -> Self {
        let mut follower = Self {
            files,
            journals: BTreeMap::new(),
            audit: Tail::open(files, &settings.audit(), true),
            ended: VecDeque::new(),
            settings,
        };
        for path in follower.listed() {
            if let Some(tail) = Tail::open(files, &path, true) {
                follower.journals.insert(path, tail);
            }
        }
        follower
    }

    /// What the runs wrote since the last look.
    pub fn look(&mut self) -> Followed {
        // The entry of a run comes before the end of its journal: a run in this list has its
        // journal in the next one, unless it ended in between.
        let audited = self.audited();
        let listed = self.listed();
        for path in &listed {
            if !self.journals.contains_key(path)
                && let Some(tail) = Tail::open(self.files, path, false)
            {
                self.journals.insert(path.clone(), tail);
            }
        }
        let mut events = Vec::new();
        for tail in self.journals.values_mut() {
            events.extend(tail.lines().into_iter().filter_map(event));
        }
        let missed = audited.iter().any(|run_id| !self.known(run_id));
        // A journal that is gone was whole before it went.
        let gone: Vec<PathBuf> = self
            .journals
            .keys()
            .filter(|path| listed.binary_search(path).is_err())
            .cloned()
            .collect();
        for path in gone {
            self.journals.remove(&path);
            self.ended.extend(run_of(&path));
        }
        let excess = self.ended.len().saturating_sub(ENDED);
        self.ended.drain(..excess);
        Followed { events, missed }
    }

    /// The runs the audit log got an entry of since the last look.
    fn audited(&mut self) -> Vec<String> {
        if self.audit.is_none() {
            self.audit = Tail::open(self.files, &self.settings.audit(), false);
        }
        let entries = self.audit.as_mut().map(Tail::lines).unwrap_or_default();
        let runs = entries.iter().filter_map(|entry| entry["run_id"].as_str());
        runs.map(str::to_owned).collect()
    }

    /// Whether the journal of `run_id` is followed or was.
    fn known(&self, run_id: &str) -> bool {
        self.journals.contains_key(&self.settings.journal(run_id))
            || self.ended.iter().any(|ended| ended == run_id)
    }

    /// The journals there are, sorted; none before the first run.
    fn listed(&self) -> Vec<PathBuf> {
        let listed = self.files.list_dir(&self.settings.journals());
        let mut journals = listed.unwrap_or_default();
        journals.retain(|path| path.extension().is_some_and(|ext| ext == "jsonl"));
        journals.sort();
        journals
    }
}

/// The run of the journal at `path`.
fn run_of(path: &Path) -> Option<String> {
    Some(path.file_stem()?.to_str()?.to_owned())
}

/// The event a line of a journal holds, if it does.
fn event(mut line: Value) -> Option<Value> {
    (line["kind"] == LineKind::Event.name()).then(|| line["data"].take())
}

/// The state of each incident of the ops database of `settings`, by its identifier, read
/// without writing: none before there is a database.
///
/// # Errors
///
/// Fails with [`OpsError::Database`] when it cannot be read, such as when another process holds
/// it.
pub fn incident_states(
    database: &dyn Database,
    settings: &OpsSettings,
) -> Result<BTreeMap<String, String>, OpsError> {
    let location = settings.database();
    let path = location.display().to_string();
    let failed = |source| OpsError::Database {
        path: path.clone(),
        source,
    };
    let mut connection = match database.connect(&DatabaseLocation::ReadOnly(location)) {
        Ok(connection) => connection,
        Err(PortError::NotFound(_)) => return Ok(BTreeMap::new()),
        Err(source) => return Err(failed(source)),
    };
    let incidents = table_of(connection.as_mut(), &INCIDENTS).map_err(failed)?;
    let sql = sql!("SELECT incident_id, state FROM {incidents}", incidents);
    let batches = connection.query_arrow(&sql, &[]).map_err(failed)?;
    let mut states = BTreeMap::new();
    for batch in &batches {
        let text = |index: usize| {
            let column = batch.columns().get(index)?;
            column.as_any().downcast_ref::<StringArray>()
        };
        if let (Some(ids), Some(found)) = (text(0), text(1)) {
            let rows = (0..batch.num_rows()).filter(|row| ids.is_valid(*row));
            states.extend(rows.map(|row| (ids.value(row).to_owned(), found.value(row).to_owned())));
        }
    }
    Ok(states)
}
