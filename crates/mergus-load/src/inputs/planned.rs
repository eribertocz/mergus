//! What a plan reads before its segments: the copied tables of sources and the seeds named by
//! the inputs of its steps, compared as names are (MG-REQ-0608).

use std::collections::BTreeSet;

use mergus_ops::RawTable;
use mergus_plan::Plan;
use mergus_project::{Configuration, ReadProject, Seed, Source};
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
    /// The lowercase name the models read the item by: `raw.<table>`, or
    /// `raw.seed__<name>`.
    pub(crate) fn table(&self) -> String {
        match self {
            Self::Table { table, .. } => table.raw().current.to_lowercase(),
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

    /// The table it is declared as.
    pub(crate) fn declared(&self) -> DeclaredTable {
        match self {
            Self::Table { table, .. } => table.clone(),
            Self::Seed(seed) => seed_table(seed),
        }
    }

    /// Whether it is read in place, so that no load of it is recorded in the store.
    pub(crate) fn is_raw_off(&self) -> bool {
        matches!(self, Self::Table { source, raw: false, .. } if file_location(source).is_none())
    }

    /// Every lowercase name the models can read the item by: a table kept in raw also as
    /// `raw.<table>__changes`.
    pub(crate) fn names(&self) -> Vec<String> {
        match self {
            Self::Table {
                table, raw: true, ..
            } => {
                let names = table.raw();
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
        raw_name: format!("seed__{}", seed.name.to_lowercase()),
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
    chosen(&project.configuration, &project.seeds.seeds, Some(&read))
}

/// The copied tables of each source of `configuration`, in the order of their names, then `seeds`:
/// those that are read by a name of `wanted`, or all without it.
pub(crate) fn chosen<'a>(
    configuration: &'a Configuration,
    seeds: &'a [Seed],
    wanted: Option<&BTreeSet<String>>,
) -> Vec<Item<'a>> {
    let is_wanted = |item: &Item<'_>| {
        wanted.is_none_or(|wanted| item.names().iter().any(|name| wanted.contains(name)))
    };
    let mut items = Vec::new();
    for source in &configuration.sources {
        let raw = keeps_raw(source);
        for table in copied_tables(source) {
            let item = Item::Table { source, table, raw };
            if is_wanted(&item) {
                items.push(item);
            }
        }
    }
    items.extend(seeds.iter().map(Item::Seed).filter(is_wanted));
    items
}

/// Every table and seed, by its lowercase name `raw.<table>`.
#[must_use]
pub fn declared_names(configuration: &Configuration, seeds: &[Seed]) -> BTreeSet<String> {
    let items = chosen(configuration, seeds, None);
    items.iter().map(Item::table).collect()
}

/// The tables of `configuration` that a person said the models can go on without, with
/// `optional = true` (MG-REQ-0755.2), each by its lowercase name `raw.<table>`.
#[must_use]
pub fn optional_tables(configuration: &Configuration) -> BTreeSet<String> {
    let optional = |source: &Source, table: &str| {
        let tables = source.file.value.get("tables");
        let table = tables.and_then(|tables| tables.get(table));
        table.and_then(|table| table.get("optional")) == Some(&serde_json::Value::Bool(true))
    };
    let sources = configuration.sources.iter();
    sources
        .flat_map(|source| {
            let tables = copied_tables(source).into_iter();
            tables.filter(move |table| optional(source, &table.name))
        })
        .map(|table| table.raw().current.to_lowercase())
        .collect()
}

/// The tables and seeds that are read by one of `names`, each by its lowercase name
/// `raw.<table>`.
#[must_use]
pub fn tables_read(
    configuration: &Configuration,
    seeds: &[Seed],
    names: &BTreeSet<String>,
) -> BTreeSet<String> {
    let items = chosen(configuration, seeds, Some(names));
    items.iter().map(Item::table).collect()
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
            raw_name: "Sales".to_owned(),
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
        assert_eq!(kept.names(), ["raw.sales", "raw.sales__changes"]);
        let off = Item::Table {
            source: &source,
            table: table(),
            raw: false,
        };
        assert_eq!(off.names(), ["raw.sales"]);
    }
}
