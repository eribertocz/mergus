//! The check of the live relations before publication (MG-REQ-0219).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_contracts::names::catalog::{RELATIONS, SOURCE};
use serde_json::Value;

use super::error::DocumentError;

/// Checks, against `tables`, those of the manifest, that every relation of the `catalog_schema`
/// `schema` that is missing from the `catalog_state` `state` is `live`, and that every relation
/// that is not `live` is listed (MG-REQ-0219). A relation is the table whose `name` is its
/// `source` (MG-REQ-0219.1). Each one of `withdrawn`, a summary omitted from the state
/// (MG-REQ-0237.10), must be missing from `state` though it is not `live` (MG-REQ-0219.3).
///
/// # Errors
///
/// Fails with `MG-0208`, naming the first relation in schema order that breaks the rule:
/// [`DocumentError::UnknownRelation`] when it has no table, [`DocumentError::LiveMismatch`] when
/// it is listed and live, or missing and not live, and [`DocumentError::WithdrawnListed`] when a
/// withdrawn one is listed.
pub fn check_live_relations(
    schema: &Value,
    state: &Value,
    tables: &[Table],
    withdrawn: &BTreeSet<String>,
) -> Result<(), DocumentError> {
    let tables: BTreeMap<&str, bool> = tables
        .iter()
        .map(|table| (table.name.as_str(), table.live))
        .collect();
    let listed: BTreeSet<&str> = sources(state).collect();
    for relation in sources(schema) {
        let Some(&is_live) = tables.get(relation) else {
            return Err(DocumentError::UnknownRelation {
                relation: relation.to_owned(),
            });
        };
        if withdrawn.contains(relation) {
            if listed.contains(relation) {
                return Err(DocumentError::WithdrawnListed {
                    relation: relation.to_owned(),
                });
            }
            continue;
        }
        if is_live == listed.contains(relation) {
            return Err(DocumentError::LiveMismatch {
                relation: relation.to_owned(),
                live: is_live,
            });
        }
    }
    Ok(())
}

/// The `source` of each relation of a catalog document, in order.
fn sources(document: &Value) -> impl Iterator<Item = &str> {
    document
        .get(RELATIONS)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|relation| relation.get(SOURCE).and_then(Value::as_str))
}
