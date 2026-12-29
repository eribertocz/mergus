//! What a plan reads before its segments: the copied tables of sources and the seeds named by
//! the inputs of its steps, compared lowercase as references resolve (MG-REQ-0373).

use std::collections::BTreeSet;

use mergus_ops::RawTable;
use mergus_plan::Plan;
use mergus_project::{ReadProject, Seed, Source};
use mergus_source::{DeclaredTable, copied_tables};

use crate::keeps_raw;

/// The source of every seed in `mergus.loads`, so that a seed loads as `raw.seed__<name>`.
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

    /// The source and the table its rows of the registries name.
    pub(crate) fn recorded(&self) -> RawTable {
        match self {
            Self::Table { source, table, .. } => (source.name.clone(), table.name.clone()),
            Self::Seed(seed) => (SEED.to_owned(), seed_table(seed).name),
        }
    }

    /// Every lowercase name the models can read the item by: a table kept in raw also as
    /// `raw.<source>__<table>__changes`.
    pub(crate) fn names(&self) -> Vec<String> {
        match self {
            Self::Table {
                source,
                table,
                raw: true,
            } => {
                let names = table.raw(&source.name);
                vec![names.current.to_lowercase(), names.changes.to_lowercase()]
            }
            Self::Table { .. } | Self::Seed(_) => vec![self.table()],
        }
    }
}

/// The `location` of `source` when it is a `files` source, whose tables are loaded from the
/// files under it (MG-REQ-0452); `None` for any other source.
pub(crate) fn file_location(source: &Source) -> Option<&str> {
    let text = |key: &str| {
        source
            .file
            .value
            .get(key)
            .and_then(serde_json::Value::as_str)
    };
    (text("kind") == Some("files")).then(|| text("location").unwrap_or_default())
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
            if item.names().iter().any(|name| read.contains(name)) {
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

#[cfg(test)]
mod tests {
    use mergus_project::{ConfigFile, Source};
    use mergus_source::DeclaredTable;

    use super::Item;

    fn source() -> Source {
        Source {
            name: "ERP".to_owned(),
            file: ConfigFile {
                path: "code/sources/ERP.toml".to_owned(),
                canonical: String::new(),
                value: serde_json::Value::Null,
            },
        }
    }

    fn table() -> DeclaredTable {
        DeclaredTable {
            name: "Sales".to_owned(),
            key: Vec::new(),
            incremental: None,
        }
    }

    #[test]
    fn a_table_kept_in_raw_is_read_also_by_its_changes() {
        let source = source();
        let kept = Item::Table {
            source: &source,
            table: table(),
            raw: true,
        };
        assert_eq!(kept.names(), ["raw.erp__sales", "raw.erp__sales__changes"]);
        let off = Item::Table {
            source: &source,
            table: table(),
            raw: false,
        };
        assert_eq!(off.names(), ["raw.erp__sales"]);
    }
}
