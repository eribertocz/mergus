//! What a table promises to who reads it, and the changes of it that break them (Pauta, `Changing a
//! model`; MG-REQ-0668).

use mergus_contracts::{Text, Value as Variable, canonical_json, text};
use serde_json::{Value, json};

use super::yaml::{Node, read};
use super::{DataType, Declaration, comparable};
use crate::{ReadModel, ReadProject};

/// What the declaration of a table promises to who reads it, as the run that made it left it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    columns: Vec<Promised>,
    /// The columns that identify a row, in order: none when the table has one row, `None` when it
    /// promises no key.
    key: Option<Vec<String>>,
}

/// One column of it.
#[derive(Clone, Debug, PartialEq)]
struct Promised {
    name: String,
    data_type: DataType,
    required: bool,
}

/// One change that breaks who reads a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breaking {
    /// The column that changes; `None` when the whole table does.
    pub column: Option<String>,
    /// What changes.
    pub change: Text,
}

impl Declaration {
    /// What it promises to who reads its table.
    #[must_use]
    pub fn shape(&self) -> Shape {
        let columns = self.columns.iter().map(|column| Promised {
            name: column.name.clone(),
            data_type: column.data_type.clone(),
            required: column.required,
        });
        Shape {
            columns: columns.collect(),
            key: self.key.clone(),
        }
    }
}

impl Shape {
    /// Its text, which [`Shape::parse`] reads back.
    #[must_use]
    pub fn to_text(&self) -> String {
        let columns = self.columns.iter().map(|column| {
            json!({
                "name": column.name,
                "type": column.data_type.to_string(),
                "required": column.required,
            })
        });
        let columns: Vec<Value> = columns.collect();
        canonical_json(&json!({"columns": columns, "key": self.key}))
    }

    /// The shape that `text` says; `None` when it is not one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        let columns = value.get("columns")?.as_array()?.iter().map(|column| {
            let written: Node = read(column.get("type")?.as_str()?.as_bytes()).ok()?;
            Some(Promised {
                name: column.get("name")?.as_str()?.to_owned(),
                data_type: DataType::read(&written)?,
                required: column.get("required")?.as_bool()?,
            })
        });
        let key = value.get("key")?.as_array().map(|key| {
            let key = key.iter().map(|it| it.as_str().map(str::to_owned));
            key.collect::<Option<Vec<_>>>()
        });
        Some(Self {
            columns: columns.collect::<Option<_>>()?,
            key: match key {
                None => None,
                Some(key) => Some(key?),
            },
        })
    }

    /// What changes from this shape to `now` in a way that breaks who reads the table, in the
    /// order of its columns. A column that is added, one whose type holds all that the other held
    /// and one that becomes `required` break nobody.
    #[must_use]
    pub fn breaks(&self, now: &Self) -> Vec<Breaking> {
        let mut found = Vec::new();
        for column in &self.columns {
            let name = comparable(&column.name);
            let still = now.columns.iter().find(|it| comparable(&it.name) == name);
            let of = |change| Breaking {
                column: Some(column.name.clone()),
                change,
            };
            let Some(still) = still else {
                found.push(of(text!("project-breaks-removed", column = &column.name)));
                continue;
            };
            if !column.data_type.fits(&still.data_type) {
                let (was, now) = (column.data_type.to_string(), still.data_type.to_string());
                let column = &column.name;
                found.push(of(text!("project-breaks-type", column, was, now)));
            }
            if column.required && !still.required {
                found.push(of(text!("project-breaks-required", column = &column.name)));
            }
        }
        let compared = |key: &Option<Vec<String>>| {
            let key = key.as_ref()?.iter().map(|it| comparable(it));
            Some(key.collect::<Vec<_>>())
        };
        if compared(&self.key) != compared(&now.key) {
            let told = |key: &Option<Vec<String>>| match key {
                None => text!("project-breaks-no-key"),
                Some(key) => Text::verbatim(format!("`[{}]`", key.join(", "))),
            };
            let (was, now) = (told(&self.key), told(&now.key));
            found.push(Breaking {
                column: None,
                change: text!("project-breaks-key", was, now),
            });
        }
        found
    }
}

impl ReadProject {
    /// The models that read what `changes` of the table `name`, in order: one in SQL that names
    /// none of the columns that change, nor all of them with `*`, reads nothing of it.
    #[must_use]
    pub fn readers_of(&self, name: &str, changes: &[Breaking]) -> Vec<&str> {
        let reads = |model: &&ReadModel| {
            model.inputs.iter().any(|input| input == name)
                && changes.iter().any(|change| names(model, change))
        };
        let mut readers: Vec<&str> = self
            .models
            .iter()
            .filter(reads)
            .map(|model| model.declaration.name.as_str())
            .collect();
        readers.sort_unstable();
        readers
    }
}

/// Whether the code of `model` names what `change` changes.
fn names(model: &ReadModel, change: &Breaking) -> bool {
    match (&model.query, &change.column) {
        (Some(query), Some(column)) => names_column(&query.tree, &comparable(column)),
        // What Python reads of a table is not known, and a key is of the whole table.
        _ => true,
    }
}

/// Whether the tree `value` names the column `column`, or every column with `*`.
fn names_column(value: &Value, column: &str) -> bool {
    match value {
        Value::Array(items) => items.iter().any(|item| names_column(item, column)),
        Value::Object(node) => {
            let named = match node.get("type").and_then(Value::as_str) {
                Some("STAR") => true,
                Some("COLUMN_REF") => {
                    let parts = node.get("column_names").and_then(Value::as_array);
                    let mut parts = parts.into_iter().flatten().filter_map(Value::as_str);
                    parts.any(|part| comparable(part) == column)
                }
                // `USING (<column>)` names it with no reference.
                _ => node
                    .get("using_columns")
                    .and_then(Value::as_array)
                    .is_some_and(|using| {
                        let mut using = using.iter().filter_map(Value::as_str);
                        using.any(|name| comparable(name) == column)
                    }),
            };
            named || node.values().any(|child| names_column(child, column))
        }
        _ => false,
    }
}

/// The detail of `T213` for the table `name`: each change, and who reads what changes.
#[must_use]
pub fn breaking_detail(name: &str, changes: &[Breaking], readers: &[String]) -> Text {
    let listed = |texts: Vec<Text>| Variable::Listed(texts, "; ");
    let changes = listed(changes.iter().map(|it| it.change.clone()).collect());
    if readers.is_empty() {
        return text!("project-breaks", name, changes);
    }
    let readers = readers.iter().map(|it| format!("`{it}`"));
    let readers = readers.collect::<Vec<_>>().join(", ");
    text!("project-breaks-readers", name, changes, readers)
}

#[cfg(test)]
mod tests;
