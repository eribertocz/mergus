//! The rules of the checks and of the examples of a declaration: `T103`, `T109`, `T111` and `T113`.

use mergus_contracts::{Text, text};

use super::{Found, Tables, missing};
use crate::closest_name;
use crate::pauta::declaration::{Column, Declaration};
use crate::pauta::fault::Rule;
use crate::pauta::types::DataType;
use crate::pauta::yaml::{Node, Written};

/// `T103`, `T111` and `T113`: the checks.
pub(super) fn checks(own: &Declaration, tables: &Tables<'_>, found: &mut Found) {
    let written = own.document.get("checks").map(Node::items);
    for (check, node) in own.checks.iter().zip(written.unwrap_or_default()) {
        missing(own, "checks", node.line, &check.columns, found);
        if let Some((table, columns)) = &check.to {
            let target = tables.get(table.as_str());
            let theirs = columns.iter().map(|name| target?.column(name));
            let theirs: Option<Vec<&Column>> = theirs.collect();
            let theirs = theirs.filter(|it| target.is_some() && it.len() == check.columns.len());
            match theirs {
                None => {
                    let detail = text!("project-pauta-reference", table);
                    found.push((Rule::T111, node.line, detail));
                }
                Some(theirs) => compared(own, &check.columns, &theirs, node.line, found),
            }
        } else if node.get("column").is_some()
            && let Some(column) = check.columns.first().and_then(|name| own.column(name))
        {
            check_values(&check.kind, column, node, found);
        }
    }
}

/// `T111`: each of `ours`, columns of `own`, is compared with one of `theirs` of its type.
fn compared(
    own: &Declaration,
    ours: &[String],
    theirs: &[&Column],
    line: usize,
    found: &mut Found,
) {
    for (ours, theirs) in ours.iter().zip(theirs) {
        let Some(column) = own.column(ours) else {
            continue;
        };
        let (own_type, its_type) = (&column.data_type, &theirs.data_type);
        if !own_type.fits(its_type) && !its_type.fits(own_type) {
            let detail = text!(
                "project-pauta-reference-type",
                column = ours,
                own = own_type.to_string(),
                other = &theirs.name,
                its = its_type.to_string()
            );
            found.push((Rule::T111, line, detail));
        }
    }
}

/// `T113`: the check `kind` of `column`, written in `node`, works for its type, as its values do.
fn check_values(kind: &str, column: &Column, node: &Node, found: &mut Found) {
    let data_type = &column.data_type;
    let unordered = matches!(data_type, DataType::Boolean | DataType::Uuid);
    if data_type.is_nested()
        || matches!(data_type, DataType::Json | DataType::Binary)
        || kind == "range" && unordered
    {
        let detail = text!(
            "project-pauta-check-type",
            check = kind,
            kind = data_type.to_string()
        );
        found.push((Rule::T113, node.line, detail));
    }
    let values = node.get("values").map(Node::items).unwrap_or_default();
    let edges = ["min", "max"].into_iter().filter_map(|edge| node.get(edge));
    for value in values.iter().chain(edges) {
        if !data_type.holds(value) {
            found.push((Rule::T113, value.line, not_of_type(value, column)));
        }
    }
}

/// What to say of `value`, which is not of the type of `column`.
fn not_of_type(value: &Node, column: &Column) -> Text {
    let value = match &value.written {
        Written::Text(text) | Written::Number(text) => text.clone(),
        _ => value.to_json().to_string(),
    };
    let kind = column.data_type.to_string();
    text!(
        "project-pauta-not-of-type",
        value,
        column = &column.name,
        kind
    )
}

/// `T109` and `T113`: the rows of the examples.
pub(super) fn examples(own: &Declaration, tables: &Tables<'_>, found: &mut Found) {
    let written = own.document.get("examples").map(Node::items);
    for example in written.unwrap_or_default() {
        let given = example.get("given").map(Node::entries).unwrap_or_default();
        for entry in given {
            let Some(input) = own.inputs.iter().find(|input| input.local == entry.key) else {
                let detail = text!("project-pauta-example-input", input = &entry.key);
                found.push((Rule::T109, entry.line, detail));
                continue;
            };
            if let Some(origin) = tables.get(input.table.as_str()) {
                rows(
                    &entry.value,
                    &origin.columns.iter().collect::<Vec<_>>(),
                    found,
                );
            }
        }
        if let Some(expected) = example.get("expect") {
            rows(expected, &own.code_columns().collect::<Vec<_>>(), found);
        }
    }
}

/// `T109` and `T113` of the rows `written`, of a table with `columns`.
fn rows(written: &Node, columns: &[&Column], found: &mut Found) {
    for entry in written.items().iter().flat_map(Node::entries) {
        match columns.iter().find(|column| column.name == entry.key) {
            None => {
                let near = closest_name(&entry.key, columns.iter().map(|it| it.name.as_str()));
                let detail = text!("project-pauta-example-column", column = &entry.key);
                found.push((Rule::T109, entry.line, detail.suggesting(near)));
            }
            Some(column) if !column.data_type.holds(&entry.value) => {
                found.push((Rule::T113, entry.line, not_of_type(&entry.value, column)));
            }
            Some(_) => {}
        }
    }
}
