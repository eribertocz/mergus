//! The relations of a `FROM` clause and what `*` passes of them (MG-REQ-1035.2).

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::{Cte, LineageEntry, Relation, query, text};

/// Adds the relations of the `FROM` item `from` to `relations`; `None` when one does not
/// resolve.
pub(super) fn from_table(from: &Value, ctes: &[Cte], relations: &mut Vec<Relation>) -> Option<()> {
    let from = from.as_object()?;
    let renamed = from
        .get("column_name_alias")
        .and_then(Value::as_array)
        .is_some_and(|aliases| !aliases.is_empty());
    if renamed {
        return None;
    }
    let alias = text(from, "alias").to_lowercase();
    match text(from, "type") {
        "EMPTY" | "EMPTY_FROM" => Some(()),
        "BASE_TABLE" => {
            let (table, entries) = base_table(from, ctes)?;
            let alias = if alias.is_empty() { table } else { alias };
            relations.push((alias, entries));
            Some(())
        }
        "SUBQUERY" => {
            let body = from.get("subquery").and_then(|query| query.get("node"))?;
            relations.push((alias, query(body, ctes)?));
            Some(())
        }
        "JOIN" => {
            from_table(from.get("left")?, ctes, relations)?;
            from_table(from.get("right")?, ctes, relations)
        }
        _ => None,
    }
}

/// The name of the base table `from`, lowercase, and its entries: those of the CTE it
/// names, or every column of the input table; `None` for a table of another catalog.
fn base_table(from: &Map<String, Value>, ctes: &[Cte]) -> Option<(String, Vec<LineageEntry>)> {
    let (catalog, schema, table) = (
        text(from, "catalog_name"),
        text(from, "schema_name"),
        text(from, "table_name").to_lowercase(),
    );
    let cte = (catalog.is_empty() && schema.is_empty())
        .then(|| ctes.iter().rev().find(|(name, _)| *name == table))
        .flatten();
    let entries = match cte {
        Some((_, entries)) => entries.clone(),
        None if catalog.is_empty() => {
            let input = if schema.is_empty() {
                table.clone()
            } else {
                format!("{}.{table}", schema.to_lowercase())
            };
            vec![LineageEntry::Star {
                input,
                except: BTreeSet::new(),
            }]
        }
        None => return None,
    };
    Some((table, entries))
}

/// The entries a `*` passes: every entry of every relation, or of the one it names, but
/// those its `EXCLUDE` lists. A `*` with `REPLACE`, `COLUMNS` or an expression does not
/// resolve.
pub(super) fn star(item: &Map<String, Value>, relations: &[Relation]) -> Option<Vec<LineageEntry>> {
    let replaces = item
        .get("replace_list")
        .and_then(Value::as_array)
        .is_some_and(|list| !list.is_empty());
    let expression = item.get("expr").is_some_and(|expr| !expr.is_null());
    if replaces || expression || item.get("columns").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let mut except = BTreeSet::new();
    for excluded in item
        .get("exclude_list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        except.insert(excluded_name(excluded)?);
    }
    let relation = text(item, "relation_name").to_lowercase();
    let mut entries = Vec::new();
    let mut found = relation.is_empty();
    for (alias, passed) in relations {
        if !relation.is_empty() && *alias != relation {
            continue;
        }
        found = true;
        for entry in passed {
            match entry {
                LineageEntry::Column { name, .. } if except.contains(name) => {}
                LineageEntry::Column { .. } => entries.push(entry.clone()),
                LineageEntry::Star {
                    input,
                    except: earlier,
                } => entries.push(LineageEntry::Star {
                    input: input.clone(),
                    except: earlier.union(&except).cloned().collect(),
                }),
            }
        }
    }
    found.then_some(entries)
}

/// The column an `EXCLUDE` item names, lowercase: a string, or an object whose name is the
/// last of its `column_names` or its `exclude_name`.
fn excluded_name(excluded: &Value) -> Option<String> {
    let name = match excluded {
        Value::String(name) => Some(name.as_str()),
        Value::Object(object) => object
            .get("column_names")
            .and_then(Value::as_array)
            .and_then(|names| names.last())
            .and_then(Value::as_str)
            .or_else(|| object.get("exclude_name").and_then(Value::as_str)),
        _ => None,
    }?;
    Some(name.to_lowercase())
}
