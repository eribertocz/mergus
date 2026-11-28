//! What a plan reads before its segments: the copied tables of sources and the seeds named by
//! the inputs of its steps, compared lowercase as references resolve (MG-REQ-0373).

use std::collections::BTreeSet;

use mergus_plan::Plan;
use mergus_project::{Seed, Source};
use mergus_source::{DeclaredTable, copied_tables};

use crate::{ReadProject, keeps_raw};

/// The source of every seed in `ops.loads`, so that a seed loads as `raw.seed__<name>`.
pub(crate) const SEED: &str = "seed";

/// One table the plan reads before its segments.
#[derive(Clone, Debug)]
pub(crate) enum Item<'a> {
    /// A copied table of a source; `raw` is false for a source with `raw = false`.
    Table {
        source: &'a Source,
        table: DeclaredTable,
        raw: bool,
    },
    /// A seed.
    Seed(&'a Seed),
}

impl Item<'_> {
    /// The lowercase name the models read the item by: `raw.<source>__<table>`, or
    /// `raw.seed__<name>`.
    pub(crate) fn table(&self) -> String {
        match self {
            Self::Table { source, table, .. } => table.raw(&source.name).current.to_lowercase(),
            Self::Seed(seed) => seed.table().to_lowercase(),
        }
    }
}

/// The declared table a seed loads as: named after the seed, lowercase, without a key or an
/// incremental column.
pub(crate) fn seed_table(seed: &Seed) -> DeclaredTable {
    DeclaredTable {
        name: seed.name.to_lowercase(),
        key: Vec::new(),
        incremental: None,
    }
}

/// The tables and seeds the steps of `plan` read, in order: the copied tables of each source
/// of the configuration, in the order of their names, then the seeds.
pub(crate) fn planned<'a>(project: &'a ReadProject, plan: &Plan) -> Vec<Item<'a>> {
    let read: BTreeSet<String> = plan
        .document()
        .steps
        .iter()
        .flat_map(|step| step.inputs.iter())
        .map(|input| input.to_lowercase())
        .collect();
    let mut items = Vec::new();
    for source in &project.configuration.sources {
        let raw = keeps_raw(source);
        for table in copied_tables(source) {
            let item = Item::Table { source, table, raw };
            if read.contains(&item.table()) {
                items.push(item);
            }
        }
    }
    items.extend(
        project
            .seeds
            .seeds
            .iter()
            .map(Item::Seed)
            .filter(|item| read.contains(&item.table())),
    );
    items
}
