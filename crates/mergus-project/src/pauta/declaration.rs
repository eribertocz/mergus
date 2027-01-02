//! A declaration with its short forms and its default values written out
//! (`vendor/pauta/spec/1-core.md`, section 3).

mod read;

use std::collections::BTreeSet;

use super::comparable;
use super::literal::Literal;
use super::trial::Example;
use super::types::DataType;
use super::yaml::{Node, quoted};

/// The name that DuckDB has in `code`.
pub const DUCKDB: &str = "duckdb";

/// The name by which the code of a check reads the table that it looks at.
pub const RESULT: &str = "result";

/// The kind of a check that is a query.
const QUERY: &str = "query";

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
    /// The tests of its calculation.
    pub examples: Vec<Example>,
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
    pub document: Node,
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
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// `allowed`, `range`, `reference`, `rows` or `query`.
    pub kind: String,
    /// The columns it looks at.
    pub columns: Vec<String>,
    /// The table and the columns that a `reference` looks for them in.
    pub to: Option<(String, Vec<String>)>,
    /// The values that `allowed` accepts.
    pub values: Vec<Literal>,
    /// The least that `range` or `rows` accepts.
    pub min: Option<Literal>,
    /// The most that `range` or `rows` accepts.
    pub max: Option<Literal>,
    /// The code of a `query`, one file for each engine.
    pub code: Vec<Code>,
    /// Whether what it finds is told and stops nothing: `severity: warn`.
    pub warns: bool,
    /// The check as the declaration writes it, on one line.
    pub text: String,
    /// The line it is declared on, from 1.
    pub line: usize,
}

impl CodeFile {
    /// Its name without its folder and its extension.
    #[must_use]
    pub fn stem(&self) -> &str {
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

    /// Whether one of its columns is of personal data.
    #[must_use]
    pub fn is_personal(&self) -> bool {
        let mut columns = self.columns.iter();
        columns.any(|column| column.personal_data == Some(true))
    }

    /// The columns its code returns: all of them, except the two that `history` adds.
    pub fn code_columns(&self) -> impl Iterator<Item = &Column> + Clone {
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

    /// The tables that must be ready before it: its inputs and those of its `reference` checks.
    pub(crate) fn reads(&self) -> impl Iterator<Item = &str> {
        let checked = self.checks.iter().filter_map(|check| check.to.as_ref());
        let checked = checked.map(|(table, _)| table.as_str());
        let checked = checked.filter(|table| *table != self.name);
        self.inputs
            .iter()
            .map(|input| input.table.as_str())
            .chain(checked)
    }

    /// The other tables that its `reference` checks look at (MG-REQ-0803.4).
    #[must_use]
    pub fn referenced(&self) -> BTreeSet<String> {
        let checks = self.checks.iter().filter_map(|check| check.to.as_ref());
        checks
            .map(|(table, _)| table.clone())
            .filter(|table| *table != self.name)
            .collect()
    }

    /// The declaration that the code of `check`, a `query`, is held to: it reads the table that is
    /// made, as [`RESULT`], and nothing else. `None` for any other check.
    #[must_use]
    pub fn of_check(&self, check: &Check) -> Option<Self> {
        (check.kind == QUERY).then(|| Self {
            inputs: vec![Input {
                local: RESULT.to_owned(),
                table: self.name.clone(),
                line: check.line,
                part: None,
            }],
            code: check.code.clone(),
            checks: Vec::new(),
            ..self.clone()
        })
    }

    /// Every check of the data of the table, as its text and its line: that of its key, those of
    /// the columns that are never empty, and its `checks` (MG-REQ-0808.2).
    #[must_use]
    pub fn promises(&self) -> Vec<(String, usize)> {
        let key = self.key.as_ref().map(|key| {
            let key: Vec<String> = key.iter().map(|name| quoted(name)).collect();
            (format!("key: [{}]", key.join(", ")), self.line_of(&["key"]))
        });
        let required = self.never_empty().map(|column| {
            let text = format!("{}: {{required: true}}", quoted(&column.name));
            (text, column.line)
        });
        let checks = self.checks.iter();
        let checks = checks.map(|check| (check.text.clone(), check.line));
        key.into_iter().chain(required).chain(checks).collect()
    }

    /// The columns that are never empty: the `required` ones and those of the key.
    pub fn never_empty(&self) -> impl Iterator<Item = &Column> {
        let key: Vec<String> = self.key.iter().flatten().map(|it| comparable(it)).collect();
        let columns = self.columns.iter();
        columns.filter(move |it| it.required || key.contains(&comparable(&it.name)))
    }

    /// Whether it is that of the code of a check, which reads the table itself.
    pub(super) fn is_of_check(&self) -> bool {
        matches!(self.inputs.as_slice(), [input] if input.table == self.name)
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

    /// Everything that the file says, on one line: no comment nor form of it changes it.
    #[must_use]
    pub fn written(&self) -> String {
        self.document.on_one_line()
    }
}
