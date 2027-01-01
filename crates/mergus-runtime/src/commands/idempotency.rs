//! Idempotency keys (MG-REQ-1313): a command that changes state, given
//! `--idempotency-key <key>`, keeps its result for 24 hours in
//! `idempotency/<sha256(key)>.json` of the work folder, and a second call with the same key and the same
//! arguments prints that result again and changes nothing. A retryable result is not kept, and its
//! claim is released.

use std::path::{Path, PathBuf};

use mergus_command::answers::{Answer, Answers, Claim, Found, RecordError};

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::IDEMPOTENCY_KEY;

/// The folder of the records, in the work folder.
const FOLDER: &str = "idempotency";

/// The key that a call claimed, and where its record is.
pub(crate) struct Claimed {
    folder: PathBuf,
    claim: Claim,
}

/// Looks up the key of `invocation`, which the caller checked is given: the answer of the same
/// arguments, or the key, which this call claims (MG-REQ-1313.2).
///
/// # Errors
///
/// Fails with [`CommandError::IdempotencyConflict`] for a key of other arguments, with
/// [`CommandError::IdempotencyClaimed`] for one that a call still running holds, with
/// [`CommandError::Unreadable`] when the current directory or the record cannot be read, and with
/// [`CommandError::Unwritable`] when the claim cannot be written.
pub(crate) fn find(
    ports: &Ports<'_>,
    invocation: &Invocation,
) -> Result<Result<Answer, Claimed>, CommandError> {
    let folder = folder(ports)?;
    let key = || {
        invocation
            .value(IDEMPOTENCY_KEY)
            .unwrap_or_default()
            .to_owned()
    };
    match answers(ports, &folder).find(invocation).map_err(told)? {
        Found::Answer(answer) => Ok(Ok(answer)),
        Found::Conflict => Err(CommandError::IdempotencyConflict { key: key() }),
        Found::Held => Err(CommandError::IdempotencyClaimed { key: key() }),
        Found::Claimed(claim) => Ok(Err(Claimed { folder, claim })),
    }
}

/// Keeps `answer`, that of `invocation`, for the key `claimed`; without one, the key runs again.
///
/// # Errors
///
/// Fails with [`CommandError::Unwritable`].
pub(crate) fn settle(
    ports: &Ports<'_>,
    claimed: &Claimed,
    invocation: &Invocation,
    answer: Option<&Answer>,
) -> Result<(), CommandError> {
    let answers = answers(ports, &claimed.folder);
    match answer {
        Some(answer) => answers.keep(&claimed.claim, invocation, answer),
        None => answers.release(&claimed.claim),
    }
    .map_err(told)
}

/// The records of `folder`.
fn answers<'p>(ports: &Ports<'p>, folder: &'p Path) -> Answers<'p> {
    Answers {
        files: ports.files,
        clock: ports.clock,
        random: ports.random,
        folder,
    }
}

/// The error of a record.
fn told(error: RecordError) -> CommandError {
    match error {
        RecordError::Unreadable(error) => CommandError::Unreadable(error.text()),
        RecordError::Unwritable(path, error) => CommandError::Unwritable {
            path: path.display().to_string(),
            message: error.text(),
        },
    }
}

/// Whether the result of a call that ended with `exit_code` is kept: a retryable one, 3, 4 or
/// 7, is not, so that a retry runs the command again (MG-REQ-1313.3). Nor is a refused
/// confirmation, which the caller knows from its codes.
pub(crate) fn is_kept(exit_code: u8) -> bool {
    !matches!(exit_code, 3 | 4 | exit::CANCELLED)
}

/// The folder of the records: in the work folder of the project, or in that of the current
/// directory when there is no project yet, as for `init`.
fn folder(ports: &Ports<'_>) -> Result<PathBuf, CommandError> {
    let root = match project::find(ports.environment, ports.files) {
        Ok(root) => root,
        Err(CommandError::ProjectNotFound { .. }) => ports
            .environment
            .current_dir()
            .map_err(|error| CommandError::Unreadable(error.text()))?,
        Err(error) => return Err(error),
    };
    Ok(project::work_of(ports.environment, ports.files, &root)?.join(FOLDER))
}
