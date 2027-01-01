//! MG-REQ-1054.1, MG-REQ-1054.2, MG-REQ-1055.1: the audit log, appended one hash-chained
//! entry at a time.

use crate::common::{FILES, database, file, settings, temp_root};
use mergus_contracts::canonical_json;
use mergus_ops::{AuditEntry, OpsError, append_audit, audit_log};
use mergus_ports::{FileSystem, Keychain, Timestamp};
use mergus_security::{FIRST_PREVIOUS, KEYCHAIN_SERVICE, line_hash, verify_audit};
use mergus_sim::{ClockFaults, SimClock, SimKeychain};
use serde_json::{Value, json};

#[cfg(test)]
/// 2026-11-22T23:15:14Z.
const NOW: i128 = 1_795_389_314_000_000_000;

#[cfg(test)]
/// No change that a person accepted.
static NONE: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();

#[cfg(test)]
/// An entry of `action` that ended with exit `code`.
pub fn entry<'a>(
    action: &'a str,
    host: Option<&'a str>,
    actor: Option<&'a Value>,
) -> AuditEntry<'a> {
    AuditEntry {
        accepted: &NONE,
        time: Timestamp::from_unix_nanos(NOW),
        action,
        run_id: "4bf92f3577b34da6a3ce929d0e0e4736",
        environment: "prod",
        actor,
        host,
        exit_code: 0,
        without: None,
    }
}

#[test]
fn mg_req_1054_audit_log_is_chained_canonical_json() {
    let root = temp_root("audit");
    let (settings, database) = (settings(&root), database());
    let clock = clock();
    let append =
        |entry: &AuditEntry<'_>| append_audit((&database, &FILES, &clock), &settings, entry, None);
    let text = || audit_log(&database, &FILES, &settings).unwrap();
    assert_eq!(text(), "", "there is none yet");
    assert!(!FILES.exists(file(&settings)).unwrap(), "it is not made");
    let actor = json!({"id": "ana", "kind": "person"});
    append(&entry("run", Some("build-host"), Some(&actor))).unwrap();
    append(&entry("backfill", None, None)).unwrap();

    let text = text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    let first: Value = serde_json::from_str(lines[0]).unwrap();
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
    let second: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(second["sequence"], 2);
    assert_eq!(second["previous"], line_hash(lines[0]).as_str());
    assert!(second.get("host").is_none(), "an unknown host is absent");
    assert!(second.get("actor").is_none() && second.get("identity").is_none());

    let check = verify_audit(&text);
    assert_eq!(check.entries, 2);
    assert!(check.findings.is_empty(), "{check:?}");
}

#[test]
fn mg_req_0145_audit_entry_never_holds_a_secret() {
    let root = temp_root("audit-secret");
    let (settings, database) = (settings(&root), database());
    let witness = mergus_security::Witness::new();
    let keychain = SimKeychain::with_entries([(KEYCHAIN_SERVICE, "shop", "hunter2-hunter2")]);
    let read = witness.keychain(&keychain).get(KEYCHAIN_SERVICE, "shop");
    assert_eq!(read.unwrap().as_deref(), Some("hunter2-hunter2"));
    let error = append_audit(
        (&database, &FILES, &clock()),
        &settings,
        &entry("run", Some("hunter2-hunter2"), None),
        Some(&witness),
    )
    .unwrap_err();
    assert!(matches!(error, OpsError::SecretLeak(_)), "{error}");
    let place = file(&settings).display().to_string();
    assert!(error.to_string().contains(&place), "{error}");
    assert_eq!(audit_log(&database, &FILES, &settings).unwrap(), "");
}

#[cfg(test)]
/// A clock that never waits.
pub fn clock() -> SimClock {
    SimClock::new(1, Timestamp::from_unix_nanos(NOW), ClockFaults::default())
}
