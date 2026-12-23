//! Change classification (MG-REQ-1204): the code a model's hashes take, so that a change of
//! form only of a `.sql` model rebuilds nothing, and the class of every other change, from
//! what the consumers of its table see.

use std::collections::BTreeMap;

use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_contracts::names::catalog::{COLUMNS, LOGICAL_TYPE, NAME, NULLABLE, RELATIONS, SOURCE};
use mergus_plan::{lf_text, sql_code};
use mergus_ports::{PortError, SqlParser};
use serde_json::Value;

/// The class of a change of a model, from what the consumers of its table see
/// (MG-REQ-1204.3). It does not say what is rebuilt (MG-REQ-1204.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChangeClass {
    /// Every column of the older table is still there, with the same logical type, and none
    /// became nullable.
    Compatible,
    /// A column of the older table is missing, changed logical type, or became nullable.
    Breaking,
}

/// The tables of one manifest and its `catalog_schema` document.
#[derive(Clone, Copy, Debug)]
pub struct ManifestSchema<'a> {
    /// The tables of the manifest.
    pub tables: &'a [Table],
    /// The `catalog_schema` document the manifest names.
    pub schema: &'a Value,
}

/// The code the fingerprint and the definition hash of the model at `path` take, `text`
/// being its file (MG-REQ-0743, MG-REQ-1201.1): for a `.sql` model the [`sql_code`] of the
/// tree `parser` returns for it (MG-REQ-1204.1), for a `.py` model `text` with CRLF turned
/// into LF (MG-REQ-1204.2).
///
/// # Errors
///
/// Fails when the parser fails, or returns a tree that is not JSON.
pub fn model_code(parser: &dyn SqlParser, path: &str, text: &str) -> Result<String, PortError> {
    if !path.ends_with(".sql") {
        return Ok(lf_text(text));
    }
    let tree = parser.parse(text)?;
    let tree: Value = serde_json::from_str(&tree).map_err(|error| {
        PortError::Failed(format!(
            "the SQL parser returned a tree that is not JSON: {error}"
        ))
    })?;
    Ok(sql_code(&tree))
}

/// The class of each table, by name, whose `definition` differs between `older` and `newer`
/// (MG-REQ-1204.3); a table in only one of them is not classified.
#[must_use]
pub fn change_classes(
    older: ManifestSchema<'_>,
    newer: ManifestSchema<'_>,
) -> BTreeMap<String, ChangeClass> {
    newer
        .tables
        .iter()
        .filter_map(|table| {
            let before = older.tables.iter().find(|old| old.name == table.name)?;
            (before.definition != table.definition).then(|| {
                let class = classify(
                    &columns(older.schema, &table.name),
                    &columns(newer.schema, &table.name),
                );
                (table.name.clone(), class)
            })
        })
        .collect()
}

/// `Breaking` when a column of `older` is missing from `newer`, changed logical type, or
/// became nullable; `Compatible` otherwise.
fn classify(older: &[&Value], newer: &[&Value]) -> ChangeClass {
    let kept = |column: &&Value| {
        newer
            .iter()
            .find(|new| new.get(NAME) == column.get(NAME))
            .is_some_and(|new| {
                new.get(LOGICAL_TYPE) == column.get(LOGICAL_TYPE)
                    && !(nullable(new) && !nullable(column))
            })
    };
    if older.iter().all(kept) {
        ChangeClass::Compatible
    } else {
        ChangeClass::Breaking
    }
}

/// Whether `column` is nullable.
pub(crate) fn nullable(column: &Value) -> bool {
    column.get(NULLABLE).and_then(Value::as_bool) == Some(true)
}

/// The columns of the relation `source` of the `catalog_schema` document `schema`; none when
/// it has no such relation.
pub(crate) fn columns<'a>(schema: &'a Value, source: &str) -> Vec<&'a Value> {
    schema
        .get(RELATIONS)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|relation| relation.get(SOURCE).and_then(Value::as_str) == Some(source))
        .and_then(|relation| relation.get(COLUMNS))
        .and_then(Value::as_array)
        .map(|columns| columns.iter().collect())
        .unwrap_or_default()
}
