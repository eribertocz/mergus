//! The files of a model as a person writes them, for the projects of the tests: its declaration
//! in Pauta and its code (MG-REQ-0600).

use std::fmt::Write as _;

/// A table of a project as its files say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenModel {
    name: String,
    folder: String,
    fields: String,
    code: Option<(&'static str, String)>,
}

impl WrittenModel {
    /// The model `name` with the query `sql`. Each of `inputs` is `<local name>: <table>`, or a
    /// table alone that is read by its own name, and each of `columns` is `<name>: <type>`.
    #[must_use]
    pub fn sql(name: &str, inputs: &[&str], columns: &[&str], sql: &str) -> Self {
        Self::of(name, inputs, columns, ("duckdb", sql))
    }

    /// The model `name` with the Python file `code`, whose function is `function`, as
    /// [`WrittenModel::sql`] says.
    #[must_use]
    pub fn python(
        name: &str,
        inputs: &[&str],
        columns: &[&str],
        (function, code): (&str, &str),
    ) -> Self {
        let mut written = Self::of(name, inputs, columns, ("python", code));
        let table = written.table().to_owned();
        let whole = format!("code: {{python: {table}.py}}\n");
        let named = format!("code: {{python: {{file: {table}.py, function: {function}}}}}\n");
        written.fields = written.fields.replace(&whole, &named);
        written
    }

    /// The declaration of the loaded table `name`, `raw.<table>`, with `columns`.
    #[must_use]
    pub fn external(name: &str, columns: &[&str]) -> Self {
        Self {
            name: name.to_owned(),
            folder: "code/sources".to_owned(),
            fields: format!("external: true\n{}", block("columns", columns)),
            code: None,
        }
    }

    /// The model `name` with `code` for an engine.
    fn of(name: &str, inputs: &[&str], columns: &[&str], code: (&'static str, &str)) -> Self {
        let mut written = Self {
            name: name.to_owned(),
            folder: "code/models".to_owned(),
            fields: String::new(),
            code: Some((code.0, code.1.to_owned())),
        };
        let table = written.table();
        let inputs: Vec<String> = inputs.iter().map(|input| named(input)).collect();
        let inputs: Vec<&str> = inputs.iter().map(String::as_str).collect();
        let extension = if code.0 == "duckdb" { "sql" } else { "py" };
        written.fields = format!(
            "{}code: {{{}: {table}.{extension}}}\n{}",
            block("inputs", &inputs),
            code.0,
            block("columns", columns)
        );
        written
    }

    /// The same table with its files in `folder`, relative to the project.
    #[must_use]
    pub fn at(mut self, folder: &str) -> Self {
        folder.clone_into(&mut self.folder);
        self
    }

    /// The same table with `line` in its declaration, such as `key: [id]`.
    #[must_use]
    pub fn with(mut self, line: &str) -> Self {
        self.fields.push_str(line);
        self.fields.push('\n');
        self
    }

    /// The files of the table: the path of each, relative to the project, and its text.
    #[must_use]
    pub fn files(&self) -> Vec<(String, String)> {
        let start = format!("{}/{}", self.folder, self.table());
        let declaration = format!("pauta: 1\nname: {}\n{}", self.name, self.fields);
        let mut files = vec![(format!("{start}.model.yaml"), declaration)];
        if let Some((engine, code)) = &self.code {
            let extension = if *engine == "duckdb" { "sql" } else { "py" };
            files.push((format!("{start}.{extension}"), code.clone()));
        }
        files
    }

    /// The last part of its name.
    fn table(&self) -> &str {
        let (_, table) = self.name.rsplit_once('.').unwrap_or(("", &self.name));
        table
    }
}

/// `input` with its local name: the last part of the name of its table when it has none.
fn named(input: &str) -> String {
    let table = input.rsplit_once('.').map_or(input, |(_, table)| table);
    match input.contains(": ") {
        true => input.to_owned(),
        false => format!("{table}: {input}"),
    }
}

/// The field `name` with one line for each of `lines`; nothing when there is none.
fn block(name: &str, lines: &[&str]) -> String {
    let mut block = String::new();
    if !lines.is_empty() {
        let _ = writeln!(block, "{name}:");
    }
    for line in lines {
        let _ = writeln!(block, "  {line}");
    }
    block
}

#[cfg(test)]
mod tests {
    use super::WrittenModel;

    #[test]
    fn mg_req_0600_the_files_of_a_model_are_its_declaration_and_its_code() {
        let written = WrittenModel::sql(
            "gold.sales",
            &["raw.orders", "c: raw.customers"],
            &["id: bigint"],
            "SELECT id FROM orders",
        );
        let files = written.with("key: [id]").at("code/models/shop").files();
        assert_eq!(files.len(), 2);
        assert_eq!(
            files[0],
            (
                "code/models/shop/sales.model.yaml".to_owned(),
                "pauta: 1\nname: gold.sales\ninputs:\n  orders: raw.orders\n  \
                 c: raw.customers\ncode: {duckdb: sales.sql}\ncolumns:\n  id: bigint\nkey: [id]\n"
                    .to_owned()
            )
        );
        assert_eq!(files[1].0, "code/models/shop/sales.sql");
        let python = WrittenModel::python("gold.a", &[], &["id: bigint"], ("sales", "x"));
        let files = python.files();
        assert!(
            files[0]
                .1
                .contains("code: {python: {file: a.py, function: sales}}\n")
        );
        assert_eq!(files[1].0, "code/models/a.py");
        let external = WrittenModel::external("raw.orders", &["id: bigint"]).files();
        let text = "pauta: 1\nname: raw.orders\nexternal: true\ncolumns:\n  id: bigint\n";
        assert_eq!(
            external,
            [("code/sources/orders.model.yaml".to_owned(), text.to_owned())]
        );
    }
}
