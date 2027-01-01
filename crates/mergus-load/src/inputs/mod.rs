//! The inputs of a run: [`RawLoads`] loads the tables and seeds of raw, before any model is
//! planned (MG-REQ-0754), and [`RunInputs`] gives the models what they read of it, with its
//! columns.

use mergus_contracts::Text;
mod described;
mod error;
mod known;
mod load;
mod loading;
mod open;
mod planned;
mod recording;
mod registries;
mod seed;
mod seed_csv;
mod sheets;
mod tokens;

use std::collections::BTreeMap;
use std::path::Path;

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_plan::Plan;
use mergus_ports::{Clock, Database, FileSystem, Random, ResultColumn};
use mergus_project::{ReadProject, Source};
use mergus_source::{DeclaredTable, LateRows, SourceCare};

use crate::SqlCatalog;
use crate::store_open::raw_failure;

pub use error::InputError;
pub use known::{KnownTable, known_tables};
pub use loading::{Attach, InputStores, Loadable, RawLoads, Wanted};
pub use open::CatalogSecrets;
pub use tokens::{RawRead, TableState};

use described::{described, raw_columns};
pub(crate) use planned::file_location;
use planned::{Item, planned};
pub use planned::{
    declared_name, declared_names, optional_tables, own_schedule, tables_of, tables_read,
};
pub(crate) use registries::Registries;

/// What the loads of a run report besides the PII detector.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadReport {
    /// The report lines, in the order of the loads: each name stored under a numbered raw
    /// name (MG-REQ-0408, MG-REQ-0455.3), and `no files match <globs>` for a file table no
    /// file matches (MG-REQ-0452.5).
    pub lines: Vec<Text>,
    /// The very late rows each `compare` found, each an `MG-0412` warning (MG-REQ-0420).
    pub late: Vec<LateRows>,
}

/// The ports the inputs of a run use.
#[derive(Clone, Copy)]
pub struct InputPorts<'a> {
    /// The DuckDB that casts the seeds.
    pub database: &'a dyn Database,
    /// The project's files, which hold the seeds.
    pub files: &'a dyn FileSystem,
    /// The wall clock: `_extracted_at` and the duration of each load.
    pub clock: &'a dyn Clock,
    /// The bits of each new load id.
    pub random: &'a dyn Random,
    /// The environment the run plans for, which sets the load put on each source
    /// (MG-REQ-0427).
    pub environment: &'a str,
    /// The work folder of the project, where the loads keep what they read until it is in the
    /// store (MG-REQ-0469.1).
    pub work: &'a Path,
}

/// A table of a source with `raw = false`, which the models that read it read from the
/// source itself, under the name of its raw table (MG-REQ-0517).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawOffTable {
    /// The name the models read it by, `raw.<table>`.
    pub table: String,
    /// The source.
    pub source: String,
    /// The declared table of the source.
    pub source_table: String,
}

impl RawOffTable {
    /// `table` of `source`, which the models read as `name`.
    fn of(name: String, source: &Source, table: &DeclaredTable) -> Self {
        Self {
            table: name,
            source: source.name.clone(),
            source_table: table.name.clone(),
        }
    }
}

/// What the models of a plan read: raw as one version of the store holds it, and the sources that
/// are read in place of it.
pub struct RunInputs<'a> {
    items: Vec<Item<'a>>,
    columns: BTreeMap<String, Vec<ResultColumn>>,
    raw_off: Vec<RawOffTable>,
    store: Option<SqlCatalog>,
}

impl<'a> RunInputs<'a> {
    /// The inputs of `plan`: the tables and seeds of raw as `store` holds them, `None` when it was
    /// never written, and those of a source with `raw = false` as `attach` finds them. A table
    /// that was never loaded has no [`RunInputs::columns`].
    ///
    /// # Errors
    ///
    /// Fails with [`InputError::Source`] when a source cannot be attached or described, or
    /// raw cannot be read.
    pub fn as_loaded(
        ports: &InputPorts<'_>,
        project: &'a ReadProject,
        plan: &Plan,
        store: Option<&SqlCatalog>,
        attach: &mut Attach<'_>,
    ) -> Result<Self, InputError> {
        let mut inputs = Self {
            items: planned(project, plan),
            columns: BTreeMap::new(),
            raw_off: Vec::new(),
            store: store.cloned(),
        };
        let mut loaded = Vec::new();
        for item in &inputs.items {
            let Item::Table {
                source,
                table,
                raw: false,
            } = item
            else {
                loaded.extend(item.names());
                continue;
            };
            // The rows of files are always copied.
            if file_location(source).is_some() {
                loaded.extend(item.names());
                continue;
            }
            let care = SourceCare::of(source, ports.environment);
            let mut attached = attach(source, &care).map_err(InputError::Source)?;
            let found = described(&mut attached, table, &item.table())?;
            inputs.columns.insert(item.table(), found);
            let table = RawOffTable::of(item.table(), source, table);
            inputs.raw_off.push(table);
        }
        if let (Some(store), false) = (store, loaded.is_empty()) {
            let found = raw_columns(ports.database, store, &loaded)
                .map_err(|error| InputError::Source(raw_failure(&error)))?;
            inputs.columns.extend(found);
        }
        Ok(inputs)
    }

    /// The columns of each raw table and seed the plan reads, by its lowercase name
    /// `raw.<table>`: a source's own, then the four metadata columns, for a table kept in
    /// raw, under its name and that of its `__changes`; the source's own for a source with
    /// `raw = false`; the declared ones for a seed.
    #[must_use]
    pub fn columns(&self) -> &BTreeMap<String, Vec<ResultColumn>> {
        &self.columns
    }

    /// The store that holds raw, at the version the plan reads; `None` when it was never
    /// written.
    #[must_use]
    pub fn store(&self) -> Option<&SqlCatalog> {
        self.store.as_ref()
    }

    /// The tables the plan reads from sources with `raw = false`.
    #[must_use]
    pub fn raw_off(&self) -> &[RawOffTable] {
        &self.raw_off
    }

    /// The raw tables the computed steps of `plan` read from DuckLake, each `raw.<table>`,
    /// whose files [`crate::measure_raw`] sums (MG-REQ-0718.2): a `skip` step reads nothing,
    /// and a table of a source with `raw = false` is read from the source.
    #[must_use]
    pub fn scanned(&self, plan: &Plan) -> Vec<String> {
        let read: std::collections::BTreeSet<String> = plan
            .document()
            .steps
            .iter()
            .filter(|step| step.action == StepAction::Compute)
            .flat_map(|step| step.inputs.iter())
            .map(|input| input.to_lowercase())
            .collect();
        self.items
            .iter()
            .filter(|item| !matches!(item, Item::Table { raw: false, .. }))
            .flat_map(Item::names)
            .filter(|name| read.contains(name))
            .collect()
    }
}
