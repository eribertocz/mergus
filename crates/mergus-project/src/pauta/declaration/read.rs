//! What the document of a declaration says.

use crate::pauta::trial::Example;
use crate::pauta::types::DataType;
use crate::pauta::yaml::{Entry, Node, Written};

use super::{Check, Column, Declaration, History, Input, Parts};

impl Declaration {
    /// The declaration of `document`, which the schema accepts, at `path`; its code comes later.
    /// `None` when a type of a column has more decimals than digits.
    pub(in crate::pauta) fn of(path: &str, document: Node) -> Option<Self> {
        let text = |key: &str| Some(document.get(key)?.text()?.to_owned());
        let texts = |key: &str| document.get(key).map(names);
        let parts = document.get("parts").map(parts);
        let history = document.get("history").map(history);
        let columns = document
            .get("columns")
            .map(Node::entries)
            .unwrap_or_default();
        let inputs = document
            .get("inputs")
            .map(Node::entries)
            .unwrap_or_default();
        let bool = |key: &str| document.get(key).and_then(Node::bool);
        let checks = document.get("checks").map(Node::items).unwrap_or_default();
        let examples = document
            .get("examples")
            .map(Node::items)
            .unwrap_or_default();
        let by = parts.as_ref().map(|parts| parts.by.as_slice());
        let columns: Vec<Column> = columns.iter().map(column).collect::<Option<_>>()?;
        Some(Self {
            path: path.to_owned(),
            name: text("name").unwrap_or_default(),
            external: bool("external").unwrap_or(false),
            inputs: inputs.iter().map(|entry| input(entry, by)).collect(),
            code: Vec::new(),
            files: Vec::new(),
            key: texts("key"),
            stored: bool("stored").unwrap_or(true),
            repeatable: bool("repeatable").unwrap_or(true),
            checks: checks.iter().map(|node| check(node, &columns)).collect(),
            columns,
            examples: examples.iter().filter_map(Example::of).collect(),
            description: text("description"),
            owner: text("owner"),
            tags: texts("tags").unwrap_or_default(),
            requires: texts("requires").unwrap_or_default(),
            parts,
            history,
            document,
        })
    }
}

/// How a table is computed by parts, as `node` writes it.
fn parts(node: &Node) -> Parts {
    Parts {
        by: node.get("by").map(names).unwrap_or_default(),
        every: owned(node, "every"),
        timezone: owned(node, "timezone").unwrap_or_else(|| "UTC".to_owned()),
    }
}

/// How every version of the rows of a table is kept, as `node` writes it.
fn history(node: &Node) -> History {
    History {
        by: node.get("by").map(names).unwrap_or_default(),
        valid_from: owned(node, "valid_from").unwrap_or_default(),
        valid_to: owned(node, "valid_to").unwrap_or_default(),
    }
}

/// The text of the key `key` of `node`.
fn owned(node: &Node, key: &str) -> Option<String> {
    Some(node.get(key)?.text()?.to_owned())
}

/// The names `node` writes: one, or a list of them.
fn names(node: &Node) -> Vec<String> {
    match node.text() {
        Some(one) => vec![one.to_owned()],
        None => {
            let items = node.items().iter().filter_map(Node::text);
            items.map(str::to_owned).collect()
        }
    }
}

/// The column of `entry`, in its short or its long form.
fn column(entry: &Entry) -> Option<Column> {
    let long = entry.value.get("type");
    let bool = |key: &str| entry.value.get(key).and_then(Node::bool);
    Some(Column {
        name: entry.key.clone(),
        line: entry.line,
        data_type: DataType::read(long.unwrap_or(&entry.value))?,
        required: long.is_some() && bool("required").unwrap_or(false),
        personal_data: long.and_then(|_| bool("personal_data")),
        description: long.and_then(|_| owned(&entry.value, "description")),
    })
}

/// The input of `entry`, separated by default by the columns `by` of the result.
fn input(entry: &Entry, by: Option<&[String]>) -> Input {
    let table = entry.value.text().map(str::to_owned);
    let whole = entry.value.get("whole").is_some();
    let part = entry.value.get("part").map(names);
    Input {
        local: entry.key.clone(),
        table: table
            .or_else(|| owned(&entry.value, "from"))
            .unwrap_or_default(),
        line: entry.line,
        part: by
            .filter(|_| !whole)
            .map(|by| part.unwrap_or_else(|| by.to_vec())),
    }
}

/// The check that `node` writes of a table with the columns `own`. A number of rows is compared as
/// a `float64`, which holds any that can be written.
fn check(node: &Node, own: &[Column]) -> Check {
    let columns = node.get("column").or_else(|| node.get("columns"));
    let to = node.get("to").map(|to| {
        let columns = to.get("columns").map(names).unwrap_or_default();
        (owned(to, "table").unwrap_or_default(), columns)
    });
    let columns = columns.map(names).unwrap_or_default();
    let of = |it: &&Column| columns.first() == Some(&it.name);
    let data_type = own.iter().find(of).map(|column| &column.data_type);
    let literal = |value: &Node| match data_type {
        Some(data_type) if data_type.holds(value) => data_type.literal(value),
        _ => DataType::Float(64).literal(value),
    };
    let values = node.get("values").map(Node::items).unwrap_or_default();
    // An empty value always passes, so one in the list adds nothing.
    let values = values.iter().filter(|value| value.written != Written::Null);
    Check {
        kind: owned(node, "type").unwrap_or_default(),
        to,
        values: values.map(literal).collect(),
        min: node.get("min").map(literal),
        max: node.get("max").map(literal),
        code: Vec::new(),
        warns: node.get("severity").and_then(Node::text) == Some("warn"),
        text: node.on_one_line(),
        line: node.line,
        columns,
    }
}
