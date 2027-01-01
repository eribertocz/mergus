//! The whole project, as stage 1 of a run gives it (MG-REQ-0701).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::{
    Configuration, Declaration, Identifier, Layout, ModelOptions, ProjectWarning, Query, Seeds,
};

/// One model of the read project.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadModel {
    /// Its effective options.
    pub options: ModelOptions,
    /// What it says of its table.
    pub declaration: Declaration,
    /// Its stable identifier.
    pub identifier: Identifier,
    /// The text of its code.
    pub code: String,
    /// What its SQL reads; `None` for a model in Python.
    pub query: Option<Query>,
    /// The code its fingerprint and definition hash take: its parsed tree for a
    /// `.sql` model, its text for a `.py` one (MG-REQ-1204.1, MG-REQ-1204.2).
    pub definition_code: String,
    /// The texts of its tests its fingerprint and definition hash take (MG-REQ-0391.3).
    pub tests: Vec<String>,
    /// The tables it reads, each once, in the order of their names.
    pub inputs: Vec<String>,
}

/// The output of stage 1: the project in canonical form.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadProject {
    /// The project root.
    pub root: PathBuf,
    /// Its layout.
    pub layout: Layout,
    /// `project.toml` and the source files.
    pub configuration: Configuration,
    /// Its models, in walking order.
    pub models: Vec<ReadModel>,
    /// Its seeds.
    pub seeds: Seeds,
    /// Whether its `.py` models were read with the project's Python; without, what they
    /// read is unknown.
    pub python_read: bool,
    /// The Python functions its `.py` models and the `lib` modules they import apply to rows,
    /// each once (MG-REQ-0689).
    pub warnings: Vec<ProjectWarning>,
}

impl ReadModel {
    /// The table of each input by its local name (MG-REQ-0388).
    #[must_use]
    pub fn tables(&self) -> BTreeMap<String, String> {
        let inputs = self.declaration.inputs.iter();
        inputs
            .map(|it| (it.local.clone(), it.table.clone()))
            .collect()
    }
}

impl ReadProject {
    /// The declaration of the table `name`.
    #[must_use]
    pub fn declaration(&self, name: &str) -> Option<&Declaration> {
        self.layout.declarations.iter().find(|it| it.name == name)
    }

    /// Whether a column that `model` gives or reads, also through a table that is not stored, is of
    /// personal data: then no message may hold a value of a table
    /// (`vendor/pauta/spec/1-core.md`).
    #[must_use]
    pub fn is_personal(&self, model: &ReadModel) -> bool {
        let personal = |it: &Declaration| {
            let mut columns = it.columns.iter();
            columns.any(|column| column.personal_data == Some(true))
        };
        let (mut seen, mut pending) = (BTreeSet::new(), vec![&model.declaration]);
        while let Some(declaration) = pending.pop() {
            if personal(declaration) {
                return true;
            }
            let read = declaration.inputs.iter();
            let read = read.filter_map(|input| self.declaration(&input.table));
            for table in read.filter(|table| seen.insert(table.name.as_str())) {
                if !table.stored {
                    pending.push(table);
                } else if personal(table) {
                    return true;
                }
            }
        }
        false
    }
}
