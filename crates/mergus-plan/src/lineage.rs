//! The column lineage of a SQL model, from the tree DuckDB's parser gives (MG-REQ-1035.2,
//! MG-REQ-1035.3, MG-REQ-1035.7).

use std::collections::BTreeSet;

use serde_json::{Map, Value};

/// One input column: the table it belongs to, named as the model's resolved references name
/// it (lowercase, a model bare, a raw table as `raw.<table>`), and the column, lowercase.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InputColumn {
    /// The input table.
    pub input: String,
    /// The column, lowercase.
    pub column: String,
}

/// One output entry of a resolved model, in select-list order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineageEntry {
    /// An output column its parse names, with the input columns its select expression
    /// references.
    Column {
        /// The output column name, lowercase.
        name: String,
        /// The input columns it references.
        sources: BTreeSet<InputColumn>,
    },
    /// Every column of an input table, each under its own name, but those excluded.
    Star {
        /// The input table.
        input: String,
        /// The columns excluded, lowercase.
        except: BTreeSet<String>,
    },
}

/// The column lineage of a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnLineage {
    /// Its parse names every output column (MG-REQ-1035.7).
    Resolved(Vec<LineageEntry>),
    /// A Python model, or a SQL model whose parse does not resolve an output column: every
    /// output column takes every input column (MG-REQ-1035.3).
    Opaque,
}

/// The column lineage of the SQL model whose tree, the JSON of `json_serialize_sql`, is
/// `tree`. An output column takes the input columns its select expression references, through
/// common table expressions, subqueries and `*`; a column referenced only in `WHERE`,
/// `JOIN ... ON`, `GROUP BY`, `HAVING`, `QUALIFY` or `ORDER BY` passes none (MG-REQ-1035.2).
/// A tree with an error, more than one statement, or any construct this walk does not resolve
/// gives [`ColumnLineage::Opaque`] (MG-REQ-1035.3).
#[must_use]
pub fn column_lineage(tree: &Value) -> ColumnLineage {
    if tree.get("error").and_then(Value::as_bool) != Some(false) {
        return ColumnLineage::Opaque;
    }
    let statements = tree
        .get("statements")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let [statement] = statements else {
        return ColumnLineage::Opaque;
    };
    statement
        .get("node")
        .and_then(|node| query(node, &[]))
        .map_or(ColumnLineage::Opaque, ColumnLineage::Resolved)
}

/// A common table expression visible at a node: its name, lowercase, and its entries.
type Cte = (String, Vec<LineageEntry>);

/// One relation of a `FROM` clause: its alias, lowercase, and its entries.
type Relation = (String, Vec<LineageEntry>);

/// The entries of the query node `node`, with the CTEs `outer` visible; `None` when it does
/// not resolve.
fn query(node: &Value, outer: &[Cte]) -> Option<Vec<LineageEntry>> {
    let node = node.as_object()?;
    let mut ctes = outer.to_vec();
    let map = node
        .get("cte_map")
        .and_then(|ctes| ctes.get("map"))
        .and_then(Value::as_array);
    for cte in map.into_iter().flatten() {
        let name = cte.get("key").and_then(Value::as_str)?.to_lowercase();
        let value = cte.get("value")?;
        if !value
            .get("aliases")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty)
        {
            return None;
        }
        let body = value
            .get("query_node")
            .or_else(|| value.get("query").and_then(|query| query.get("node")))?;
        let entries = query(body, &ctes)?;
        ctes.push((name, entries));
    }
    match text(node, "type") {
        "SELECT_NODE" => select(node, &ctes),
        "SET_OPERATION_NODE" => set_operation(node, &ctes),
        _ => None,
    }
}

/// The entries of a set operation: each output column takes, by position, the input columns of
/// every branch, under the name of the first branch.
fn set_operation(node: &Map<String, Value>, ctes: &[Cte]) -> Option<Vec<LineageEntry>> {
    let branches: Vec<&Value> = match node.get("children").and_then(Value::as_array) {
        Some(children) => children.iter().collect(),
        None => vec![node.get("left")?, node.get("right")?],
    };
    let mut merged: Option<Vec<LineageEntry>> = None;
    for branch in branches {
        let entries = query(branch, ctes)?;
        if entries
            .iter()
            .any(|entry| matches!(entry, LineageEntry::Star { .. }))
        {
            return None;
        }
        merged = Some(match merged {
            None => entries,
            Some(first) if first.len() == entries.len() => first
                .into_iter()
                .zip(entries)
                .map(|(first, other)| match (first, other) {
                    (
                        LineageEntry::Column { name, mut sources },
                        LineageEntry::Column { sources: more, .. },
                    ) => {
                        sources.extend(more);
                        LineageEntry::Column { name, sources }
                    }
                    (first, _) => first,
                })
                .collect(),
            Some(_) => return None,
        });
    }
    merged
}

/// The entries of a `SELECT` node: one per select-list item, a `*` expanded.
fn select(node: &Map<String, Value>, ctes: &[Cte]) -> Option<Vec<LineageEntry>> {
    let mut relations = Vec::new();
    if let Some(from) = node.get("from_table") {
        from_table(from, ctes, &mut relations)?;
    }
    let mut entries: Vec<LineageEntry> = Vec::new();
    for value in node.get("select_list").and_then(Value::as_array)? {
        let item = value.as_object()?;
        if text(item, "class") == "STAR" {
            entries.extend(star(item, &relations)?);
            continue;
        }
        let alias = text(item, "alias");
        let name = if alias.is_empty() {
            if text(item, "class") != "COLUMN_REF" {
                return None;
            }
            item.get("column_names")
                .and_then(Value::as_array)
                .and_then(|names| names.last())
                .and_then(Value::as_str)?
                .to_lowercase()
        } else {
            alias.to_lowercase()
        };
        let mut sources = BTreeSet::new();
        references(value, &relations, &entries, &mut sources)?;
        entries.push(LineageEntry::Column { name, sources });
    }
    Some(entries)
}

/// Adds the relations of the `FROM` item `from` to `relations`; `None` when one does not
/// resolve.
fn from_table(from: &Value, ctes: &[Cte], relations: &mut Vec<Relation>) -> Option<()> {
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
fn star(item: &Map<String, Value>, relations: &[Relation]) -> Option<Vec<LineageEntry>> {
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

/// Adds to `sources` the input columns that the expression `value` references; `None` when
/// one does not resolve, or the expression holds a subquery or a lambda.
fn references(
    value: &Value,
    relations: &[Relation],
    earlier: &[LineageEntry],
    sources: &mut BTreeSet<InputColumn>,
) -> Option<()> {
    match value {
        Value::Array(items) => items
            .iter()
            .try_for_each(|item| references(item, relations, earlier, sources)),
        Value::Object(node) => {
            match text(node, "class") {
                "SUBQUERY" | "LAMBDA" | "STAR" => return None,
                "COLUMN_REF" => return column(node, relations, earlier, sources),
                _ => {}
            }
            node.values()
                .try_for_each(|child| references(child, relations, earlier, sources))
        }
        _ => Some(()),
    }
}

/// Adds to `sources` the input columns the column reference `node` may name: in the relation
/// its qualifier names, or else in every relation, and an earlier output column of the same
/// select list with that name. A reference nothing can name does not resolve.
fn column(
    node: &Map<String, Value>,
    relations: &[Relation],
    earlier: &[LineageEntry],
    sources: &mut BTreeSet<InputColumn>,
) -> Option<()> {
    let names: Vec<String> = node
        .get("column_names")
        .and_then(Value::as_array)?
        .iter()
        .map(|name| name.as_str().map(str::to_lowercase))
        .collect::<Option<_>>()?;
    let (qualifier, name) = match names.as_slice() {
        [name] => (None, name.clone()),
        [.., qualifier, name] => (Some(qualifier.clone()), name.clone()),
        [] => return None,
    };
    let named: Vec<&Relation> = relations
        .iter()
        .filter(|(alias, _)| {
            qualifier
                .as_ref()
                .is_none_or(|qualifier| alias == qualifier)
        })
        .collect();
    let mut found = false;
    for (_, entries) in &named {
        found |= passes(entries, &name, sources);
    }
    if qualifier.is_none() {
        found |= passes(earlier, &name, sources);
    }
    found.then_some(())
}

/// Adds to `sources` the input columns that `entries` give the column `name`, and returns
/// whether they give it at all.
fn passes(entries: &[LineageEntry], name: &str, sources: &mut BTreeSet<InputColumn>) -> bool {
    let mut found = false;
    for entry in entries {
        match entry {
            LineageEntry::Column {
                name: output,
                sources: passed,
            } if output == name => {
                sources.extend(passed.iter().cloned());
                found = true;
            }
            LineageEntry::Star { input, except } if !except.contains(name) => {
                sources.insert(InputColumn {
                    input: input.clone(),
                    column: name.to_owned(),
                });
                found = true;
            }
            _ => {}
        }
    }
    found
}

/// The text of the key `key` of `node`, empty when it has none.
fn text<'a>(node: &'a Map<String, Value>, key: &str) -> &'a str {
    node.get(key).and_then(Value::as_str).unwrap_or("")
}
