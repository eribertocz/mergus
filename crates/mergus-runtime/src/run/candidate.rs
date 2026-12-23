//! Candidates: the results of stage 5, kept in the work zone by fingerprint and seen by no
//! catalog and no command (MG-REQ-0705), reused by a retried run (MG-REQ-0707).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use arrow::ipc::reader::FileReader;
use mergus_plan::Plan;
use mergus_ports::{FileSystem, PortError, Timestamp};

use super::RunError;
use super::checksum;
use super::copy::Copied;
use super::work_zone::{remove_entry, under};

/// The folder of the candidates, relative to the project root (MG-REQ-0705.1).
pub const CANDIDATES: &str = ".mergus/work/candidates";

/// The folder of the results kept by `mergus preview`, one folder per model previewed, relative
/// to the project root (MG-REQ-0680.3). No run reads or deletes them.
pub const PREVIEWS: &str = ".mergus/work/previews";

/// The last file of a candidate: it exists only once the candidate is complete.
pub const COMPLETE: &str = "complete.json";

/// The temporary name `complete.json` is written to before it is renamed.
const COMPLETE_TEMPORARY: &str = "complete.json.tmp";

/// The rows of a candidate, as an Arrow IPC file.
pub const RESULT: &str = "result.arrow";

/// The temporary name the rows are copied to before they are renamed.
const RESULT_TEMPORARY: &str = "result.arrow.tmp";

/// The folder of the candidates a run is writing, under its scratch directory
/// (MG-REQ-0705.1).
const STAGED: &str = "candidates";

/// The candidates of the project at `root`, and those the run of `scratch` is writing.
pub(crate) struct Candidates<'a> {
    files: &'a dyn FileSystem,
    root: &'a Path,
    dir: PathBuf,
    staged: PathBuf,
}

impl<'a> Candidates<'a> {
    /// The candidates of the project at `root`, read and written through `files`; the run of
    /// the scratch directory `scratch` writes its own under it, until they are complete.
    pub(crate) fn new(files: &'a dyn FileSystem, root: &'a Path, scratch: &Path) -> Self {
        Self::at((files, root), scratch, under(root, CANDIDATES))
    }

    /// The results kept in the directory `dir` of the project at `root` as candidates are.
    pub(crate) fn at(
        (files, root): (&'a dyn FileSystem, &'a Path),
        scratch: &Path,
        dir: PathBuf,
    ) -> Self {
        Self {
            files,
            root,
            dir,
            staged: scratch.join(STAGED),
        }
    }

    fn failed(&self, path: &Path) -> impl Fn(PortError) -> RunError + '_ {
        let path = path.to_path_buf();
        move |error| RunError::work(self.root, &path, &error)
    }

    /// The directory of the candidate of `fingerprint`.
    pub(crate) fn dir(&self, fingerprint: &str) -> PathBuf {
        self.dir.join(fingerprint)
    }

    /// The result file of the candidate of `fingerprint`.
    pub(crate) fn result(&self, fingerprint: &str) -> PathBuf {
        self.dir(fingerprint).join(RESULT)
    }

    /// The directory where the run writes the candidate of `fingerprint` until it is
    /// complete.
    fn staged(&self, fingerprint: &str) -> PathBuf {
        self.staged.join(fingerprint)
    }

    /// The file the rows of the candidate of `fingerprint` are copied to, before
    /// [`Candidates::complete`] renames it.
    pub(crate) fn result_temporary(&self, fingerprint: &str) -> PathBuf {
        self.staged(fingerprint).join(RESULT_TEMPORARY)
    }

    /// Whether the candidate of `fingerprint` is complete: its `complete.json` exists.
    pub(crate) fn is_complete(&self, fingerprint: &str) -> Result<bool, RunError> {
        let complete = self.dir(fingerprint).join(COMPLETE);
        self.files.exists(&complete).map_err(self.failed(&complete))
    }

    /// Whether the candidate of `fingerprint` is complete and its rows are the ones it was
    /// completed with: the checksum its `complete.json` records is that of its
    /// `result.arrow` (MG-REQ-0707.1). A `complete.json` that cannot be parsed or records no
    /// checksum, or a missing `result.arrow`, makes it unverified.
    pub(crate) fn is_verified(&self, fingerprint: &str) -> Result<bool, RunError> {
        let Some(recorded) = self.recorded(fingerprint)? else {
            return Ok(false);
        };
        let result = self.result(fingerprint);
        match checksum::of_file(self.files, &result) {
            Ok(actual) => Ok(actual == recorded),
            Err(PortError::NotFound(_)) => Ok(false),
            Err(error) => Err(RunError::work(self.root, &result, &error)),
        }
    }

    /// The checksum the `complete.json` of the candidate of `fingerprint` records; `None` when
    /// it is not there or not whole.
    fn recorded(&self, fingerprint: &str) -> Result<Option<String>, RunError> {
        let complete = self.dir(fingerprint).join(COMPLETE);
        let document = match self.files.read(&complete) {
            Ok(document) => document,
            Err(PortError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(RunError::work(self.root, &complete, &error)),
        };
        Ok(serde_json::from_slice::<serde_json::Value>(&document)
            .ok()
            .and_then(|document| document.get("checksum")?.as_str().map(str::to_owned)))
    }

    /// Whether the candidate of `fingerprint` is complete and its result file opens: its end,
    /// the footer of the Arrow file, is read, and none of its rows (MG-REQ-0707.1).
    pub(crate) fn opens(&self, fingerprint: &str) -> Result<bool, RunError> {
        if self.recorded(fingerprint)?.is_none() {
            return Ok(false);
        }
        let result = self.result(fingerprint);
        match self.files.open(&result) {
            Ok(rows) => Ok(FileReader::try_new(rows, None).is_ok()),
            Err(PortError::NotFound(_)) => Ok(false),
            Err(error) => Err(RunError::work(self.root, &result, &error)),
        }
    }

    /// The fingerprints of every candidate, complete or not, sorted.
    fn fingerprints(&self) -> Result<Vec<String>, RunError> {
        if !self
            .files
            .exists(&self.dir)
            .map_err(self.failed(&self.dir))?
        {
            return Ok(Vec::new());
        }
        let entries = self
            .files
            .list_dir(&self.dir)
            .map_err(self.failed(&self.dir))?;
        Ok(entries
            .iter()
            .filter_map(|entry| entry.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect())
    }

    /// Deletes the candidate of `fingerprint`, or the stray file of that name.
    pub(crate) fn remove(&self, fingerprint: &str) -> Result<(), RunError> {
        let dir = self.dir(fingerprint);
        if self.files.exists(&dir).map_err(self.failed(&dir))? {
            remove_entry(self.files, &dir).map_err(self.failed(&dir))?;
        }
        Ok(())
    }

    /// Deletes every candidate that is incomplete or whose result file does not open, and
    /// returns the fingerprints of the others, the results available to the plan
    /// (MG-REQ-0707.1). Reads no rows: [`Candidates::prune_damaged`] checks those that are read.
    pub(crate) fn prune_incomplete(&self) -> Result<BTreeSet<String>, RunError> {
        let mut complete = BTreeSet::new();
        for fingerprint in self.fingerprints()? {
            if self.opens(&fingerprint)? {
                complete.insert(fingerprint);
            } else {
                self.remove(&fingerprint)?;
            }
        }
        Ok(complete)
    }

    /// Reads the rows of the complete candidates among `fingerprints`, deletes each one whose
    /// rows do not match its checksum, and returns the fingerprints of those deleted
    /// (MG-REQ-0707.1).
    pub(crate) fn prune_damaged(
        &self,
        fingerprints: &BTreeSet<String>,
    ) -> Result<BTreeSet<String>, RunError> {
        let mut damaged = BTreeSet::new();
        for fingerprint in fingerprints {
            if self.is_complete(fingerprint)? && !self.is_verified(fingerprint)? {
                self.remove(fingerprint)?;
                damaged.insert(fingerprint.clone());
            }
        }
        Ok(damaged)
    }

    /// The fingerprints of the complete candidates whose result file opens, deleting nothing and
    /// reading no rows: the results `plan` and `ls` take as available (MG-REQ-0707.1).
    pub(crate) fn opening(&self) -> Result<BTreeSet<String>, RunError> {
        let mut opening = BTreeSet::new();
        for fingerprint in self.fingerprints()? {
            if self.opens(&fingerprint)? {
                opening.insert(fingerprint);
            }
        }
        Ok(opening)
    }

    /// Deletes every candidate that no step of `plan` names and whose model is not one of
    /// `models`, those of the project, or has a newer complete candidate (MG-REQ-0707.2): the
    /// results of the models left out of the plan stay. A candidate that names no model, as an
    /// earlier version of Mergus left it, is of none.
    pub(crate) fn prune_obsolete(
        &self,
        plan: &Plan,
        models: &BTreeSet<String>,
    ) -> Result<(), RunError> {
        let named: BTreeSet<&str> = plan
            .document()
            .steps
            .iter()
            .map(|step| step.fingerprint.as_str())
            .collect();
        let mut found = Vec::new();
        let mut newest: BTreeMap<String, Timestamp> = BTreeMap::new();
        for fingerprint in self.fingerprints()? {
            let of = self.completed(&fingerprint)?;
            if let Some((model, at)) = &of {
                let last = newest.entry(model.clone()).or_insert(*at);
                *last = (*last).max(*at);
            }
            found.push((fingerprint, of));
        }
        for (fingerprint, of) in found {
            let kept = of.is_some_and(|(model, at)| {
                models.contains(&model) && newest.get(&model) == Some(&at)
            });
            if !kept && !named.contains(fingerprint.as_str()) {
                self.remove(&fingerprint)?;
            }
        }
        Ok(())
    }

    /// The model of the candidate of `fingerprint` and when it was completed; `None` when it is
    /// not complete or names no model.
    fn completed(&self, fingerprint: &str) -> Result<Option<(String, Timestamp)>, RunError> {
        let complete = self.dir(fingerprint).join(COMPLETE);
        let read = |path: &Path| Ok((self.files.read(path)?, self.files.entry(path)?.modified));
        let (document, at) = match read(&complete) {
            Ok(found) => found,
            Err(PortError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(RunError::work(self.root, &complete, &error)),
        };
        let model = serde_json::from_slice::<serde_json::Value>(&document)
            .ok()
            .and_then(|document| document.get("model")?.as_str().map(str::to_owned));
        Ok(model.map(|model| (model, at)))
    }

    /// Records `results`, a fingerprint by name, beside the folder of the candidates, over the
    /// earlier ones of the names `current` accepts; when `alone`, deletes every candidate the
    /// record does not name.
    pub(crate) fn keep_named(
        &self,
        results: &BTreeMap<String, String>,
        current: &dyn Fn(&str) -> bool,
        alone: bool,
    ) -> Result<(), RunError> {
        let path = self.dir.with_extension("json");
        // A record that is missing or broken names nothing: its results are computed again.
        let mut named: BTreeMap<String, String> = self
            .files
            .read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        named.retain(|name, _| current(name));
        named.extend(results.clone());
        self.files
            .create_dir_all(&self.dir)
            .map_err(self.failed(&self.dir))?;
        self.files
            .write(&path, serde_json::json!(named).to_string().as_bytes())
            .map_err(self.failed(&path))?;
        if alone {
            let kept: BTreeSet<&String> = named.values().collect();
            for fingerprint in self.fingerprints()? {
                if !kept.contains(&fingerprint) {
                    self.remove(&fingerprint)?;
                }
            }
        }
        Ok(())
    }

    /// Starts the candidate of `fingerprint` afresh: an empty, incomplete directory in the
    /// run's scratch directory.
    pub(crate) fn start(&self, fingerprint: &str) -> Result<(), RunError> {
        let dir = self.staged(fingerprint);
        if self.files.exists(&dir).map_err(self.failed(&dir))? {
            remove_entry(self.files, &dir).map_err(self.failed(&dir))?;
        }
        self.files.create_dir_all(&dir).map_err(self.failed(&dir))
    }

    /// Completes the candidate of `fingerprint`: renames its rows from `result.arrow.tmp`
    /// to `result.arrow`, which puts them on the disk, then writes `complete.json` with its
    /// fingerprint, its `model`, the run id, and the row count and checksum `copied` gives to a temporary
    /// name and renames it, all in the run's scratch directory, then moves the candidate
    /// among the others by one rename (MG-REQ-0705.1). So a `complete.json` never stands
    /// over rows that are not there, rows lost after it are found by their checksum
    /// (MG-REQ-0707.1), and the folder of the candidates holds only complete ones.
    pub(crate) fn complete(
        &self,
        (model, fingerprint): (&str, &str),
        run_id: &str,
        copied: &Copied,
    ) -> Result<(), RunError> {
        let rows_temporary = self.result_temporary(fingerprint);
        let dir = self.staged(fingerprint);
        let result = dir.join(RESULT);
        self.files
            .rename(&rows_temporary, &result)
            .map_err(self.failed(&result))?;
        let temporary = dir.join(COMPLETE_TEMPORARY);
        let complete = dir.join(COMPLETE);
        let document = serde_json::json!({
            "fingerprint": fingerprint,
            "model": model,
            "run_id": run_id,
            "rows": copied.rows,
            "checksum": copied.checksum,
        });
        let mut bytes = document.to_string().into_bytes();
        bytes.push(b'\n');
        self.files
            .write(&temporary, &bytes)
            .map_err(self.failed(&temporary))?;
        self.files
            .rename(&temporary, &complete)
            .map_err(self.failed(&complete))?;
        self.publish(fingerprint)
    }

    /// Moves the complete candidate of `fingerprint` from the run's scratch directory among
    /// the others by one rename. When another run completed the same fingerprint first, its
    /// candidate is kept, never touched, and this one deleted: their rows are the same
    /// result (MG-REQ-0503.3, MG-REQ-0709.1).
    fn publish(&self, fingerprint: &str) -> Result<(), RunError> {
        let staged = self.staged(fingerprint);
        let dir = self.dir(fingerprint);
        self.files
            .create_dir_all(&self.dir)
            .map_err(self.failed(&self.dir))?;
        if !self.is_complete(fingerprint)? {
            match self.files.rename_dir(&staged, &dir) {
                Ok(()) => return Ok(()),
                Err(PortError::Conflict(_)) if self.is_complete(fingerprint)? => {}
                Err(error) => return Err(RunError::work(self.root, &dir, &error)),
            }
        }
        remove_entry(self.files, &staged).map_err(self.failed(&staged))
    }
}
