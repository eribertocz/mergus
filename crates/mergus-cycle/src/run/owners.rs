//! The models whose result a candidate is: two models with the same fingerprint have one
//! candidate, which stays while it is the last result of one of them (MG-REQ-0707.2).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_plan::Plan;
use mergus_ports::{FileSystem, PortError, Timestamp};
use mergus_publish::RESULT;

use super::RunError;
use super::candidate::{COMPLETE, Candidates};
use super::work_zone::other_run_alive;

/// The folder of a candidate with one file per model, besides that of its `complete.json`, whose
/// result it is too: two models with the same fingerprint have one candidate.
const MODELS: &str = "models";

/// The file of a candidate whose blocking test failed while another run could be reading it: its
/// rows stay for that run, and it is an available result of no other (MG-REQ-0803.3).
const FAILED: &str = "failed";

/// The models of a candidate, with when each took it.
pub(super) type Owners = BTreeMap<String, Timestamp>;

impl Candidates<'_> {
    /// Records in the candidate of each step of `plan` that has one that it is the last result
    /// of its model, when nothing says so yet: a model gets the result of another one with the
    /// same fingerprint, or an earlier one of its own.
    pub(crate) fn claim(&self, plan: &Plan) -> Result<(), RunError> {
        let owned = self.owned()?;
        let newest = newest(&owned);
        for step in &plan.document().steps {
            let Some(of) = owned.get(&step.fingerprint) else {
                continue;
            };
            let at = of.get(&step.model);
            if at.is_none() || at != newest.get(step.model.as_str()).copied() {
                self.add_model(&step.fingerprint, &step.model)?;
            }
        }
        Ok(())
    }

    /// The models of each complete candidate, with when each took it, by fingerprint.
    pub(super) fn owned(&self) -> Result<BTreeMap<String, Owners>, RunError> {
        let mut owned = BTreeMap::new();
        for fingerprint in self.fingerprints()? {
            if let Some(of) = self.owners(&fingerprint)? {
                owned.insert(fingerprint, of);
            }
        }
        Ok(owned)
    }

    /// The models of the candidate of `fingerprint`: the one that completed it and those added
    /// to it since; `None` when it is not complete, or its tests failed.
    fn owners(&self, fingerprint: &str) -> Result<Option<Owners>, RunError> {
        if self.is_failed(fingerprint)? {
            return Ok(None);
        }
        let dir = self.dir(fingerprint);
        let complete = dir.join(COMPLETE);
        let read = |path: &Path| Ok((self.files.read(path)?, self.files.entry(path)?.modified));
        let (document, at) = match read(&complete) {
            Ok(found) => found,
            Err(PortError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(RunError::work(self.root, &complete, &error)),
        };
        let model = serde_json::from_slice::<serde_json::Value>(&document)
            .ok()
            .and_then(|document| document.get("model")?.as_str().map(str::to_owned));
        let mut owners: Owners = model.map(|model| (model, at)).into_iter().collect();
        let added = dir.join(MODELS);
        let files = match self.files.list_dir(&added) {
            Ok(files) => files,
            Err(PortError::NotFound(_)) => return Ok(Some(owners)),
            Err(error) => return Err(RunError::work(self.root, &added, &error)),
        };
        for file in files {
            let entry = self.files.entry(&file).map_err(self.failed(&file))?;
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let at = owners.entry(name.into_owned()).or_insert(entry.modified);
            *at = (*at).max(entry.modified);
        }
        Ok(Some(owners))
    }

    /// Records that the candidate of `fingerprint` is now the last result of `model` too. One
    /// that another run deleted meanwhile stays deleted.
    pub(super) fn add_model(&self, fingerprint: &str, model: &str) -> Result<(), RunError> {
        if !self.is_complete(fingerprint)? {
            return Ok(());
        }
        let dir = self.dir(fingerprint).join(MODELS);
        self.files.create_dir_all(&dir).map_err(self.failed(&dir))?;
        let file = dir.join(model);
        self.files.write(&file, b"").map_err(self.failed(&file))
    }

    /// Whether a blocking test of the candidate of `fingerprint` failed.
    pub(super) fn is_failed(&self, fingerprint: &str) -> Result<bool, RunError> {
        let mark = self.dir(fingerprint).join(FAILED);
        self.files.exists(&mark).map_err(self.failed(&mark))
    }

    /// Whether the candidate of `fingerprint` is complete and none of its blocking tests failed:
    /// a result a plan may take.
    pub(super) fn is_available(&self, fingerprint: &str) -> Result<bool, RunError> {
        Ok(self.is_complete(fingerprint)? && !self.is_failed(fingerprint)?)
    }

    /// Marks the candidate of `fingerprint`, when it has one, as one whose tests failed.
    fn fail(&self, fingerprint: &str) -> Result<(), RunError> {
        if !self.is_complete(fingerprint)? {
            return Ok(());
        }
        let mark = self.dir(fingerprint).join(FAILED);
        self.files.write(&mark, b"").map_err(self.failed(&mark))
    }

    /// Puts the rows of `staged`, a complete candidate that passed its tests, over those of the
    /// candidate of `fingerprint` that failed them or are damaged, marked meanwhile as failed.
    /// Each file is replaced by one rename, so that the run that reads the old rows keeps whole
    /// ones, and the mark goes last, so that a crash leaves a result no plan takes and no other
    /// run deletes the result half replaced.
    pub(super) fn replace_rows(&self, staged: &Path, fingerprint: &str) -> Result<(), RunError> {
        self.fail(fingerprint)?;
        let dir = self.dir(fingerprint);
        for file in [RESULT, COMPLETE] {
            let to = dir.join(file);
            self.files
                .rename(&staged.join(file), &to)
                .map_err(self.failed(&to))?;
        }
        let mark = dir.join(FAILED);
        match self.files.remove_file(&mark) {
            Ok(()) | Err(PortError::NotFound(_)) => Ok(()),
            Err(error) => Err(RunError::work(self.root, &mark, &error)),
        }
    }
}

/// When each model took the last of the candidates `owned`.
pub(super) fn newest(owned: &BTreeMap<String, Owners>) -> BTreeMap<&str, &Timestamp> {
    let mut newest: BTreeMap<&str, &Timestamp> = BTreeMap::new();
    for (model, at) in owned.values().flatten() {
        let last = newest.entry(model).or_insert(at);
        *last = (*last).max(at);
    }
    newest
}

/// Takes from every later plan the candidates `fingerprints` of `candidates`, results whose
/// blocking test failed, whichever model each is of (MG-REQ-0803.3): deletes them, or, with
/// another run of the project alive than `run_id`, which may read them (MG-REQ-0503.3), marks
/// them for a later run to delete.
pub(crate) fn discard<'f>(
    candidates: &Candidates<'_>,
    run_id: &str,
    fingerprints: impl IntoIterator<Item = &'f String>,
) -> Result<(), RunError> {
    let mut fingerprints = fingerprints.into_iter().peekable();
    if fingerprints.peek().is_none() {
        return Ok(());
    }
    let read = other_run_alive(candidates.files, candidates.root, run_id)?;
    fingerprints.try_for_each(|fingerprint| {
        if read {
            candidates.fail(fingerprint)
        } else {
            candidates.remove(fingerprint)
        }
    })
}

/// Takes from every later plan the results `fingerprints` of the project at `root`, whose
/// blocking test failed in stage 6 of the run `run_id` (MG-REQ-0803.3).
///
/// # Errors
///
/// Fails with [`RunError::Work`] when one cannot be deleted or marked.
pub fn discard_failed(
    files: &dyn FileSystem,
    root: &Path,
    run_id: &str,
    fingerprints: &[&String],
) -> Result<(), RunError> {
    let candidates = Candidates::new(files, root, root);
    discard(&candidates, run_id, fingerprints.iter().copied())
}
