//! The answers of the requests given a key (MG-REQ-1313): each is kept for 24 hours in
//! `<sha256(key)>.json` of a folder, and a second request with the same key and the same arguments
//! gets it again. A request claims its key before it runs, by creating the record exclusively, and
//! writes its answer into it when it ends.

use std::path::{Path, PathBuf};

use mergus_contracts::canonical_json;
use mergus_contracts::hash::sha256_hex;
use mergus_ports::{Clock, FileSystem, PortError, Random};
use serde_json::{Value, json};

use crate::args::Invocation;
use crate::table::{IDEMPOTENCY_KEY, LANG, PROJECT_FOLDER, RETRIES_LEFT, YES};

/// How long a key lives, in seconds.
const LIFETIME_SECONDS: i64 = 24 * 3600;

/// One answer, as its record keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// What was written on the standard output.
    pub stdout: String,
    /// What was written on the standard error.
    pub stderr: String,
    /// The exit code.
    pub exit_code: u8,
}

/// What a key found before the request runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The answer of the same arguments.
    Answer(Answer),
    /// A live record of other arguments: the request must fail and do nothing.
    Conflict,
    /// The key is held by a request still running: this one must fail and do nothing.
    Held,
    /// No live record: this request created the record of the key, a claim with no answer.
    Claimed(Claim),
}

/// A key that a request claimed: its record exists, with no answer yet. A request that dies before
/// it ends leaves the claim, so that a retry has no second effect (MG-REQ-1313.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim(PathBuf);

/// Why a record cannot be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordError {
    /// It cannot be read.
    Unreadable(PortError),
    /// The path cannot be written.
    Unwritable(PathBuf, PortError),
}

/// The records of `folder`.
#[derive(Clone, Copy)]
pub struct Answers<'p> {
    /// The files of the computer.
    pub files: &'p dyn FileSystem,
    /// The clock that says when a record expires.
    pub clock: &'p dyn Clock,
    /// What names the file that a record is written in first.
    pub random: &'p dyn Random,
    /// The folder of the records.
    pub folder: &'p Path,
}

impl Answers<'_> {
    /// Looks up the key of `invocation`, which the caller checked is given, and claims it when no
    /// live record holds it, holding the lock of `<hash>.lock` while it decides (MG-REQ-1313.2).
    ///
    /// # Errors
    ///
    /// Fails with [`RecordError::Unreadable`] when the record cannot be read, and with
    /// [`RecordError::Unwritable`] when the lock cannot be taken or the claim cannot be written.
    pub fn find(&self, invocation: &Invocation) -> Result<Found, RecordError> {
        let hash = sha256_hex(
            invocation
                .value(IDEMPOTENCY_KEY)
                .unwrap_or_default()
                .as_bytes(),
        );
        let path = self.folder.join(format!("{hash}.json"));
        let lock_path = self.folder.join(format!("{hash}.lock"));
        self.files
            .create_dir_all(self.folder)
            .map_err(unwritable(&lock_path))?;
        let lock = self
            .files
            .lock(&lock_path)
            .map_err(unwritable(&lock_path))?;
        let Some(_lock) = lock else {
            return Ok(Found::Held);
        };
        let bytes = match self.files.read(&path) {
            Ok(bytes) => Some(bytes),
            Err(PortError::NotFound(_)) => None,
            Err(error) => return Err(RecordError::Unreadable(error)),
        };
        if let Some(record) = bytes.as_deref().and_then(|bytes| self.live(bytes)) {
            return Ok(found(&record, invocation));
        }
        // No record, an expired one, or one that is not ours: it is replaced by this claim.
        if bytes.is_some() {
            self.files.remove_file(&path).map_err(unwritable(&path))?;
        }
        self.claim(invocation, path)
    }

    /// Creates the record of the key of `invocation` at `path`, without an answer.
    fn claim(&self, invocation: &Invocation, path: PathBuf) -> Result<Found, RecordError> {
        let record = json!({
            "arguments": arguments_hash(invocation),
            "created_unix_seconds": self.now_seconds(),
        });
        let record = canonical_json(&record);
        match self.files.write_new(&path, record.as_bytes()) {
            Ok(()) => Ok(Found::Claimed(Claim(path))),
            Err(PortError::Conflict(_)) => Ok(Found::Held),
            Err(error) => Err(RecordError::Unwritable(path, error)),
        }
    }

    /// Deletes the record of `claim`, so that its key runs again.
    ///
    /// # Errors
    ///
    /// Fails with [`RecordError::Unwritable`].
    pub fn release(&self, Claim(path): &Claim) -> Result<(), RecordError> {
        self.files.remove_file(path).map_err(unwritable(path))
    }

    /// Writes `answer`, that of `invocation`, into the record of `claim`.
    ///
    /// # Errors
    ///
    /// Fails with [`RecordError::Unwritable`].
    pub fn keep(
        &self,
        Claim(path): &Claim,
        invocation: &Invocation,
        answer: &Answer,
    ) -> Result<(), RecordError> {
        let record = json!({
            "arguments": arguments_hash(invocation),
            "created_unix_seconds": self.now_seconds(),
            "exit_code": answer.exit_code,
            "stdout": answer.stdout,
            "stderr": answer.stderr,
        });
        // Written beside it, then moved into place, so that the record is the claim or the answer,
        // whole: a truncated one would read as no record, and the key would run again.
        let temporary = sibling(path, self.random, "tmp");
        self.files
            .write(&temporary, canonical_json(&record).as_bytes())
            .and_then(|()| self.files.rename(&temporary, path))
            .map_err(unwritable(path))
    }

    /// The record of `bytes`, when it has one that is still alive.
    fn live(&self, bytes: &[u8]) -> Option<Value> {
        let record = serde_json::from_slice::<Value>(bytes).ok()?;
        let created = record["created_unix_seconds"].as_i64().unwrap_or(i64::MIN);
        let expired = self.now_seconds().saturating_sub(created) > LIFETIME_SECONDS;
        (!expired).then_some(record)
    }

    fn now_seconds(&self) -> i64 {
        let seconds = self.clock.now().unix_nanos() / 1_000_000_000;
        i64::try_from(seconds).unwrap_or(i64::MAX)
    }
}

/// What the live `record` answers to `invocation`.
fn found(record: &Value, invocation: &Invocation) -> Found {
    if record["arguments"].as_str() != Some(arguments_hash(invocation).as_str()) {
        return Found::Conflict;
    }
    let Some(exit_code) = record.get("exit_code") else {
        return Found::Held;
    };
    let text = |name: &str| record[name].as_str().unwrap_or_default().to_owned();
    let exit_code = exit_code.as_u64().and_then(|code| u8::try_from(code).ok());
    Found::Answer(Answer {
        stdout: text("stdout"),
        stderr: text("stderr"),
        exit_code: exit_code.unwrap_or_default(),
    })
}

/// The error of `path`, which cannot be written.
fn unwritable(path: &Path) -> impl FnOnce(PortError) -> RecordError {
    let path = path.to_path_buf();
    move |error| RecordError::Unwritable(path, error)
}

/// A path beside `path` that no other call uses: `<hash>.<random>.<suffix>`.
fn sibling(path: &Path, random: &dyn Random, suffix: &str) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{stem}.{:016x}.{suffix}", random.next_u64()))
}

/// The hash of the canonical arguments: the command and every argument given but the key,
/// `--yes` (MG-REQ-1307.5), `--retries-left` (MG-REQ-0736.2) `--project`, whose
/// project holds the record (MG-REQ-1354.2), and `--lang`, which changes text only
/// (MG-REQ-1320), sorted, so that their order and the
/// `--name=value` spelling do not count.
fn arguments_hash(invocation: &Invocation) -> String {
    let mut given: Vec<(&str, &str)> = invocation
        .given()
        .iter()
        .filter(|(name, _)| {
            !matches!(
                *name,
                IDEMPOTENCY_KEY | YES | RETRIES_LEFT | PROJECT_FOLDER | LANG
            )
        })
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    given.sort_unstable();
    let canonical = json!({
        "command": invocation.command.name(),
        "arguments": given,
    });
    sha256_hex(canonical_json(&canonical).as_bytes())
}
