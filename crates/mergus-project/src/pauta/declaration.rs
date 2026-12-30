//! A declaration with its short forms and its default values written out
//! (`vendor/pauta/spec/1-core.md`, section 3).

use super::types::DataType;
use super::yaml::{Entry, Node};

/// The name that DuckDB has in `code`.
pub const DUCKDB: &str = "duckdb";

/// The name that Python has in `code`.
pub(crate) const PYTHON: &str = "python";

/// One `<table>.model.yaml`: which table comes out, and from what.
#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    /// The path of the file, relative to the project root, separated by `/`.
    pub path: String,
    /// The name of the table, `<schema>.<table>`.
    pub name: String,
    /// Whether someone outside the project fills the table.
    pub external: bool,
    /// Its columns, in the order written.
    pub columns: Vec<Column>,
    /// The tables it reads, in the order written.
    pub inputs: Vec<Input>,
    /// Its code, one file for each engine or language.
    pub code: Vec<Code>,
    /// The columns that identify a row; empty when the table has one row, `None` when nothing is
    /// promised.
    pub key: Option<Vec<String>>,
    /// Whether it is stored, or computed when it is read.
    pub stored: bool,
    /// Whether the same inputs give the same table.
    pub repeatable: bool,
    /// How it is computed by parts.
    pub parts: Option<Parts>,
    /// How every version of its rows is kept.
    pub history: Option<History>,
    /// The checks of its data.
    pub checks: Vec<Check>,
    /// The tests of its calculation, by name.
    pub examples: Vec<String>,
    /// What the table holds.
    pub description: Option<String>,
    /// Who answers for it.
    pub owner: Option<String>,
    /// The tags to find it by.
    pub tags: Vec<String>,
    /// The extensions without which the table would be another one.
    pub requires: Vec<String>,
    /// The paths of every file of code it names, that of its checks included.
    pub(crate) files: Vec<String>,
    /// The document as written, for the lines and the values of the rules.
    pub(crate) document: Node,
}

/// One column of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// Its name, as written.
    pub name: String,
    /// The line it is declared on, from 1.
    pub line: usize,
    /// Its type.
    pub data_type: DataType,
    /// Whether it is never empty.
    pub required: bool,
    /// Whether its values are about a person; `None` when nobody said.
    pub personal_data: Option<bool>,
    /// What it holds.
    pub description: Option<String>,
}

/// One table that a model reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    /// The name that the code reads it by.
    pub local: String,
    /// The table, as written.
    pub table: String,
    /// The line it is declared on, from 1.
    pub line: usize,
    /// The columns that separate it into parts; `None` when it is read whole.
    pub part: Option<Vec<String>>,
}

/// The code of a model for one engine or language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    /// The engine or the language, such as `duckdb`.
    pub engine: String,
    /// The file with the calculation.
    pub file: CodeFile,
    /// The function that a Python file has the calculation in; `model` when it does not say.
    pub function: String,
    /// The other Python files that it imports.
    pub includes: Vec<CodeFile>,
}

/// One file of code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeFile {
    /// Its path as the declaration writes it.
    pub written: String,
    /// Its path relative to the project root, separated by `/`.
    pub path: String,
    /// Its text.
    pub text: String,
}

/// How a table is computed by parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parts {
    /// The columns of the result that separate them.
    pub by: Vec<String>,
    /// The unit of time of each one.
    pub every: Option<String>,
    /// The time zone of their edges.
    pub timezone: String,
}

/// How a table keeps every version of its rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    /// The columns that identify what changes.
    pub by: Vec<String>,
    /// The column with the start of each version.
    pub valid_from: String,
    /// The column with its end.
    pub valid_to: String,
}

/// One check of the data of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// `allowed`, `range`, `reference`, `rows` or `query`.
    pub kind: String,
    /// The columns it looks at.
    pub columns: Vec<String>,
    /// The table and the columns that a `reference` looks for them in.
    pub to: Option<(String, Vec<String>)>,
}

impl CodeFile {
    /// Its name without its folder and its extension.
    pub(crate) fn stem(&self) -> &str {
        let name = self.path.rsplit('/').next().unwrap_or(&self.path);
        name.rsplit_once('.').map_or(name, |(stem, _)| stem)
    }
}

impl Declaration {
    /// Its schema: all that is before the last dot of its name.
    #[must_use]
    pub fn schema(&self) -> &str {
        self.name.rsplit_once('.').map_or("", |(schema, _)| schema)
    }

    /// Its table: the last part of its name.
    #[must_use]
    pub fn table(&self) -> &str {
        self.name
            .rsplit_once('.')
            .map_or(&self.name, |(_, table)| table)
    }

    /// The column `name`, as written.
    #[must_use]
    pub fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|column| column.name == name)
    }

    /// It with the name `name` and the inputs `inputs`, as the one of a step of its code.
    #[must_use]
    pub fn of_step(&self, name: &str, inputs: Vec<Input>) -> Self {
        Self {
            name: name.to_owned(),
            inputs,
            ..self.clone()
        }
    }

    /// Puts `text` in the place of its SQL, as when one part of it is computed.
    pub fn with_code(&mut self, text: &str) {
        let mut codes = self.code.iter_mut();
        if let Some(code) = codes.find(|code| code.engine == super::DUCKDB) {
            text.clone_into(&mut code.file.text);
        }
    }

    /// The columns its code returns: all of them, except the two that `history` adds.
    pub fn code_columns(&self) -> impl Iterator<Item = &Column> {
        let added = self
            .history
            .as_ref()
            .map(|it| [&it.valid_from, &it.valid_to]);
        self.columns
            .iter()
            .filter(move |column| !added.is_some_and(|added| added.contains(&&column.name)))
    }

    /// The code of `engine`, when it has one.
    #[must_use]
    pub fn code_of(&self, engine: &str) -> Option<&Code> {
        self.code.iter().find(|code| code.engine == engine)
    }

    /// The tables that must be ready before it: its inputs and those of its `reference` checks,
    /// each with the line that names it.
    pub(crate) fn reads(&self) -> impl Iterator<Item = &str> {
        let checked = self.checks.iter().filter_map(|check| check.to.as_ref());
        let checked = checked.map(|(table, _)| table.as_str());
        let checked = checked.filter(|table| *table != self.name);
        self.inputs
            .iter()
            .map(|input| input.table.as_str())
            .chain(checked)
    }

    /// The line of the key at `keys`, a path from the root of the document, or of the last of
    /// them that is there.
    #[must_use]
    pub fn line_of(&self, keys: &[&str]) -> usize {
        let mut node = &self.document;
        let mut line = node.line;
        for key in keys {
            let Some(entry) = node.entries().iter().find(|entry| entry.key == *key) else {
                break;
            };
            line = entry.line;
            node = &entry.value;
        }
        line
    }

    /// The declaration of `document`, which the schema accepts, at `path`; its code comes later.
    /// `None` when a type of a column has more decimals than digits.
    pub(super) fn of(path: &str, document: Node) -> Option<Self> {
        let text = |key: &str| Some(document.get(key)?.text()?.to_owned());
        let texts = |key: &str| document.get(key).map(names);
        let parts = document.get("parts").map(|parts| Parts {
            by: parts.get("by").map(names).unwrap_or_default(),
            every: owned(parts, "every"),
            timezone: owned(parts, "timezone").unwrap_or_else(|| "UTC".to_owned()),
        });
        let history = document.get("history").map(|history| History {
            by: history.get("by").map(names).unwrap_or_default(),
            valid_from: owned(history, "valid_from").unwrap_or_default(),
            valid_to: owned(history, "valid_to").unwrap_or_default(),
        });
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
        Some(Self {
            path: path.to_owned(),
            name: text("name").unwrap_or_default(),
            external: bool("external").unwrap_or(false),
            columns: columns.iter().map(column).collect::<Option<_>>()?,
            inputs: inputs.iter().map(|entry| input(entry, by)).collect(),
            code: Vec::new(),
            files: Vec::new(),
            key: texts("key"),
            stored: bool("stored").unwrap_or(true),
            repeatable: bool("repeatable").unwrap_or(true),
            checks: checks.iter().map(check).collect(),
            examples: examples.iter().filter_map(|it| owned(it, "name")).collect(),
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

/// The text of the key `key` of `node`.
fn owned(node: &Node, key: &str) -> Option<String> {
    Some(node.get(key)?.text()?.to_owned())
}

/// The names `node` writes: one, or a list of them.
pub(super) fn names(node: &Node) -> Vec<String> {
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

/// The check that `node` writes.
fn check(node: &Node) -> Check {
    let columns = node.get("column").or_else(|| node.get("columns"));
    let to = node.get("to").map(|to| {
        let columns = to.get("columns").map(names).unwrap_or_default();
        (owned(to, "table").unwrap_or_default(), columns)
    });
    Check {
        kind: owned(node, "type").unwrap_or_default(),
        columns: columns.map(names).unwrap_or_default(),
        to,
    }
}
