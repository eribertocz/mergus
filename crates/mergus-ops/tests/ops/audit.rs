//! MG-REQ-1054.1, MG-REQ-1054.2, MG-REQ-1055.1: the audit log, appended one hash-chained
//! entry at a time.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use mergus_contracts::canonical_json;
use mergus_ops::{AuditEntry, OpsError, OpsSettings, append_audit};
use mergus_ports::{Clock, FileLock, FileSystem, Keychain, MonotonicTime, Timestamp};
use mergus_security::{FIRST_PREVIOUS, KEYCHAIN_SERVICE, line_hash, verify_audit};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimKeychain};
use serde_json::{Value, json};

#[cfg(test)]
/// 2026-11-22T23:15:14Z.
const NOW: i128 = 1_795_389_314_000_000_000;

#[cfg(test)]
/// An entry of `action` that ended with exit `code`.
pub fn entry<'a>(
    action: &'a str,
    host: Option<&'a str>,
    actor: Option<&'a Value>,
) -> AuditEntry<'a> {
    AuditEntry {
        time: Timestamp::from_unix_nanos(NOW),
        action,
        run_id: "4bf92f3577b34da6a3ce929d0e0e4736",
        environment: "prod",
        actor,
        host,
        exit_code: 0,
    }
}

#[cfg(test)]
fn lines(files: &SimFileSystem, settings: &OpsSettings) -> Vec<String> {
    let bytes = files.read(&settings.audit()).unwrap();
    String::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn mg_req_1054_audit_log_is_chained_canonical_json() {
    let files = SimFileSystem::new();
    let settings = OpsSettings::of_project(Path::new("/project"), None);
    assert_eq!(
        settings.audit(),
        Path::new("/project/.mergus/ops/audit.jsonl")
    );
    let actor = json!({"id": "ana", "kind": "person"});
    let first = entry("run", Some("build-host"), Some(&actor));
    append_audit(&files, &settings, &first, None, &clock()).unwrap();
    let second = entry("backfill", None, None);
    append_audit(&files, &settings, &second, None, &clock()).unwrap();

    let lines = lines(&files, &settings);
    assert_eq!(lines.len(), 2);
    let first: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(lines[0], canonical_json(&first));
    assert_eq!(
        first,
        json!({
            "sequence": 1,
            "previous": FIRST_PREVIOUS,
            "time": "2026-11-22T23:15:14.000Z",
            "action": "run",
            "run_id": "4bf92f3577b34da6a3ce929d0e0e4736",
            "environment": "prod",
            "actor": {"id": "ana", "kind": "person"},
            "host": "build-host",
            "exit_code": 0,
        })
    );
    let second: Value = serde_json::from_str(&lines[1]).unwrap();
    assert_eq!(second["sequence"], 2);
    assert_eq!(second["previous"], line_hash(&lines[0]).as_str());
    assert!(second.get("host").is_none(), "an unknown host is absent");
    assert!(second.get("actor").is_none() && second.get("identity").is_none());

    let text = String::from_utf8(files.read(&settings.audit()).unwrap()).unwrap();
    let check = verify_audit(&text);
    assert_eq!(check.entries, 2);
    assert!(check.findings.is_empty(), "{check:?}");
    // Only the log is left in the ops directory, besides its lock.
    assert!(
        !files
            .exists(&settings.dir.join(".audit.jsonl.tmp"))
            .unwrap()
    );
}

#[test]
fn mg_req_0145_audit_entry_never_holds_a_secret() {
    let files = SimFileSystem::new();
    let settings = OpsSettings::of_project(Path::new("/project"), None);
    let witness = mergus_security::Witness::new();
    let keychain = SimKeychain::with_entries([(KEYCHAIN_SERVICE, "shop", "hunter2-hunter2")]);
    let read = witness.keychain(&keychain).get(KEYCHAIN_SERVICE, "shop");
    assert_eq!(read.unwrap().as_deref(), Some("hunter2-hunter2"));
    let error = append_audit(
        &files,
        &settings,
        &entry("run", Some("hunter2-hunter2"), None),
        Some(&witness),
        &clock(),
    )
    .unwrap_err();
    assert!(matches!(error, OpsError::SecretLeak(_)), "{error}");
    assert!(!files.exists(&settings.audit()).unwrap());
}

#[cfg(test)]
/// A clock that never waits.
pub fn clock() -> SimClock {
    SimClock::new(1, Timestamp::from_unix_nanos(NOW), ClockFaults::default())
}

#[cfg(test)]
/// A clock whose first wait releases a lock another command held, and counts the waits.
struct Releasing {
    held: Mutex<Option<FileLock>>,
    waits: Mutex<u32>,
}

#[cfg(test)]
impl Clock for Releasing {
    fn now(&self) -> Timestamp {
        Timestamp::from_unix_nanos(NOW)
    }

    fn monotonic(&self) -> MonotonicTime {
        MonotonicTime::from_elapsed(Duration::ZERO)
    }

    fn sleep(&self, _: Duration) {
        *self.waits.lock().unwrap() += 1;
        self.held.lock().unwrap().take();
    }
}

#[test]
fn mg_req_1055_append_waits_for_a_held_lock() {
    let files = SimFileSystem::new();
    let settings = OpsSettings::of_project(Path::new("/project"), None);
    append_audit(&files, &settings, &entry("run", None, None), None, &clock()).unwrap();
    // Another command holds the lock of the log.
    let held = files.lock(&settings.dir.join(".audit.jsonl.lock")).unwrap();
    assert!(held.is_some());
    let releasing = Releasing {
        held: Mutex::new(held),
        waits: Mutex::new(0),
    };
    let backfill = entry("backfill", None, None);
    append_audit(&files, &settings, &backfill, None, &releasing).unwrap();
    assert_eq!(
        *releasing.waits.lock().unwrap(),
        1,
        "it waited for the lock"
    );
    let lines = lines(&files, &settings);
    assert_eq!(lines.len(), 2, "no entry is dropped");
    let text = String::from_utf8(files.read(&settings.audit()).unwrap()).unwrap();
    assert!(verify_audit(&text).findings.is_empty());
}
