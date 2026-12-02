//! The evidence of a `catalog_state`: never published when Mergus cannot guarantee it
//! describes what the executor reads (MG-REQ-0903), and withdrawn for an A-ext table whose
//! pinned version no longer exists (MG-REQ-0912).

use std::collections::BTreeSet;

use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_events_v1::MergusEventsSeverity;
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use mergus_contracts::names::catalog::{
    DOCUMENT_ID, ORIGIN, PERIOD, RELATIONS, SNAPSHOT, SOURCE, VERSION,
};
use serde_json::Value;

use super::error::{PublicationStep, PublishError};
use super::stage::PublicationChecks;

/// The code of an A-ext table whose pinned version no longer exists: a warning, exit code 0,
/// until the incident contract exists (MG-REQ-0912.1).
pub const VERSION_MISSING: &str = "MG-0901";

/// The key of the list of checks of a `catalog_state`.
const CHECKS: &str = "checks";

/// The key of the relation a check verifies.
const TARGET: &str = "target";

/// The key of the versions a check read.
const VERIFIED: &str = "verified";

/// An A-ext table whose pinned version no longer exists: its evidence is withdrawn from
/// `catalog_state` and the publication goes on (MG-REQ-0912).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingVersion {
    /// The logical name of the table.
    pub table: String,
    /// The version the manifest pins.
    pub version: String,
}

impl MissingVersion {
    /// Its code, [`VERSION_MISSING`].
    #[must_use]
    pub fn code(&self) -> &'static str {
        VERSION_MISSING
    }

    /// The severity of its `diagnostic` event: a warning, which does not change the exit
    /// code (MG-REQ-0912.1).
    #[must_use]
    pub fn severity(&self) -> MergusEventsSeverity {
        MergusEventsSeverity::Warning
    }

    /// Its message, naming the table and the missing version.
    #[must_use]
    pub fn message(&self) -> String {
        format!(
            "the pinned version `{}` of the A-ext table `{}` no longer exists; its evidence is \
             withdrawn from catalog_state and the rest publishes",
            self.version, self.table
        )
    }
}

/// Checks, through `checks`, that the version each A-ext table of `tables` is pinned at still
/// exists (MG-REQ-0912), and returns those that do not.
pub(super) fn check_external(
    checks: &mut dyn PublicationChecks,
    tables: &[Table],
) -> Result<Vec<MissingVersion>, PublishError> {
    let mut missing = Vec::new();
    for table in tables
        .iter()
        .filter(|table| table.level == TableLevel::AExt)
    {
        let exists = checks
            .version_exists(table)
            .map_err(|failure| PublishError::Check {
                step: PublicationStep::Tokens,
                failure,
            })?;
        if !exists {
            missing.push(MissingVersion {
                table: table.name.clone(),
                version: table.data_version.clone().unwrap_or_default(),
            });
        }
    }
    Ok(missing)
}

/// Withdraws from the `catalog_state` `state` the evidence Mergus cannot vouch for
/// (MG-REQ-0903): the relations of `withdrawn`, and those of a table of `tables` given at a
/// version other than its `data_token`, the version the executor reads; then every check
/// that verifies a withdrawn relation, targets one, or read a table of `tables` at another
/// version. Returns the new bytes, or `None` when nothing was withdrawn.
///
/// # Errors
///
/// Fails with [`PublishError::InvalidDocument`] when `state` is not a JSON document.
pub(super) fn withdraw(
    state: &[u8],
    tables: &[Table],
    withdrawn: &BTreeSet<&str>,
) -> Result<Option<Vec<u8>>, PublishError> {
    let mut document: Value =
        serde_json::from_slice(state).map_err(|error| PublishError::InvalidDocument {
            reason: format!("the catalog_state is not JSON: {error}"),
        })?;
    let reads = Reads {
        origin: document
            .get(DOCUMENT_ID)
            .and_then(|id| id.get(ORIGIN))
            .cloned(),
        tables,
    };
    let mut dropped: BTreeSet<String> = withdrawn.iter().map(|name| (*name).to_owned()).collect();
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
    Ok(changed.then(|| canonical_json(&document).into_bytes()))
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
