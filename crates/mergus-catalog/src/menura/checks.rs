//! The `checks` of a `catalog_state`: the integrity checks that ran on the published version.
//! A check that could not run is not listed (MG-REQ-0235).

use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_contracts::names::catalog::{SOURCE, VERSION};
use serde_json::{Value, json};

use super::error::DocumentError;
use super::schema::token;
use crate::layout::DocumentId;

/// The key of the list of checks.
const CHECKS: &str = "checks";

/// The key of the relation a check verifies.
const TARGET: &str = "target";

/// The key of the kind of a check.
const CHECK: &str = "check";

/// The key of the hash of a check's definition.
const DEFINITION_HASH: &str = "definition_hash";

/// The key of a check's status.
const STATUS: &str = "status";

/// The key of the versions a check read.
const VERIFIED: &str = "verified";

/// One integrity check that ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckState<'a> {
    /// The relation it verifies.
    pub target: &'a str,
    /// Its kind, such as `key_uniqueness`; never `summary`.
    pub check: &'a str,
    /// The hash of its definition.
    pub definition_hash: &'a str,
    /// Whether it returned no row: `passed`, else `failed`.
    pub passed: bool,
    /// The logical names of the tables it read.
    pub sources: &'a [String],
}

/// Adds to `state`, the `catalog_state` document `id` of the manifest tables `tables`, the
/// `checks` that ran, in order: each with its `status`, and in `verified` each source at the
/// version its table is published at, whose snapshot is the table's `data_token`. Checks that
/// could not run are not given, so they are omitted (MG-REQ-0235).
///
/// # Errors
///
/// Fails with [`DocumentError::MissingToken`] when a source is not a table of `tables` or
/// its table has no `data_token`.
pub fn add_checks(
    state: &mut Value,
    id: &DocumentId,
    tables: &[Table],
    checks: &[CheckState<'_>],
) -> Result<(), DocumentError> {
    let entries = checks
        .iter()
        .map(|check| entry(id, tables, check))
        .collect::<Result<Vec<Value>, DocumentError>>()?;
    if let Some(object) = state.as_object_mut() {
        object.insert(CHECKS.to_owned(), Value::Array(entries));
    }
    Ok(())
}

fn entry(
    id: &DocumentId,
    tables: &[Table],
    check: &CheckState<'_>,
) -> Result<Value, DocumentError> {
    let verified = check
        .sources
        .iter()
        .map(|source| {
            let data_token = tables
                .iter()
                .find(|table| table.name == *source)
                .and_then(|table| table.data_token.as_deref())
                .ok_or_else(|| DocumentError::MissingToken {
                    relation: source.clone(),
                })?;
            Ok(json!({SOURCE: source, VERSION: token(&id.origin, data_token)}))
        })
        .collect::<Result<Vec<Value>, DocumentError>>()?;
    Ok(json!({
        TARGET: check.target,
        CHECK: check.check,
        DEFINITION_HASH: check.definition_hash,
        STATUS: if check.passed { "passed" } else { "failed" },
        VERIFIED: verified,
    }))
}
