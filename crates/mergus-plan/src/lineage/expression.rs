//! The input columns an expression references (MG-REQ-1035.2, MG-REQ-1035.3).

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::relation::{Found, Scope, passes};
use super::{InputColumn, LineageEntry, text};

/// The kinds of expression whose input columns are those of the expressions under them. Any
/// other kind leaves the model opaque (MG-REQ-1035.3): a subquery, a lambda, a `*`, a position
/// such as `#1`, or one a later DuckDB adds.
const KNOWN: [&str; 13] = [
    "BETWEEN",
    "CASE",
    "CAST",
    "COLLATE",
    "COLUMN_REF",
    "COMPARISON",
    "CONJUNCTION",
    "CONSTANT",
    "FUNCTION",
    "OPERATOR",
    "PARAMETER",
    "TYPE",
    "WINDOW",
];

/// Adds to `sources` the input columns that the expression `value` references, in `scope` or
/// among the output columns `earlier` in the same select list; `None` when one does not
/// resolve, or the expression holds a kind that is not [`KNOWN`].
pub(super) fn references(
    value: &Value,
    scope: &Scope<'_>,
    earlier: &[LineageEntry],
    sources: &mut BTreeSet<InputColumn>,
) -> Option<()> {
    match value {
        Value::Array(items) => items
            .iter()
            .try_for_each(|item| references(item, scope, earlier, sources)),
        Value::Object(node) => {
            if node.contains_key("class") {
                let class = text(node, "class");
                if !KNOWN.contains(&class) {
                    return None;
                }
                if class == "COLUMN_REF" {
                    return column(&names(node.get("column_names"))?, scope, earlier, sources);
                }
                if class == "FUNCTION" || class == "WINDOW" {
                    called_on(node, scope, earlier, sources)?;
                }
            }
            node.values()
                .try_for_each(|child| references(child, scope, earlier, sources))
        }
        _ => Some(()),
    }
}

/// Adds the input columns of what the function `node` is called on: DuckDB reads
/// `run_id.lower()` as a function `lower` of a schema `run_id`, then takes the column when no
/// such schema exists.
fn called_on(
    node: &Map<String, Value>,
    scope: &Scope<'_>,
    earlier: &[LineageEntry],
    sources: &mut BTreeSet<InputColumn>,
) -> Option<()> {
    let Some(path) = node.get("qualified_name").and_then(|name| name.get("path")) else {
        return Some(());
    };
    match names(Some(path))?.as_slice() {
        [] | [_] => Some(()),
        [on @ .., _] => column(on, scope, earlier, sources),
    }
}

/// The names of the array `value`, lowercase.
fn names(value: Option<&Value>) -> Option<Vec<String>> {
    value?
        .as_array()?
        .iter()
        .map(|name| name.as_str().map(str::to_lowercase))
        .collect()
}

/// Adds to `sources` the input columns the column reference `names` may name, as DuckDB looks
/// for it: in the relations of each scope, from the innermost, until one certainly has it, and
/// among the output columns `earlier` in the same select list. `None` when nothing has it, or
/// when it may be a whole row.
fn column(
    names: &[String],
    scope: &Scope<'_>,
    earlier: &[LineageEntry],
    sources: &mut BTreeSet<InputColumn>,
) -> Option<()> {
    let mut found = match names {
        [name] => passes(earlier, name, sources) != Found::No,
        _ => false,
    };
    let mut current = Some(scope);
    while let Some(scope) = current {
        match scope.find(names, sources)? {
            Found::Certain => return Some(()),
            Found::Possible => found = true,
            Found::No => {}
        }
        current = scope.outer;
    }
    found.then_some(())
}
