//! Candidates: the results of stage 5, kept in the work zone by fingerprint and seen by no
//! catalog and no command (MG-REQ-0705), reused by a retried run (MG-REQ-0707).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mergus_plan::Plan;
use mergus_ports::{FileSystem, PortError};

use super::RunError;
use super::checksum;
use super::copy::Copied;
use super::work_zone::{remove_entry, under};

/// The folder of the candidates, relative to the project root (MG-REQ-0705.1).
pub const CANDIDATES: &str = ".mergus/work/candidates";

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
        Self {
            files,
            root,
            dir: under(root, CANDIDATES),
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
    fn is_verified(&self, fingerprint: &str) -> Result<bool, RunError> {
        let complete = self.dir(fingerprint).join(COMPLETE);
        let document = match self.files.read(&complete) {
            Ok(document) => document,
            Err(PortError::NotFound(_)) => return Ok(false),
            Err(error) => return Err(RunError::work(self.root, &complete, &error)),
        };
        let recorded = serde_json::from_slice::<serde_json::Value>(&document)
            .ok()
            .and_then(|document| document.get("checksum")?.as_str().map(str::to_owned));
        let Some(recorded) = recorded else {
            return Ok(false);
        };
        let result = self.result(fingerprint);
        match checksum::of_file(self.files, &result) {
            Ok(actual) => Ok(actual == recorded),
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

    /// Deletes every incomplete candidate, and every complete one whose rows do not match
    /// its checksum, and returns the fingerprints of the others, the results available to
    /// the plan (MG-REQ-0707.1). Reads the rows of every complete candidate.
    pub(crate) fn prune_unverified(&self) -> Result<BTreeSet<String>, RunError> {
        self.prune(|fingerprint| self.is_verified(fingerprint))
    }

    /// Deletes every candidate `keep` refuses and returns the fingerprints of the others.
    fn prune(
        &self,
        keep: impl Fn(&str) -> Result<bool, RunError>,
    ) -> Result<BTreeSet<String>, RunError> {
        let mut complete = BTreeSet::new();
        for fingerprint in self.fingerprints()? {
            if keep(&fingerprint)? {
                complete.insert(fingerprint);
            } else {
                self.remove(&fingerprint)?;
            }
        }
        Ok(complete)
    }

    /// Deletes every candidate whose fingerprint no step of `plan` names (MG-REQ-0707.2).
    pub(crate) fn prune_unnamed(&self, plan: &Plan) -> Result<(), RunError> {
        let named: BTreeSet<&str> = plan
            .document()
            .steps
            .iter()
            .map(|step| step.fingerprint.as_str())
            .collect();
        for fingerprint in self.fingerprints()? {
            if !named.contains(fingerprint.as_str()) {
                self.remove(&fingerprint)?;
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
    /// fingerprint, the run id, and the row count and checksum `copied` gives to a temporary
    /// name and renames it, all in the run's scratch directory, then moves the candidate
    /// among the others by one rename (MG-REQ-0705.1). So a `complete.json` never stands
    /// over rows that are not there, rows lost after it are found by their checksum
    /// (MG-REQ-0707.1), and the folder of the candidates holds only complete ones.
    pub(crate) fn complete(
        &self,
        fingerprint: &str,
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
    /// candidate is kept and this one deleted: their rows are the same result. An incomplete
    /// one left there by an earlier version is replaced.
    fn publish(&self, fingerprint: &str) -> Result<(), RunError> {
        let staged = self.staged(fingerprint);
        let dir = self.dir(fingerprint);
        self.files
            .create_dir_all(&self.dir)
            .map_err(self.failed(&self.dir))?;
        for _ in 0..2 {
            if self.is_complete(fingerprint)? {
                return remove_entry(self.files, &staged).map_err(self.failed(&staged));
            }
            self.remove(fingerprint)?;
            match self.files.rename_dir(&staged, &dir) {
                Err(PortError::Conflict(_)) => {}
                renamed => return renamed.map_err(self.failed(&dir)),
            }
        }
        Err(RunError::work(
            self.root,
            &dir,
            &PortError::Conflict("another run keeps writing it".to_owned()),
        ))
    }
}
