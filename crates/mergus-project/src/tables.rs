//! The loaded tables of a project, each `raw.<table>` with the name of its connection or the one
//! its option `name` gives (MG-REQ-0387.2).

use std::collections::BTreeMap;

use mergus_contracts::text;
use serde_json::Value;

use crate::layout::RAW;
use crate::pauta::{Declaration, Fault, Rule, comparable, nfc};
use crate::{Configuration, ProjectError, Source, key_line};

/// The end of the name of the table with the changes of a loaded one (MG-REQ-0388.3).
pub const CHANGES: &str = "__changes";

/// One table that a connection loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedTable {
    /// The connection.
    pub source: String,
    /// The path of the file of the connection.
    pub path: String,
    /// The name of the table in the connection.
    pub table: String,
    /// The name of the table in the schema `raw`.
    pub name: String,
}

impl Source {
    /// The name in the schema `raw` of its table `table`: the one that its option `name` gives,
    /// else its own, in the form names are compared in.
    #[must_use]
    pub fn raw_name(&self, table: &str) -> String {
        let options = self.file.value.get("tables").and_then(|it| it.get(table));
        let name = options.and_then(|options| options.get("name"));
        nfc(name.and_then(Value::as_str).unwrap_or(table))
    }
}

impl LoadedTable {
    /// Its table, `raw.<table>`.
    #[must_use]
    pub fn raw(&self) -> String {
        format!("{RAW}.{}", self.name)
    }

    /// The table of its changes, `raw.<table>__changes`.
    #[must_use]
    pub fn changes(&self) -> String {
        format!("{RAW}.{}{CHANGES}", self.name)
    }

    /// Whether `name` is its table or that of its changes.
    #[must_use]
    pub fn is_called(&self, name: &str) -> bool {
        let name = comparable(name);
        [self.raw(), self.changes()]
            .iter()
            .any(|own| comparable(own) == name)
    }
}

impl Configuration {
    /// The tables that the connections load, in the order of their files.
    #[must_use]
    pub fn loaded_tables(&self) -> Vec<LoadedTable> {
        let mut found = Vec::new();
        for source in &self.sources {
            let tables = source.file.value.get("tables").and_then(Value::as_object);
            for table in tables.into_iter().flat_map(serde_json::Map::keys) {
                found.push(LoadedTable {
                    source: source.name.clone(),
                    path: source.file.path.clone(),
                    table: table.clone(),
                    name: source.raw_name(table),
                });
            }
        }
        found
    }

    /// The table of a connection, as the connection and its name there, that each loaded table and
    /// the table of its changes hold, by its name in the form names are compared in; a seed is a
    /// table of the connection `seed`.
    #[must_use]
    pub fn loaded_names(&self) -> BTreeMap<String, (String, String)> {
        let named = self.loaded_tables().into_iter().flat_map(|table| {
            let names = [table.raw(), table.changes()];
            let of = (table.source, table.table);
            names.map(|name| (comparable(&name), of.clone()))
        });
        let mut named: BTreeMap<_, _> = named.collect();
        let seeds = self.project.value.get("seeds").and_then(Value::as_object);
        for seed in seeds.into_iter().flat_map(serde_json::Map::keys) {
            let of = ("seed".to_owned(), seed.clone());
            named.insert(comparable(&format!("{RAW}.seed__{seed}")), of);
        }
        named
    }

    /// One problem for each loaded table whose name in `raw` an earlier one has: it names both,
    /// and the name that Mergus proposes for the second (MG-REQ-0387.2). `texts` gives the text of
    /// the file at a path, for the line.
    #[must_use]
    pub fn repeated_tables(&self, texts: &dyn Fn(&str) -> Option<String>) -> Vec<ProjectError> {
        let mut seen: BTreeMap<String, LoadedTable> = BTreeMap::new();
        let mut problems = Vec::new();
        for table in self.loaded_tables() {
            let key = comparable(&table.name);
            let Some(first) = seen.get(&key) else {
                seen.insert(key, table);
                continue;
            };
            let keys = ["tables", table.table.as_str()];
            problems.push(ProjectError::RepeatedTable {
                line: texts(&table.path)
                    .and_then(|text| key_line(&text, &keys))
                    .unwrap_or(1),
                proposed: format!("{}_{}", table.source, table.table),
                name: table.raw(),
                first: first.source.clone(),
                first_path: first.path.clone(),
                second: table.source,
                path: table.path,
                table: table.table,
            });
        }
        problems
    }

    /// The name of every table of `raw` that the project makes: what its connections load, with
    /// their changes, and its seeds.
    #[must_use]
    pub fn raw_tables(&self) -> Vec<String> {
        let mut known: Vec<String> = Vec::new();
        for table in self.loaded_tables() {
            known.extend([table.changes(), table.raw()]);
        }
        let seeds = self.project.value.get("seeds").and_then(Value::as_object);
        for seed in seeds.into_iter().flat_map(serde_json::Map::keys) {
            known.push(format!("{RAW}.seed__{seed}"));
        }
        known
    }

    /// `T217` for each external declaration of `declarations` whose table no connection loads: it
    /// is neither one of theirs, nor its changes, nor a seed.
    #[must_use]
    pub fn unloaded(&self, declarations: &[Declaration]) -> Vec<ProjectError> {
        let known = self.raw_tables();
        let external = declarations.iter().filter(|it| it.external);
        let missing = external.filter(|declaration| {
            let name = comparable(&declaration.name);
            !known.iter().any(|known| comparable(known) == name)
        });
        missing
            .map(|declaration| {
                let near = crate::closest_name(&declaration.name, known.iter().map(String::as_str));
                let detail = text!("project-pauta-not-loaded", table = &declaration.name);
                ProjectError::Pauta(Fault {
                    rule: Rule::T217,
                    path: declaration.path.clone(),
                    line: Some(declaration.line_of(&["name"])),
                    column: None,
                    detail: detail.suggesting(near),
                })
            })
            .collect()
    }
}
