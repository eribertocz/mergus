//! What a load does with each file of a table: content decides what is read (MG-REQ-0453).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_ports::{FileSystem, PortError};
use mergus_source::{ListedFile, Vanished};

use crate::file_registry::{FileRecord, FileStatus, PathState};

/// What a load does with a listed file that is not unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Read it: new or changed content.
    Read,
    /// Record its new modification time: the content is loaded (MG-REQ-0453.2).
    Touched,
    /// Record it as a duplicate of this path (MG-REQ-0453.3).
    Duplicate(String),
}

/// A listed file that is not unchanged, with its hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Planned {
    /// The file as listed.
    pub(crate) file: ListedFile,
    /// The SHA-256 of its bytes, lowercase hex.
    pub(crate) hash: String,
    /// What the load does with it.
    pub(crate) action: Action,
}

impl Planned {
    /// Its row of `mergus.load_files`, with `rows` read and the `dialect` used.
    pub(crate) fn record(&self, rows: i64, dialect: Option<String>) -> FileRecord {
        let (status, duplicate_of) = match &self.action {
            Action::Read => (FileStatus::Read, None),
            Action::Touched => (FileStatus::Touched, None),
            Action::Duplicate(of) => (FileStatus::Duplicate, Some(of.clone())),
        };
        FileRecord {
            path: self.file.path.clone(),
            size_bytes: i64::try_from(self.file.size).unwrap_or(i64::MAX),
            modified_at: self.file.modified,
            sha256: Some(self.hash.clone()),
            rows,
            status,
            duplicate_of,
            dialect,
        }
    }
}

/// What a load does with the files of a table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    /// The listed files that are not unchanged, in the order of their paths.
    pub(crate) files: Vec<Planned>,
    /// The rows of the files that vanished.
    pub(crate) vanished: Vec<FileRecord>,
    /// The paths whose earlier rows leave the current table: changed files, and vanished
    /// ones under `vanished = "delete"` (MG-REQ-0457.3, MG-REQ-0457.4).
    pub(crate) leaving: BTreeSet<String>,
}

/// Decides what to do with each of `listed`, under `directory`, from the registry `states`.
/// Vanished files are applied first; a listed file whose path, size and modification time
/// equal its latest row is not opened; any other is hashed (MG-REQ-0453.1 to .3).
pub(crate) fn plan(
    fs: &dyn FileSystem,
    directory: &Path,
    listed: &[ListedFile],
    states: &BTreeMap<String, PathState>,
    vanished: Vanished,
) -> Result<Plan, PortError> {
    let mut plan = Plan::default();
    let mut current = vanish(listed, states, vanished, &mut plan);
    for file in listed {
        let state = states.get(&file.path);
        if state.is_some_and(|state| unchanged(state, file)) {
            continue;
        }
        let hash = sha256(fs, &directory.join(&file.path))?;
        let action = decide(
            state,
            file,
            &hash,
            vanished,
            &mut current,
            &mut plan.leaving,
        );
        plan.files.push(Planned {
            file: file.clone(),
            hash,
            action,
        });
    }
    Ok(plan)
}

/// Applies the files of `states` that `listed` lacks, as vanished, to `plan`, and returns
/// the path of each hash whose rows are current after them (MG-REQ-0453.3).
fn vanish(
    listed: &[ListedFile],
    states: &BTreeMap<String, PathState>,
    vanished: Vanished,
    plan: &mut Plan,
) -> BTreeMap<String, String> {
    let paths: BTreeSet<&str> = listed.iter().map(|file| file.path.as_str()).collect();
    let mut current: BTreeMap<String, String> = BTreeMap::new();
    for (path, state) in states {
        let gone = state.latest.status != FileStatus::Vanished && !paths.contains(path.as_str());
        if gone {
            plan.vanished.push(FileRecord {
                sha256: None,
                rows: 0,
                status: FileStatus::Vanished,
                duplicate_of: None,
                dialect: None,
                ..state.latest.clone()
            });
        }
        let deleted =
            vanished == Vanished::Delete && (gone || state.latest.status == FileStatus::Vanished);
        if gone && vanished == Vanished::Delete {
            plan.leaving.insert(path.clone());
        }
        if let Some(hash) = state
            .hash
            .as_ref()
            .filter(|_| holds_rows(state, vanished) && !deleted)
        {
            current.entry(hash.clone()).or_insert_with(|| path.clone());
        }
    }
    current
}

/// What to do with `file`, of hash `hash`, whose path is in the state `state`.
fn decide(
    state: Option<&PathState>,
    file: &ListedFile,
    hash: &str,
    vanished: Vanished,
    current: &mut BTreeMap<String, String>,
    leaving: &mut BTreeSet<String>,
) -> Action {
    let same = state.filter(|state| {
        state.latest.status != FileStatus::Vanished && state.hash.as_deref() == Some(hash)
    });
    if let Some(state) = same {
        return match &state.latest.duplicate_of {
            Some(of) if state.latest.status == FileStatus::Duplicate => {
                Action::Duplicate(of.clone())
            }
            _ => Action::Touched,
        };
    }
    if let Some(state) = state.filter(|state| holds_rows(state, vanished)) {
        leaving.insert(file.path.clone());
        if let Some(old) = state
            .hash
            .as_ref()
            .filter(|old| current.get(*old) == Some(&file.path))
        {
            current.remove(old);
        }
    }
    match current.get(hash) {
        Some(other) if *other != file.path => Action::Duplicate(other.clone()),
        _ => {
            current.insert(hash.to_owned(), file.path.clone());
            Action::Read
        }
    }
}

/// Whether the rows of the path of `state` are in the current table.
fn holds_rows(state: &PathState, vanished: Vanished) -> bool {
    match state.latest.status {
        FileStatus::Read | FileStatus::Touched => true,
        FileStatus::Vanished => vanished == Vanished::Keep,
        FileStatus::Duplicate => false,
    }
}

/// Whether `file` has the path, size and modification time of the latest row of `state`
/// (MG-REQ-0453.1).
fn unchanged(state: &PathState, file: &ListedFile) -> bool {
    state.latest.status != FileStatus::Vanished
        && u64::try_from(state.latest.size_bytes) == Ok(file.size)
        && state.latest.modified_at == file.modified
}

/// The SHA-256 of the bytes of the file at `path`, lowercase hex, read through the port,
/// which opens it read-only (MG-REQ-0459), and hashed by `mergus-contracts` (MG-REQ-0186).
pub(crate) fn sha256(fs: &dyn FileSystem, path: &Path) -> Result<String, PortError> {
    Ok(mergus_contracts::hash::sha256_hex(&fs.read(path)?))
}
