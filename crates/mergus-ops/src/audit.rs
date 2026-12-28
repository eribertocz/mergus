//! The audit log: `audit.jsonl` in the ops directory, append-only and hash-chained, never
//! loaded into the ops tables and never expired (MG-REQ-1054.1, MG-REQ-1055.1).

use std::path::Path;
use std::time::Duration;

use mergus_contracts::{Told, canonical_json, text};
use mergus_ports::{Clock, FileSystem, Timestamp};
use mergus_security::{PREVIOUS, SEQUENCE, Witness};
use serde_json::{Map, Value, json};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::time::rfc3339;

mod tail;

/// One audited action, as it ends (MG-REQ-1055.1). It holds no secret and no row value.
#[derive(Clone, Copy, Debug)]
pub struct AuditEntry<'a> {
    /// When the action ended.
    pub time: Timestamp,
    /// The command, such as `run`.
    pub action: &'a str,
    /// The run of the action.
    pub run_id: &'a str,
    /// The environment it worked on.
    pub environment: &'a str,
    /// Who: the trusted actor of MG-REQ-1108, `None` when there is none.
    pub actor: Option<&'a Value>,
    /// From where: the host name the operating system reports, `None` when it reports none.
    pub host: Option<&'a str>,
    /// The exit code of the action.
    pub exit_code: u8,
}

impl AuditEntry<'_> {
    /// The members of the entry, without `sequence` and `previous`. An absent actor or host
    /// is no member.
    fn members(&self) -> Map<String, Value> {
        let mut members = Map::new();
        members.insert("time".to_owned(), json!(rfc3339(self.time)));
        members.insert("action".to_owned(), json!(self.action));
        members.insert("run_id".to_owned(), json!(self.run_id));
        members.insert("environment".to_owned(), json!(self.environment));
        if let Some(actor) = self.actor {
            members.insert("actor".to_owned(), actor.clone());
        }
        if let Some(host) = self.host {
            members.insert("host".to_owned(), json!(host));
        }
        members.insert("exit_code".to_owned(), json!(self.exit_code));
        members
    }
}

/// Appends `entry` to the audit log of `settings`, creating it when it is missing: one line,
/// the canonical JSON of the entry with the `sequence` and `previous` that follow the last line
/// (MG-REQ-1054.2). Only the end of the log is read and only the line is written, whatever the
/// size of the log (MG-REQ-1355.3), under the lock of the log. A last line that an earlier
/// write left cut is dropped: its entry was never whole. While another command holds the lock,
/// it waits on `clock` and tries again until the lock is free: no entry is dropped. The line
/// is checked by `witness` first (MG-REQ-0145).
///
/// # Errors
///
/// Fails with [`OpsError::SecretLeak`] when the line holds a secret value the process read,
/// and nothing is written; with [`OpsError::File`] when the log or its lock cannot be read,
/// opened or written.
pub fn append_audit(
    files: &dyn FileSystem,
    settings: &OpsSettings,
    entry: &AuditEntry<'_>,
    witness: Option<&Witness>,
    clock: &dyn Clock,
) -> Result<(), OpsError> {
    let path = settings.audit();
    let failed = |path: &Path| {
        let path = path.display().to_string();
        move |source| OpsError::File { path, source }
    };
    files
        .create_dir_all(&settings.dir)
        .map_err(failed(&settings.dir))?;
    let lock = settings.dir.join(LOCK);
    let _held = loop {
        match files.lock(&lock).map_err(failed(&lock))? {
            Some(held) => break held,
            None => clock.sleep(LOCK_PAUSE),
        }
    };
    let end = tail::end(files, &path).map_err(failed(&path))?;
    let (sequence, previous) = end.next;
    let mut members = entry.members();
    members.insert(SEQUENCE.to_owned(), json!(sequence));
    members.insert(PREVIOUS.to_owned(), json!(previous));
    let line = canonical_json(&Value::Object(members));
    if let Some(witness) = witness {
        let output = text!("ops-the-audit-log", path = path.display());
        witness
            .check(&output, line.as_bytes())
            .map_err(|leak| OpsError::SecretLeak(leak.text()))?;
    }
    let feed = if end.fed { "" } else { "\n" };
    let added = format!("{feed}{line}\n");
    files
        .append(&path, end.length, added.as_bytes())
        .map_err(failed(&path))
}

/// How long an append waits before it tries the lock of the log again.
const LOCK_PAUSE: Duration = Duration::from_millis(10);

/// The lock file of the audit log, in the ops directory.
const LOCK: &str = ".audit.jsonl.lock";
