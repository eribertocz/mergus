//! What the runs of a project write while they run, read by a process that watches them
//! (MG-REQ-1432.1): the events of their journals, and the state of the incidents.

use std::collections::{BTreeMap, VecDeque};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use arrow::array::{Array, StringArray};
use mergus_ports::{Database, Entry, FileSystem, SeekRead, sql};
use serde_json::Value;

use crate::audit::runs_after;
use crate::error::OpsError;
use crate::journal::LineKind;
use crate::settings::OpsSettings;
use crate::store::OpsStore;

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

/// Follows the journals of the runs under way of a project without taking a lock: a run never knows that it is
/// followed (MG-REQ-1430.3).
pub struct Follower<'a> {
    files: &'a dyn FileSystem,
    settings: OpsSettings,
    /// The journals, each open since it was first seen: its last lines are read even after its
    /// finalizer deleted it (MG-REQ-1102.6).
    journals: BTreeMap<PathBuf, Tail>,
    /// Operations, whose audit log gets an entry when a run that has a journal ends.
    operations: Watched<'a>,
    /// The number of the last line of the audit log already told.
    audited: i64,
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
    /// Follows the runs of the project of `settings` from now on: what they wrote before
    /// is not told.
    #[must_use]
    pub fn new(
        files: &'a dyn FileSystem,
        database: Option<&'a dyn Database>,
        settings: OpsSettings,
    ) -> Self {
        let mut follower = Self {
            files,
            journals: BTreeMap::new(),
            operations: Watched::new(files, database, &settings),
            audited: 0,
            ended: VecDeque::new(),
            settings,
        };
        // What ended before is not told.
        follower.audited();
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
        let after = self.audited;
        let found = self.operations.changed(|store| runs_after(store, after));
        let Some((runs, last)) = found else {
            return Vec::new();
        };
        self.audited = last;
        runs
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

/// Operations as a process that watches the project reads it: again only once it may have changed.
pub struct Watched<'a> {
    files: &'a dyn FileSystem,
    database: Option<&'a dyn Database>,
    settings: OpsSettings,
    /// The files of operations in SQLite as they were when it was last read: the database and its
    /// log.
    read_at: Option<[Option<Entry>; 2]>,
    /// The connection to operations in PostgreSQL, kept open: a SQLite file is let go after each
    /// read.
    open: Option<OpsStore>,
}

impl<'a> Watched<'a> {
    /// The operations of `settings`, not read yet.
    #[must_use]
    pub fn new(
        files: &'a dyn FileSystem,
        database: Option<&'a dyn Database>,
        settings: &OpsSettings,
    ) -> Self {
        Self {
            files,
            database,
            settings: settings.clone(),
            read_at: None,
            open: None,
        }
    }

    /// What `read` finds in operations; `None` when it did not change since the last time, and when
    /// it cannot be read now, which the next call tries again.
    pub fn changed<R>(
        &mut self,
        read: impl FnOnce(&mut OpsStore) -> Result<R, OpsError>,
    ) -> Option<R> {
        let now = self.written();
        if now.is_some() && now == self.read_at {
            return None;
        }
        let mut store = match self.open.take() {
            Some(store) => store,
            None => OpsStore::read(self.database?, self.files, &self.settings).ok()??,
        };
        let found = read(&mut store).ok()?;
        self.read_at = now;
        if store.in_postgres() {
            self.open = Some(store);
        }
        Some(found)
    }

    /// The files of operations as they are now; `None` when it is in PostgreSQL.
    fn written(&self) -> Option<[Option<Entry>; 2]> {
        let file = self.settings.place.file()?;
        let mut log = file.to_path_buf().into_os_string();
        log.push("-wal");
        // Reading a file makes an empty log, which says nothing.
        let log = self.files.entry(Path::new(&log)).ok();
        Some([self.files.entry(file).ok(), log.filter(|log| log.size > 0)])
    }
}

/// The state of each incident, by its identifier.
///
/// # Errors
///
/// Fails with [`OpsError::Database`] when it cannot be read.
pub fn incident_states(store: &mut OpsStore) -> Result<BTreeMap<String, String>, OpsError> {
    let batches = store.query(&sql!("SELECT incident_id, state FROM incidents"), &[])?;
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
