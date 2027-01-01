//! The first draft of a declaration (MG-REQ-0609): what Mergus knows of a table, written as Pauta
//! writes it, and what it does not know, said.

mod amend;

use mergus_contracts::{Text, text};
use mergus_load::KnownTable;
use mergus_ports::ResultColumn;
use mergus_project::yaml::quoted;
use mergus_project::{DataType, Declaration, PAUTA_VERSION, accepted_columns, read_declaration};

pub use amend::AmendedLine;

use super::same;

/// A declaration that Mergus writes from what it knows of a table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Draft {
    /// The name of the table.
    pub(super) name: String,
    /// The file of its SQL, beside the declaration; `None` for a loaded table.
    pub(super) code: Option<String>,
    /// Whether it is written that no store keeps it, `stored: false` (MG-REQ-0609.2).
    pub(super) computed: bool,
    /// The name that its code reads each table by, with the table.
    pub(super) inputs: Vec<(String, String)>,
    /// The columns that identify a row; empty when nothing says them.
    pub(super) key: Vec<String>,
    /// Its columns, in order.
    pub(super) columns: Vec<DraftColumn>,
}

/// One column of a [`Draft`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DraftColumn {
    /// Its name.
    pub(super) name: String,
    /// Its type.
    pub(super) data_type: DataType,
    /// Whether its values are about a person.
    pub(super) personal: bool,
    /// The name that raw has for it, when Pauta does not take it (MG-REQ-0609.7).
    pub(super) raw: Option<String>,
}

impl Draft {
    /// The draft of the loaded table `table`, and what it leaves out.
    pub(super) fn loaded(table: &KnownTable) -> (Self, Vec<Text>) {
        let (mut columns, mut left) = (Vec::new(), Vec::new());
        let accepted = accepted_columns(table.columns.iter().map(|it| it.name.as_str()));
        let mut key = Vec::new();
        for (column, name) in table.columns.iter().zip(accepted) {
            let is_in = |names: &[String]| names.iter().any(|it| same(it, &column.name));
            let Some(data_type) = DataType::of_table(&column.data_type) else {
                left.push(no_type(&table.name, column));
                continue;
            };
            if is_in(&table.key) {
                key.push(name.clone());
            }
            columns.push(DraftColumn {
                raw: (!same(&name, &column.name)).then(|| column.name.clone()),
                personal: is_in(&table.personal),
                name,
                data_type,
            });
        }
        // A key whose columns are not all there identifies nothing.
        if key.len() != table.key.len() {
            key.clear();
        }
        let draft = Self {
            name: table.name.clone(),
            key,
            columns,
            ..Self::default()
        };
        (draft, left)
    }

    /// Gives it the columns `given` of the result of its SQL, and returns what it leaves out: a
    /// column whose type or whose name Pauta does not take.
    pub(super) fn giving(&mut self, given: &[ResultColumn]) -> Vec<Text> {
        let mut left = Vec::new();
        for column in given {
            let name = accepted_columns([column.name.as_str()]).pop();
            let is_taken = self.columns.iter().any(|it| same(&it.name, &column.name));
            if is_taken || name.is_none_or(|name| !same(&name, &column.name)) {
                let (table, name) = (&self.name, &column.name);
                left.push(text!("upkeep-draft-no-name", table, name));
                continue;
            }
            match DataType::of_duckdb(&column.data_type) {
                Some(data_type) => self.columns.push(DraftColumn {
                    name: column.name.clone(),
                    data_type,
                    personal: false,
                    raw: None,
                }),
                None => left.push(no_type(&self.name, column)),
            }
        }
        left
    }

    /// It as a declaration at `path`, without the text of its code; `None` when Pauta does not take it, as
    /// one without columns.
    pub(super) fn declaration(&self, path: &str) -> Option<Declaration> {
        let has_columns = !self.columns.is_empty();
        has_columns
            .then(|| read_declaration(path, &self.text()))
            .flatten()
    }

    /// The text of the declaration.
    pub(super) fn text(&self) -> String {
        let mut text = format!("pauta: {PAUTA_VERSION}\nname: {}\n", quoted(&self.name));
        match &self.code {
            Some(code) => text.push_str(&format!("code: {{duckdb: {}}}\n", quoted(code))),
            None => text.push_str("external: true\n"),
        }
        if self.computed {
            text.push_str("stored: false\n");
        }
        if !self.inputs.is_empty() {
            text.push_str("inputs:\n");
            for input in &self.inputs {
                text.push_str(&format!("  {}\n", input_text(input)));
            }
        }
        if !self.key.is_empty() {
            let key: Vec<String> = self.key.iter().map(|name| quoted(name)).collect();
            text.push_str(&format!("key: [{}]\n", key.join(", ")));
        }
        text.push_str("columns:\n");
        for column in &self.columns {
            text.push_str(&format!("  {}\n", column.text()));
        }
        text
    }
}

impl DraftColumn {
    /// Its line in `columns`.
    fn text(&self) -> String {
        let (name, data_type) = (quoted(&self.name), type_text(&self.data_type));
        let mut more = String::new();
        if self.personal {
            more.push_str(", personal_data: true");
        }
        if let Some(raw) = &self.raw {
            more.push_str(&format!(", description: {}", quoted(raw)));
        }
        match more.is_empty() {
            true => format!("{name}: {data_type}"),
            false => format!("{name}: {{type: {data_type}{more}}}"),
        }
    }
}

/// The line of `inputs` of the name that the code reads `table` by.
fn input_text((local, table): &(String, String)) -> String {
    format!("{}: {}", quoted(local), quoted(table))
}

/// `data_type` as a declaration writes it, also inside `{ }`.
fn type_text(data_type: &DataType) -> String {
    match data_type {
        DataType::List(item) => format!("{{list: {}}}", type_text(item)),
        DataType::Map(key, value) => {
            let (key, value) = (type_text(key), type_text(value));
            format!("{{map: {{key: {key}, value: {value}}}}}")
        }
        DataType::Struct(fields) => {
            let fields = fields.iter();
            let fields = fields.map(|(name, it)| format!("{}: {}", quoted(name), type_text(it)));
            let fields: Vec<String> = fields.collect();
            format!("{{struct: {{{}}}}}", fields.join(", "))
        }
        simple => quoted(&simple.to_string()),
    }
}

/// That `table` has the column `column`, whose type Pauta has not.
fn no_type(table: &str, column: &ResultColumn) -> Text {
    text!(
        "upkeep-draft-no-type",
        table,
        column = &column.name,
        data_type = &column.data_type
    )
}
