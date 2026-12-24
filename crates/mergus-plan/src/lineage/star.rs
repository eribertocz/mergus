//! What a `*` passes of the relations of a `FROM` clause (MG-REQ-1035.2).

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::relation::{Relation, Scope, is_repeated};
use super::{InputColumn, LineageEntry, join, members, text};

/// The members of the name of a column.
const COLUMN: [&str; 4] = ["catalog", "schema", "table", "column"];

/// A column that a `*` leaves out or renames, by its name, or in one relation.
struct Named {
    /// The schema of the relation, lowercase; empty for any.
    schema: String,
    /// The relation, lowercase; empty for every one.
    relation: String,
    /// The column, lowercase.
    column: String,
    /// Its new name, lowercase; `None` for a column left out.
    renamed: Option<String>,
}

impl Named {
    /// The column `value` names: a text, or an object with its table; `None` for one of another
    /// form, or of a catalog.
    fn of(value: &Value, renamed: Option<String>) -> Option<Self> {
        let [catalog, schema, relation, column] = match value {
            Value::String(column) => ["", "", "", column.as_str()],
            Value::Object(name) => {
                if name.len() != COLUMN.len() {
                    return None;
                }
                COLUMN.map(|key| text(name, key))
            }
            _ => return None,
        };
        (catalog.is_empty() && !column.is_empty()).then(|| Self {
            schema: schema.to_lowercase(),
            relation: relation.to_lowercase(),
            column: column.to_lowercase(),
            renamed,
        })
    }

    /// Whether it means a column of `relation`.
    fn is_of(&self, relation: &Relation) -> bool {
        self.relation.is_empty()
            || relation.is_named(&self.relation)
                && (self.schema.is_empty() || relation.schema == self.schema)
    }
}

/// The entries the `*` `item` passes: every entry of every relation of `scope`, as its joins
/// leave them, or of the one it names, but those its `EXCLUDE` lists, and under the names of
/// its `RENAME`. A `*` with `REPLACE`, `COLUMNS`, an expression or a member that is not known
/// does not resolve, nor one that names a column of a table that is not there.
pub(super) fn star(item: &Map<String, Value>, scope: &Scope<'_>) -> Option<Vec<LineageEntry>> {
    members::star(item)?;
    let expression = item.get("expr").is_some_and(|expr| !expr.is_null());
    let columns = item.get("columns").is_some_and(|it| it != false);
    if expression || columns || !members::list(item, "replace_list")?.is_empty() {
        return None;
    }
    let mut named = named(item)?;
    let name = text(item, "relation_name").to_lowercase();
    let relations: Vec<(&Relation, Vec<LineageEntry>)> = if name.is_empty() {
        named = unmerged(named, scope)?;
        scope.relations.iter().zip(join::joined(scope)?).collect()
    } else {
        let meant = scope.relations.iter().filter(|it| it.is_named(&name));
        meant.map(|it| (it, it.entries.clone())).collect()
    };
    let is_there = |it: &Named| relations.iter().any(|(relation, _)| it.is_of(relation));
    // `a.*` may be the fields of a column `a`.
    if relations.is_empty() || !named.iter().all(is_there) {
        return None;
    }
    let mut entries = Vec::new();
    for (relation, of_relation) in &relations {
        let named = named.iter().filter(|it| it.is_of(relation)).collect();
        entries.extend(passed(of_relation, named)?);
    }
    Some(entries)
}

/// `named` without the column of one table that a join merges with that of another: DuckDB keeps
/// the merged column, with the values of both, until every table of it is left out. `None` when
/// `named` leaves out two of them, or renames one.
fn unmerged(named: Vec<Named>, scope: &Scope<'_>) -> Option<Vec<Named>> {
    let mut kept = Vec::new();
    let mut merged = BTreeSet::new();
    for it in named {
        let relations = scope.relations.iter().enumerate();
        let of: Vec<usize> = relations
            .filter(|(_, relation)| it.is_of(relation))
            .map(|(index, _)| index)
            .collect();
        let is_merged = |index: &usize| join::merges(&scope.joins, *index, &it.column);
        if it.relation.is_empty() || !of.iter().any(is_merged) {
            kept.push(it);
        } else if of.len() > 1 || it.renamed.is_some() || !merged.insert(it.column) {
            return None;
        }
    }
    Some(kept)
}

/// The columns that the `*` `item` leaves out or renames.
fn named(item: &Map<String, Value>) -> Option<Vec<Named>> {
    let [excluded, qualified, renamed] = ["exclude_list", "qualified_exclude_list", "rename_list"]
        .map(|key| members::list(item, key));
    let excluded = excluded?.iter().chain(qualified?);
    let excluded = excluded.map(|column| Named::of(column, None));
    let renamed = renamed?.iter().map(|entry| {
        let (column, name) = members::pair(entry)?;
        Named::of(column, Some(name.as_str()?.to_lowercase()))
    });
    excluded.chain(renamed).collect()
}

/// The entries `all` of a relation without the columns that `named` leaves out, and with those
/// it renames under their new names; `None` when one of them may be repeated in the relation,
/// where it is only the first.
fn passed(all: &[LineageEntry], named: Vec<&Named>) -> Option<Vec<LineageEntry>> {
    if named.iter().any(|it| is_repeated(all, &it.column)) {
        return None;
    }
    let mut entries = Vec::new();
    for entry in all {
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
