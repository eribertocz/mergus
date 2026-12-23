//! The input columns an expression references (MG-REQ-1035.2, MG-REQ-1035.3).

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::{InputColumn, LineageEntry, Relation, text};

/// Adds to `sources` the input columns that the expression `value` references; `None` when
/// one does not resolve, or the expression holds a subquery or a lambda.
pub(super) fn references(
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
