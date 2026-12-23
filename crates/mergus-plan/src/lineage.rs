//! The column lineage of a SQL model, from the tree DuckDB's parser gives (MG-REQ-1035.2,
//! MG-REQ-1035.3, MG-REQ-1035.7).

mod expression;
mod relation;
mod star;
mod unfollowed;

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use expression::references;
use relation::{Scope, from_table, numbered};
use star::star;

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
    Opaque {
        /// The part of its code that is not followed, in words, when the parse can tell
        /// (MG-REQ-1036.2).
        part: Option<&'static str>,
    },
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
        return ColumnLineage::Opaque { part: None };
    }
    let statements = tree
        .get("statements")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let [statement] = statements else {
        return ColumnLineage::Opaque { part: None };
    };
    let node = statement.get("node");
    match node.and_then(|node| query(node, &[], None)) {
        Some(entries) => ColumnLineage::Resolved(entries),
        None => ColumnLineage::Opaque {
            part: node.and_then(unfollowed::part),
        },
    }
}

/// A common table expression visible at a node: its name, lowercase, and its entries.
type Cte = (String, Vec<LineageEntry>);

/// The entries of the query node `node`, with the CTEs `outer_ctes` and the relations of
/// `outer` visible; `None` when it does not resolve.
fn query(node: &Value, outer_ctes: &[Cte], outer: Option<&Scope<'_>>) -> Option<Vec<LineageEntry>> {
    let node = node.as_object()?;
    let mut ctes = outer_ctes.to_vec();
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
        let entries = query(body, &ctes, outer)?;
        ctes.push((name, entries));
    }
    let entries = match text(node, "type") {
        "SELECT_NODE" => select(node, &ctes, outer),
        "SET_OPERATION_NODE" => set_operation(node, &ctes, outer),
        _ => None,
    }?;
    numbered(entries)
}

/// The entries of a set operation: each output column takes the input columns of every branch,
/// by position and under the name of the first branch, or by name with `BY NAME`.
fn set_operation(
    node: &Map<String, Value>,
    ctes: &[Cte],
    outer: Option<&Scope<'_>>,
) -> Option<Vec<LineageEntry>> {
    let by_name = match text(node, "setop_type") {
        "UNION" | "EXCEPT" | "INTERSECT" => false,
        "UNION_BY_NAME" => true,
        _ => return None,
    };
    let branches: Vec<&Value> = match node.get("children").and_then(Value::as_array) {
        Some(children) => children.iter().collect(),
        None => vec![node.get("left")?, node.get("right")?],
    };
    let mut merged: Option<Vec<(String, BTreeSet<InputColumn>)>> = None;
    for branch in branches {
        let columns: Vec<_> = query(branch, ctes, outer)?
            .into_iter()
            .map(|entry| match entry {
                LineageEntry::Column { name, sources } => Some((name, sources)),
                LineageEntry::Star { .. } => None,
            })
            .collect::<Option<_>>()?;
        let Some(first) = merged.as_mut() else {
            merged = Some(columns);
            continue;
        };
        if by_name {
            for (name, sources) in columns {
                match first.iter_mut().find(|(earlier, _)| *earlier == name) {
                    Some((_, earlier)) => earlier.extend(sources),
                    None => first.push((name, sources)),
                }
            }
        } else if first.len() == columns.len() {
            for ((_, earlier), (_, sources)) in first.iter_mut().zip(columns) {
                earlier.extend(sources);
            }
        } else {
            return None;
        }
    }
    let entries = merged?
        .into_iter()
        .map(|(name, sources)| LineageEntry::Column { name, sources });
    Some(entries.collect())
}

/// The entries of a `SELECT` node: one per select-list item, a `*` expanded.
fn select(
    node: &Map<String, Value>,
    ctes: &[Cte],
    outer: Option<&Scope<'_>>,
) -> Option<Vec<LineageEntry>> {
    let mut scope = Scope {
        relations: Vec::new(),
        outer,
    };
    if let Some(from) = node.get("from_table") {
        from_table(from, ctes, &mut scope)?;
    }
    let mut entries: Vec<LineageEntry> = Vec::new();
    for value in node.get("select_list").and_then(Value::as_array)? {
        let item = value.as_object()?;
        if text(item, "class") == "STAR" {
            entries.extend(star(item, &scope)?);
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
        references(value, &scope, &entries, &mut sources)?;
        entries.push(LineageEntry::Column { name, sources });
    }
    Some(entries)
}

/// The text of the key `key` of `node`, empty when it has none.
fn text<'a>(node: &'a Map<String, Value>, key: &str) -> &'a str {
    node.get(key).and_then(Value::as_str).unwrap_or("")
}
