//! Where the rows of a model are once it ran (MG-REQ-0640), and what the project hears of a model
//! whose place among the layers is not the usual one (MG-REQ-0392).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::text;
use serde_json::Value;

use crate::{
    Configuration, DUCKDB, Declaration, Fault, Model, ProjectWarning, ReadProject, Rule, Source,
    comparable,
};

/// The schema of what cleans, joins and computes.
const INTERMEDIATE: &str = "intermediate";

/// Where the rows of a model are once it ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// In a table of the store (MG-REQ-0640.1).
    Table,
    /// Nowhere: a view of the store computes them for who reads it (MG-REQ-0640.2).
    View,
    /// In the run that needs them, which drops them: no other program sees them (MG-REQ-0640.2).
    Run,
}

/// The tables of a project, by where their rows are.
struct Places<'p> {
    declarations: &'p [Declaration],
    /// The raw tables that are read in their source, in the form names are compared in.
    in_place: BTreeSet<String>,
}

impl<'p> Places<'p> {
    fn new(declarations: &'p [Declaration], configuration: &Configuration) -> Self {
        let sources = configuration.sources.iter();
        let live: BTreeSet<&str> = sources
            .filter(|source| !source.keeps_raw())
            .map(|source| source.name.as_str())
            .collect();
        let tables = configuration.loaded_tables().into_iter();
        let in_place = tables.filter(|table| live.contains(table.source.as_str()));
        Self {
            declarations,
            in_place: in_place.map(|table| comparable(&table.raw())).collect(),
        }
    }

    fn named(&self, name: &str) -> Option<&'p Declaration> {
        self.declarations.iter().find(|it| it.name == name)
    }

    /// Where the rows of `declaration` are. A view of the store reads only what the store has.
    fn of(&self, declaration: &Declaration) -> Kept {
        if declaration.stored {
            return Kept::Table;
        }
        let (mut seen, mut pending) = (BTreeSet::new(), vec![declaration]);
        while let Some(found) = pending.pop() {
            if found.code_of(DUCKDB).is_none() {
                return Kept::Run;
            }
            for input in &found.inputs {
                if self.in_place.contains(&comparable(&input.table)) {
                    return Kept::Run;
                }
                let read = self.named(&input.table);
                let read = read.filter(|it| !it.external && !it.stored);
                pending.extend(read.filter(|it| seen.insert(it.name.as_str())));
            }
        }
        Kept::View
    }
}

impl Source {
    /// Whether it keeps its loads in raw: it does unless it sets `raw = false` (MG-REQ-0517).
    #[must_use]
    pub fn keeps_raw(&self) -> bool {
        self.file.value.get("raw").and_then(Value::as_bool) != Some(false)
    }
}

impl ReadProject {
    /// Where the rows of each model are once it ran, by its name.
    #[must_use]
    pub fn kept(&self) -> BTreeMap<&str, Kept> {
        let places = Places::new(&self.layout.declarations, &self.configuration);
        let models = self.models.iter().map(|model| &model.declaration);
        let kept = models.map(|declaration| (declaration.name.as_str(), places.of(declaration)));
        kept.collect()
    }
}

/// `T214` for each model of gold whose rows no report could read: it is not stored, and the store
/// cannot compute it either (MG-REQ-0640.3).
#[must_use]
pub fn unread_gold(declarations: &[Declaration], configuration: &Configuration) -> Vec<Fault> {
    let places = Places::new(declarations, configuration);
    let gold = declarations
        .iter()
        .filter(|it| Model::is_published(&it.name));
    let unread = gold.filter(|it| !it.external && places.of(it) == Kept::Run);
    unread
        .map(|declaration| Fault {
            rule: Rule::T214,
            path: declaration.path.clone(),
            line: Some(declaration.line_of(&["stored"])),
            column: None,
            detail: match declaration.code_of(DUCKDB) {
                None => text!("project-gold-python-not-stored", name = &declaration.name),
                Some(_) => text!("project-gold-not-in-store", name = &declaration.name),
            },
        })
        .collect()
}

/// The warning of each model of gold that is not stored (MG-REQ-0640.3), and of each model of
/// `intermediate` for each table of gold that it reads (MG-REQ-0392.1).
#[must_use]
pub fn layer_warnings(declarations: &[Declaration]) -> Vec<ProjectWarning> {
    let mut found = Vec::new();
    for declaration in declarations.iter().filter(|it| !it.external) {
        let (path, name) = (&declaration.path, &declaration.name);
        if Model::is_published(name) {
            if !declaration.stored {
                found.push(ProjectWarning::GoldNotStored {
                    path: path.clone(),
                    line: declaration.line_of(&["stored"]),
                    name: name.clone(),
                });
            }
            continue;
        }
        let schema = name.split('.').next().unwrap_or_default();
        if comparable(schema) != INTERMEDIATE {
            continue;
        }
        let inputs = declaration.inputs.iter();
        let gold = inputs.filter(|input| Model::is_published(&input.table));
        found.extend(gold.map(|input| ProjectWarning::ReadsGold {
            path: path.clone(),
            line: input.line,
            name: name.clone(),
            table: input.table.clone(),
        }));
    }
    found
}
