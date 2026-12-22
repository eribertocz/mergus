//! Idempotency keys (MG-REQ-1313): a command that changes state, given
//! `--idempotency-key <key>`, keeps its result for 24 hours in
//! `.mergus/idempotency/<sha256(key)>.json`, and a second call with the same key and the same
//! arguments prints that result again and changes nothing. A call claims its key before it
//! runs, by creating the record exclusively, and writes its result into it when it ends; a
//! retryable result is not kept, and its claim is released.

use std::io::Write;
use std::path::{Path, PathBuf};

use mergus_contracts::canonical_json;
use mergus_contracts::hash::sha256_hex;
use mergus_ports::{PortError, Random};
use serde_json::{Value, json};

use crate::args::Invocation;
use crate::commands::{IDEMPOTENCY_KEY, PROJECT_FILE, RETRIES_LEFT, YES};
use crate::error::CliError;
use crate::exit;
use crate::project;
use crate::run::Ports;

/// The folder of the records, relative to the project root, or to the current directory
/// outside a project.
const FOLDER: &str = ".mergus/idempotency";

/// How long a key lives, in seconds.
const LIFETIME_SECONDS: i64 = 24 * 3600;

/// One call's result, as its record keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) exit_code: u8,
}

/// What a key found before the command runs.
pub(crate) enum Found {
    /// The record of the same arguments: its result is the answer.
    Replay(Outcome),
    /// A live record of other arguments (MG-1314), or a key held by a call still running
    /// (MG-1315): the command must fail and do nothing.
    Refused(CliError),
    /// No live record: this call created the record of the key, a claim with no result, and
    /// keeps its result at the claim's path.
    Claimed(Claim),
}

/// A key this call claimed: its record exists, with no result yet. A call that dies before
/// it ends leaves the claim, so that a retry has no second effect (MG-REQ-1313.2).
pub(crate) struct Claim {
    /// The path of the record.
    pub(crate) path: PathBuf,
}

/// Looks up the key of `invocation`, which the caller checked is given, and claims it when no
/// live record holds it, holding the lock of `<hash>.lock` while it decides (MG-REQ-1313.2).
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the current directory or the record cannot be
/// read, and with [`CliError::Unwritable`] when the lock cannot be taken or the claim cannot
/// be written.
pub(crate) fn find(ports: &Ports<'_>, invocation: &Invocation) -> Result<Found, CliError> {
    let key = invocation.value(IDEMPOTENCY_KEY).unwrap_or_default();
    let hash = sha256_hex(key.as_bytes());
    let folder = folder(ports)?;
    let path = folder.join(format!("{hash}.json"));
    let lock_path = folder.join(format!("{hash}.lock"));
    ports
        .files
        .create_dir_all(&folder)
        .map_err(|error| unwritable(&lock_path, &error))?;
    let claimed = || {
        Found::Refused(CliError::IdempotencyClaimed {
            key: key.to_owned(),
        })
    };
    let Some(_lock) = ports
        .files
        .lock(&lock_path)
        .map_err(|error| unwritable(&lock_path, &error))?
    else {
        return Ok(claimed());
    };
    let bytes = match ports.files.read(&path) {
        Ok(bytes) => Some(bytes),
        Err(PortError::NotFound(_)) => None,
        Err(error) => return Err(CliError::Unreadable(error.to_string())),
    };
    if let Some(record) = bytes.as_deref().and_then(|bytes| live(ports, bytes)) {
        return Ok(answer(&record, invocation, key));
    }
    // No record, an expired one, or one that is not ours: it is replaced by this call's claim.
    if bytes.is_some() {
        ports
            .files
            .remove_file(&path)
            .map_err(|error| unwritable(&path, &error))?;
    }
    Ok(match claim(ports, invocation, path)? {
        Some(claim) => Found::Claimed(claim),
        None => claimed(),
    })
}

/// What the live `record` of `key` answers to `invocation`: other arguments are refused with
/// MG-1314, a claim with no result with MG-1315, and a result is replayed.
fn answer(record: &Value, invocation: &Invocation, key: &str) -> Found {
    let key = key.to_owned();
    if record["arguments"].as_str() != Some(arguments_hash(invocation).as_str()) {
        Found::Refused(CliError::IdempotencyConflict { key })
    } else if record.get("exit_code").is_none() {
        Found::Refused(CliError::IdempotencyClaimed { key })
    } else {
        Found::Replay(outcome(record))
    }
}

/// Claims the key of `invocation` by creating its record at `path` exclusively, with no
/// result. Returns `None` when another call created it first.
///
/// # Errors
///
/// Fails with [`CliError::Unwritable`] when the record cannot be written.
fn claim(
    ports: &Ports<'_>,
    invocation: &Invocation,
    path: PathBuf,
) -> Result<Option<Claim>, CliError> {
    let record = json!({
        "arguments": arguments_hash(invocation),
        "created_unix_seconds": now_seconds(ports),
    });
    match ports
        .files
        .write_new(&path, canonical_json(&record).as_bytes())
    {
        Ok(()) => Ok(Some(Claim { path })),
        Err(PortError::Conflict(_)) => Ok(None),
        Err(error) => Err(unwritable(&path, &error)),
    }
}

/// Releases the claim of a call whose result is not kept (MG-REQ-1313.3), so that a retry
/// with the same key runs the command again.
///
/// # Errors
///
/// Fails with [`CliError::Unwritable`] when the claim cannot be removed.
pub(crate) fn release(ports: &Ports<'_>, claim: &Claim) -> Result<(), CliError> {
    ports
        .files
        .remove_file(&claim.path)
        .map_err(|error| unwritable(&claim.path, &error))
}

/// The result a record keeps.
fn outcome(record: &Value) -> Outcome {
    let text = |name: &str| {
        record[name]
            .as_str()
            .unwrap_or_default()
            .as_bytes()
            .to_vec()
    };
    let exit_code = record["exit_code"]
        .as_u64()
        .and_then(|code| u8::try_from(code).ok())
        .unwrap_or_default();
    Outcome {
        stdout: text("stdout"),
        stderr: text("stderr"),
        exit_code,
    }
}

/// Whether the result of a call that ended with `exit_code` is kept: a retryable one, 3, 4 or
/// 7, is not, so that a retry runs the command again (MG-REQ-1313.3). Nor is a refused
/// confirmation, which the caller knows from its codes.
pub(crate) fn is_kept(exit_code: u8) -> bool {
    !matches!(exit_code, 3 | 4 | exit::CANCELLED)
}

/// The record `bytes` when it is ours and younger than 24 hours.
fn live(ports: &Ports<'_>, bytes: &[u8]) -> Option<Value> {
    let record = serde_json::from_slice::<Value>(bytes).ok()?;
    let created = record["created_unix_seconds"].as_i64().unwrap_or(i64::MIN);
    let expired = now_seconds(ports).saturating_sub(created) > LIFETIME_SECONDS;
    (!expired).then_some(record)
}

/// A path beside `path` that no other call uses: `<hash>.<random>.<suffix>`.
fn sibling(path: &Path, random: &dyn Random, suffix: &str) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{stem}.{:016x}.{suffix}", random.next_u64()))
}

/// Keeps `outcome` at `path`, the record of the key of `invocation`, in place of its claim.
///
/// # Errors
///
/// Fails with [`CliError::Unwritable`] when the record cannot be written.
pub(crate) fn keep(
    ports: &Ports<'_>,
    invocation: &Invocation,
    path: &Path,
    outcome: &Outcome,
) -> Result<(), CliError> {
    let record = json!({
        "arguments": arguments_hash(invocation),
        "created_unix_seconds": now_seconds(ports),
        "exit_code": outcome.exit_code,
        "stdout": String::from_utf8_lossy(&outcome.stdout),
        "stderr": String::from_utf8_lossy(&outcome.stderr),
    });
    let unwritable = |error: PortError| unwritable(path, &error);
    // Written beside it, then moved into place, so that the record is the claim or the
    // result, whole: a truncated one would read as no record, and the key would run again.
    let temporary = sibling(path, ports.random, "tmp");
    ports
        .files
        .write(&temporary, canonical_json(&record).as_bytes())
        .map_err(unwritable)?;
    ports.files.rename(&temporary, path).map_err(unwritable)
}

/// A writer that writes to `out` at once and keeps a copy of everything it wrote, so that a
/// keyed command still streams its output (MG-REQ-0710.2) and its record holds all of it.
pub(crate) struct Tee<'a> {
    out: &'a mut dyn Write,
    /// Everything written so far.
    pub(crate) copy: Vec<u8>,
}

impl<'a> Tee<'a> {
    /// A writer to `out`, with an empty copy.
    pub(crate) fn new(out: &'a mut dyn Write) -> Self {
        Self {
            out,
            copy: Vec::new(),
        }
    }
}

impl Write for Tee<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let written = self.out.write(bytes)?;
        self.copy
            .extend_from_slice(bytes.get(..written).unwrap_or_default());
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

/// Writes `outcome` to the outputs of the call.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] when an output cannot be written.
pub(crate) fn replay(
    outcome: &Outcome,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), CliError> {
    let failed = |error: std::io::Error| {
        CliError::Internal(format!("the output cannot be written: {error}"))
    };
    stdout.write_all(&outcome.stdout).map_err(failed)?;
    stdout.flush().map_err(failed)?;
    stderr.write_all(&outcome.stderr).map_err(failed)?;
    stderr.flush().map_err(failed)
}

/// The folder of the records: under the project root, or under the current directory when
/// there is no project yet, as for `init`.
fn folder(ports: &Ports<'_>) -> Result<PathBuf, CliError> {
    let root = match project::find(ports.environment, ports.files) {
        Ok(root) => root,
        Err(CliError::ProjectNotFound { .. }) => ports
            .environment
            .current_dir()
            .map_err(|error| CliError::Unreadable(error.to_string()))?,
        Err(error) => return Err(error),
    };
    Ok(FOLDER.split('/').fold(root, |path, part| path.join(part)))
}

/// The hash of the canonical arguments: the command and every argument given but the key,
/// `--yes` (MG-REQ-1307.5), `--retries-left` (MG-REQ-0736.2) and `--project-file`, whose
/// project holds the record (MG-REQ-1354.2), sorted, so that their order and the
/// `--name=value` spelling do not count.
fn arguments_hash(invocation: &Invocation) -> String {
    let mut given: Vec<(&str, &str)> = invocation
        .given()
        .iter()
        .filter(|(name, _)| !matches!(*name, IDEMPOTENCY_KEY | YES | RETRIES_LEFT | PROJECT_FILE))
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    given.sort_unstable();
    let canonical = json!({
        "command": invocation.command.name(),
        "arguments": given,
    });
    sha256_hex(canonical_json(&canonical).as_bytes())
}

fn now_seconds(ports: &Ports<'_>) -> i64 {
    let seconds = ports.clock.now().unix_nanos() / 1_000_000_000;
    i64::try_from(seconds).unwrap_or(i64::MAX)
}

/// The failure to write the record at `path`.
fn unwritable(path: &Path, error: &PortError) -> CliError {
    CliError::Unwritable {
        path: format!("{FOLDER}/{}", file_name(path)),
        message: error.to_string(),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
