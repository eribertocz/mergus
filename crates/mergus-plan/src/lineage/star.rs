//! What a `*` passes of the relations of a `FROM` clause (MG-REQ-1035.2).

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::relation::{Relation, Scope, is_repeated};
use super::{InputColumn, LineageEntry, text};

/// A column that a `*` leaves out or renames, by its name, or in one relation.
struct Named {
    /// The relation, lowercase; empty for every one.
    relation: String,
    /// The column, lowercase.
    column: String,
    /// Its new name, lowercase; `None` for a column left out.
    renamed: Option<String>,
}

impl Named {
    /// The column `value` names: a text, or an object with its table; `None` for one of another
    /// form.
    fn of(value: &Value, renamed: Option<String>) -> Option<Self> {
        let (relation, column) = match value {
            Value::String(column) => ("", column.as_str()),
            Value::Object(column) => (text(column, "table"), text(column, "column")),
            _ => return None,
        };
        (!column.is_empty()).then(|| Self {
            relation: relation.to_lowercase(),
            column: column.to_lowercase(),
            renamed,
        })
    }

    /// Whether it means a column of `relation`.
    fn is_of(&self, relation: &Relation) -> bool {
        self.relation.is_empty() || relation.is_named(&self.relation)
    }
}

/// The entries the `*` `item` passes: every entry of every relation of `scope`, or of the one
/// it names, but those its `EXCLUDE` lists, and under the names of its `RENAME`. A `*` with
/// `REPLACE`, `COLUMNS` or an expression does not resolve.
pub(super) fn star(item: &Map<String, Value>, scope: &Scope<'_>) -> Option<Vec<LineageEntry>> {
    let expression = item.get("expr").is_some_and(|expr| !expr.is_null());
    if !list(item, "replace_list").is_empty()
        || expression
        || item.get("columns").and_then(Value::as_bool) == Some(true)
    {
        return None;
    }
    let named = named(item)?;
    let name = text(item, "relation_name").to_lowercase();
    let mut entries = Vec::new();
    let mut found = name.is_empty();
    for relation in &scope.relations {
        if name.is_empty() || relation.is_named(&name) {
            found = true;
            entries.extend(passed(relation, &named)?);
        }
    }
    found.then_some(entries)
}

/// The columns that the `*` `item` leaves out or renames.
fn named(item: &Map<String, Value>) -> Option<Vec<Named>> {
    let excluded = ["exclude_list", "qualified_exclude_list"]
        .into_iter()
        .flat_map(|key| list(item, key))
        .map(|column| Named::of(column, None));
    let renamed = list(item, "rename_list").iter().map(|entry| {
        let name = entry.get("value")?.as_str()?.to_lowercase();
        Named::of(entry.get("key")?, Some(name))
    });
    excluded.chain(renamed).collect()
}

/// The entries of `relation` without the columns that `named` leaves out, and with those it
/// renames under their new names; `None` when one of them may be repeated in `relation`, where
/// it is only the first.
fn passed(relation: &Relation, named: &[Named]) -> Option<Vec<LineageEntry>> {
    let named: Vec<&Named> = named.iter().filter(|it| it.is_of(relation)).collect();
    if named
        .iter()
        .any(|it| is_repeated(&relation.entries, &it.column))
    {
        return None;
    }
    let mut entries = Vec::new();
    for entry in &relation.entries {
        match entry {
            LineageEntry::Column { name, sources } => {
                let change = named.iter().find(|it| it.column == *name);
                let name = match change {
                    None => Some(name),
                    Some(change) => change.renamed.as_ref(),
                };
                entries.extend(name.map(|name| LineageEntry::Column {
                    name: name.clone(),
                    sources: sources.clone(),
                }));
            }
            LineageEntry::Star { input, except } => {
                let columns = named.iter().map(|it| it.column.clone());
                entries.push(LineageEntry::Star {
                    input: input.clone(),
                    except: except.iter().cloned().chain(columns).collect(),
                });
                let renamed = named.iter().filter(|it| !except.contains(&it.column));
                entries.extend(renamed.filter_map(|it| {
                    Some(LineageEntry::Column {
                        name: it.renamed.clone()?,
                        sources: BTreeSet::from([InputColumn {
                            input: input.clone(),
                            column: it.column.clone(),
                        }]),
                    })
                }));
            }
        }
    }
    Some(entries)
}

/// The array of the key `key` of `item`, empty when it has none.
fn list<'a>(item: &'a Map<String, Value>, key: &str) -> &'a [Value] {
    item.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}
