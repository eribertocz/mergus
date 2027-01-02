//! The evidence of a `catalog_state`: never published when Mergus cannot guarantee it
//! describes what the executor reads (MG-REQ-0903).

use std::collections::BTreeSet;

use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_contracts::names::catalog::{
    DOCUMENT_ID, ORIGIN, PERIOD, RELATIONS, SNAPSHOT, SOURCE, VERSION,
};
use mergus_contracts::{canonical_json, text};
use serde_json::Value;

use super::error::PublishError;

/// The key of the list of checks of a `catalog_state`.
const CHECKS: &str = "checks";

/// The key of the relation a check verifies.
const TARGET: &str = "target";

/// The key of the versions a check read.
const VERIFIED: &str = "verified";

/// The bytes of a `catalog_state`, with the names of the relations withdrawn from it.
pub(super) type Withdrawn = (Vec<u8>, BTreeSet<String>);

/// Withdraws from the `catalog_state` `state` the evidence Mergus cannot vouch for
/// (MG-REQ-0903): the relations of a table of `tables` given at a version other than its
/// `data_token`, the version the executor reads; then every check that verifies a withdrawn
/// relation, targets one, or read a table of `tables` at another version. Returns the new bytes with
/// the names of the relations withdrawn, or `None` when nothing was.
///
/// # Errors
///
/// Fails with [`PublishError::InvalidDocument`] when `state` is not a JSON document.
pub(super) fn withdraw(state: &[u8], tables: &[Table]) -> Result<Option<Withdrawn>, PublishError> {
    let mut document: Value =
        serde_json::from_slice(state).map_err(|error| PublishError::InvalidDocument {
            reason: text!("publish-state-not-json", error),
        })?;
    let reads = Reads {
        origin: document
            .get(DOCUMENT_ID)
            .and_then(|id| id.get(ORIGIN))
            .cloned(),
        tables,
    };
    let mut dropped: BTreeSet<String> = BTreeSet::new();
    let mut changed = false;
    if let Some(relations) = document.get_mut(RELATIONS).and_then(Value::as_array_mut) {
        relations.retain(|relation| {
            let name = text(relation, SOURCE);
            let keep = !dropped.contains(name) && reads.holds(relation);
            if !keep {
                dropped.insert(name.to_owned());
                changed = true;
            }
            keep
        });
    }
    if let Some(checks) = document.get_mut(CHECKS).and_then(Value::as_array_mut) {
        checks.retain(|check| {
            let verified = check.get(VERIFIED).and_then(Value::as_array);
            let keep = !dropped.contains(text(check, TARGET))
                && verified.into_iter().flatten().all(|entry| {
                    !dropped.contains(text(entry, SOURCE))
                        && (entry.get(PERIOD).is_some() || reads.holds(entry))
                });
            changed |= !keep;
            keep
        });
    }
    Ok(changed.then(|| (canonical_json(&document).into_bytes(), dropped)))
}

/// What the manifest makes the executor read.
struct Reads<'a> {
    /// The origin of the state's tokens.
    origin: Option<Value>,
    /// The manifest's tables.
    tables: &'a [Table],
}

impl Reads<'_> {
    /// Whether the `version` of `entry`, a relation or a verified source, is the one the
    /// executor reads: true when it names no table of the manifest or carries no `version`.
    fn holds(&self, entry: &Value) -> bool {
        let name = text(entry, SOURCE);
        let Some(table) = self.tables.iter().find(|table| table.name == name) else {
            return true;
        };
        let Some(version) = entry.get(VERSION) else {
            return true;
        };
        let snapshot = version.get(SNAPSHOT).and_then(Value::as_str);
        !table.live
            && version.get(ORIGIN) == self.origin.as_ref()
            && snapshot.is_some()
            && snapshot == table.data_token.as_deref()
    }
}

/// The string member `key` of `value`, empty when absent.
fn text<'v>(value: &'v Value, key: &str) -> &'v str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use mergus_contracts::generated::mergus_manifest_v1::Table;
    use serde_json::{Value, json};

    use super::withdraw;

    /// The entry of `name`, whose data last changed at the version `token`.
    fn table(name: &str, token: &str) -> Table {
        serde_json::from_value(json!({
            "name": name, "physical": name, "level": "B", "engine": "ducklake",
            "location": "/gold", "encrypted": false, "live": false, "freshness": {},
            "data_token": token,
            "pin": {"kind": "ducklake_snapshot", "snapshot_id": "9"},
            "quality": {"status": "passed", "passed": 0, "warned": 0, "failed": 0},
            "health": {"status": "healthy"},
        }))
        .unwrap()
    }

    /// A state that gives `sales` and `stock` at the version 7, with a check of each and one of
    /// `shops` that read `stock`.
    fn state() -> Vec<u8> {
        let read =
            |name: &str| json!({"source": name, "version": {"origin": "o", "snapshot": "7"}});
        let check =
            |target: &str, source: &str| json!({"target": target, "verified": [read(source)]});
        let state = json!({
            "document_id": {"origin": "o", "snapshot": "9"},
            "relations": [read("sales"), read("stock")],
            "checks": [check("sales", "sales"), check("stock", "stock"), check("shops", "stock")],
        });
        serde_json::to_vec(&state).unwrap()
    }

    #[test]
    fn mg_req_0903_only_the_evidence_of_another_version_is_withdrawn() {
        let same = [table("sales", "7"), table("stock", "7")];
        assert!(withdraw(&state(), &same).unwrap().is_none());

        let moved = [table("sales", "7"), table("stock", "8")];
        let (left, withdrawn) = withdraw(&state(), &moved).unwrap().unwrap();
        assert_eq!(withdrawn, BTreeSet::from(["stock".to_owned()]));
        let left: Value = serde_json::from_slice(&left).unwrap();
        let names = |list: &str, key: &str| -> Vec<String> {
            let entries = left[list].as_array().unwrap().iter();
            entries
                .map(|entry| entry[key].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(names("relations", "source"), ["sales"]);
        assert_eq!(names("checks", "target"), ["sales"]);
    }
}
