//! What a plan reads before its segments: the copied tables of sources and the seeds named by
//! the inputs of its steps, compared as names are (MG-REQ-0608).

use std::collections::BTreeSet;

use mergus_ops::RawTable;
use mergus_plan::Plan;
use mergus_project::{Configuration, RAW, ReadProject, Seed, Source};
use mergus_source::{DeclaredTable, copied_tables};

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

/// The tables and seeds the steps of `plan` read, and those their checks look at, in order: the copied tables of each source
/// of the configuration, in the order of their names, then the seeds.
pub(crate) fn planned<'a>(project: &'a ReadProject, plan: &Plan) -> Vec<Item<'a>> {
    let steps = &plan.document().steps;
    let planned: BTreeSet<&str> = steps.iter().map(|step| step.model.as_str()).collect();
    let models = project.models.iter();
    let models = models.filter(|it| planned.contains(it.options.name.as_str()));
    let checked = models.flat_map(|model| model.declaration.referenced());
    let read = steps.iter().flat_map(|step| step.inputs.iter().cloned());
    let read: BTreeSet<String> = read
        .chain(checked)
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
        let raw = source.keeps_raw();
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

/// The tables that a trigger with a list of its own loads (MG-REQ-0733.8), each by its lowercase
/// name `raw.<table>`.
#[must_use]
pub fn own_schedule(configuration: &Configuration) -> BTreeSet<String> {
    let triggers = configuration.schedule().triggers;
    let named: BTreeSet<String> = triggers
        .into_iter()
        .filter_map(|trigger| trigger.load)
        .flat_map(|load| load.names().unwrap_or_default().to_vec())
        .collect();
    let tables = configuration.loaded_tables().into_iter();
    tables
        .filter(|table| {
            let names = [&table.source, &table.name, &table.raw()].map(|name| name.to_lowercase());
            named
                .iter()
                .any(|name| names.contains(&name.to_lowercase()))
        })
        .map(|table| table.raw().to_lowercase())
        .collect()
}

/// The tables of the `connections` of `configuration`, each by its lowercase name `raw.<table>`.
#[must_use]
pub fn tables_of(
    configuration: &Configuration,
    connections: &BTreeSet<String>,
) -> BTreeSet<String> {
    let tables = configuration.loaded_tables().into_iter();
    tables
        .filter(|table| connections.contains(&table.source))
        .map(|table| table.raw().to_lowercase())
        .collect()
}

/// The lowercase name `raw.<table>` of the table that a person names `given`, with its schema or
/// without; `None` when the project does not load it.
#[must_use]
pub fn declared_name(configuration: &Configuration, seeds: &[Seed], given: &str) -> Option<String> {
    let given = given.to_lowercase();
    let name = match given.split_once('.') {
        Some(_) => given,
        None => format!("{RAW}.{given}"),
    };
    declared_names(configuration, seeds).take(&name)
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
    use std::path::Path;

    use mergus_ports::FileSystem as _;
    use mergus_project::{ConfigFile, Configuration, Source, read_configuration};
    use mergus_sim::SimFileSystem;
    use mergus_source::DeclaredTable;

    use super::{Item, declared_name, own_schedule, tables_of};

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

    /// The project whose triggers are `triggers`, with the connections `erp` and `Bank`.
    fn configuration(triggers: &str) -> Configuration {
        let files = SimFileSystem::new();
        let of = |table: &str| {
            format!("kind = \"database\"\nconnection = {{ secret = \"erp\" }}\n[tables.{table}]\n")
        };
        for (path, text) in [
            ("project.toml", format!("name = \"sales\"\n{triggers}")),
            ("sources/erp.toml", of("Sales") + "[tables.items]\n"),
            ("sources/Bank.toml", of("rates")),
        ] {
            let path = Path::new("/p/code").join(path);
            files.create_dir_all(path.parent().unwrap()).unwrap();
            files.write(&path, text.as_bytes()).unwrap();
        }
        read_configuration(&files, Path::new("/p")).unwrap()
    }

    #[test]
    fn mg_req_0733_8_the_tables_with_a_schedule_of_their_own() {
        let own = |load: &str| {
            let trigger = format!("[[triggers]]\nname = \"a\"\ncron = \"0 6 * * *\"\n{load}\n");
            Vec::from_iter(own_schedule(&configuration(&trigger)))
        };
        assert_eq!(own(""), Vec::<String>::new());
        assert_eq!(own("load = \"all\""), Vec::<String>::new());
        assert_eq!(own("load = [\"SALES\"]"), ["raw.sales"]);
        assert_eq!(own("load = [\"raw.items\"]"), ["raw.items"]);
        assert_eq!(
            own("load = [\"bank\", \"items\"]"),
            ["raw.items", "raw.rates"]
        );
    }

    #[test]
    fn mg_req_0754_a_table_is_named_with_its_schema_or_without() {
        let configuration = configuration("");
        let of = |names: &[&str]| {
            let names = names.iter().map(|name| (*name).to_owned()).collect();
            Vec::from_iter(tables_of(&configuration, &names))
        };
        assert_eq!(of(&["erp"]), ["raw.items", "raw.sales"]);
        assert_eq!(of(&["Bank"]), ["raw.rates"]);
        assert_eq!(of(&["none"]), Vec::<String>::new());
        let named = |given: &str| declared_name(&configuration, &[], given);
        for given in ["sales", "SALES", "raw.sales", "Raw.Sales"] {
            assert_eq!(named(given).as_deref(), Some("raw.sales"), "{given}");
        }
        for given in ["sale", "gold.sales", "erp.sales"] {
            assert_eq!(named(given), None, "{given}");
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
