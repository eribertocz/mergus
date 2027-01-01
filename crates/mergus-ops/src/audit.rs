//! The audit log, the table `audit_log` of operations: append-only, hash-chained line by line and
//! never expired (MG-REQ-0536.2, MG-REQ-1054.1, MG-REQ-1055.1).

use std::collections::BTreeMap;

use mergus_contracts::{Told, canonical_json, text};
use mergus_ports::{Clock, Database, FileSystem, SqlText, SqlValue, Timestamp, sql};
use mergus_security::{FIRST_PREVIOUS, PREVIOUS, SEQUENCE, Witness, link_after};
use serde_json::{Map, Value, json};

use crate::apart::Former;
use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::store::OpsStore;
use crate::tables::AUDIT_LOG;
use crate::time::rfc3339;

/// The last line of the log, found by its key whatever the size of the log (MG-REQ-1355.3).
const LAST_OF_SQLITE: SqlText = sql!(
    "SELECT CAST(line_number AS VARCHAR) || ' ' || line FROM sqlite_query('operations', \
     'SELECT line_number, line FROM audit_log ORDER BY line_number DESC LIMIT 1')"
);
const LAST_OF_POSTGRES: SqlText = sql!(
    "SELECT CAST(line_number AS VARCHAR) || ' ' || line FROM postgres_query('operations', \
     'SELECT line_number, line FROM operations.audit_log ORDER BY line_number DESC LIMIT 1')"
);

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
    /// The tables of raw that a person went on without (MG-REQ-0755.5), sorted, and why, when it
    /// was given.
    pub without: Option<(&'a [String], Option<&'a str>)>,
    /// The changes that a person accepted although they break who reads each table, by table
    /// (MG-REQ-0668.2).
    pub accepted: &'a BTreeMap<String, Vec<String>>,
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
        if let Some((tables, reason)) = self.without {
            members.insert("without".to_owned(), json!(tables));
            if let Some(reason) = reason {
                members.insert("reason".to_owned(), json!(reason));
            }
        }
        if !self.accepted.is_empty() {
            members.insert("accepted".to_owned(), json!(self.accepted));
        }
        members
    }
}

/// Appends `entry` to the audit log of the operations of `settings`: one line, the canonical JSON
/// of the entry with the `sequence` and `previous` that follow the last line (MG-REQ-1054.2). Only
/// the last line is read and only the new one is written (MG-REQ-1355.3). When another command
/// appends at the same time, it follows that line: no entry is dropped. The line is checked by
/// `witness` first (MG-REQ-0145).
///
/// # Errors
///
/// Fails with [`OpsError::SecretLeak`] when the line holds a secret value the process read, and
/// nothing is written; with the error of [`OpsStore::open`] or [`OpsError::Database`] when
/// operations cannot be opened, read or written.
pub fn append_audit(
    (database, files, clock): (&dyn Database, &dyn FileSystem, &dyn Clock),
    settings: &OpsSettings,
    entry: &AuditEntry<'_>,
    witness: Option<&Witness>,
) -> Result<(), OpsError> {
    let mut store = OpsStore::open(database, files, settings, clock)?;
    let members = entry.members();
    store.transaction(|store| append(store, &members, witness))
}

/// Appends the line with `members` inside the transaction of `store`.
fn append(
    store: &mut OpsStore,
    members: &Map<String, Value>,
    witness: Option<&Witness>,
) -> Result<(), OpsError> {
    let (number, (sequence, previous)) = match last_line(store)? {
        Some((number, line)) => {
            let counted = u64::try_from(number).unwrap_or_default();
            (number.saturating_add(1), link_after(&line, counted))
        }
        None => (1, (1, FIRST_PREVIOUS.to_owned())),
    };
    let mut members = members.clone();
    members.insert(SEQUENCE.to_owned(), json!(sequence));
    members.insert(PREVIOUS.to_owned(), json!(previous));
    let line = canonical_json(&Value::Object(members));
    if let Some(witness) = witness {
        let output = text!("ops-the-audit-log", path = store.name());
        witness
            .check(&output, line.as_bytes())
            .map_err(|leak| OpsError::SecretLeak(leak.text()))?;
    }
    let insert = sql!(
        "INSERT INTO {log} VALUES (?, ?)",
        log = store.table(&AUDIT_LOG)
    );
    let row = [SqlValue::Integer(number), SqlValue::Text(line)];
    store.execute(&insert, &row).map(|_| ())
}

/// Writes the first line of a new audit log, which names `former`, the operations it follows
/// (MG-REQ-0536.4).
pub(crate) fn begin_after(
    store: &mut OpsStore,
    former: &Former,
    clock: &dyn Clock,
) -> Result<(), OpsError> {
    let mut members = Map::new();
    members.insert("time".to_owned(), json!(rfc3339(clock.now())));
    members.insert("action".to_owned(), json!("operations_replaced"));
    members.insert("former_state_version".to_owned(), json!(former.version));
    members.insert("former_last_line".to_owned(), json!(former.last));
    append(store, &members, None)
}

/// The number and the text of the last line of the audit log.
pub(crate) fn last_line(store: &mut OpsStore) -> Result<Option<(i64, String)>, OpsError> {
    let last = if store.in_postgres() {
        LAST_OF_POSTGRES
    } else {
        LAST_OF_SQLITE
    };
    let found = store.texts(&last, &[])?;
    Ok(found.first().and_then(|row| {
        let (number, line) = row.split_once(' ')?;
        Some((number.parse().ok()?, line.to_owned()))
    }))
}

/// The text of the audit log of the operations of `settings`, one line for each entry; empty when
/// there is none.
///
/// # Errors
///
/// Fails when operations cannot be opened or read.
pub fn audit_log(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
) -> Result<String, OpsError> {
    let Some(mut store) = OpsStore::read(database, files, settings)? else {
        return Ok(String::new());
    };
    let lines = sql!("SELECT line || chr(10) FROM audit_log ORDER BY line_number");
    Ok(store.texts(&lines, &[])?.concat())
}

/// The runs that ended after the line `after` of the audit log, and the number of its last line.
///
/// # Errors
///
/// Fails when operations cannot be read.
pub(crate) fn runs_after(store: &mut OpsStore, after: i64) -> Result<(Vec<String>, i64), OpsError> {
    let last = last_line(store)?.map_or(0, |(number, _)| number);
    if last <= after {
        return Ok((Vec::new(), last));
    }
    let lines = sql!(
        "SELECT line FROM audit_log WHERE line_number > ? AND line_number <= ? ORDER BY line_number"
    );
    let range = [SqlValue::Integer(after), SqlValue::Integer(last)];
    let entries = store.texts(&lines, &range)?;
    let runs = entries.iter().filter_map(|line| {
        let entry: Value = serde_json::from_str(line).ok()?;
        entry["run_id"].as_str().map(str::to_owned)
    });
    Ok((runs.collect(), last))
}
