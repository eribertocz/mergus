//! The check of a `source` trigger (MG-REQ-0733.4): it fires when the load registry has no
//! `ok` load of the source, when a files source lists a file that is neither unchanged
//! (MG-REQ-0453.1) nor in the listing of the trigger's previous firing, or when the largest
//! `incremental` value of a database table, asked of the source, is greater than the table's
//! last `watermark_after`.

use mergus_contracts::{Text, Told, text};
use std::collections::BTreeMap;
use std::path::Path;

use mergus_adapter::{StorageAdapter, VersionRef};
use mergus_adapter_ducklake::{Zone, resolve_location, zone_storage};
use mergus_ports::{Database, FileSystem};
use mergus_project::{Configuration, Source};
use mergus_source::{
    AttachedSource, DeclaredTable, FileTable, declared_tables, file_options, has_newer, list_files,
};

use crate::file_registry::file_states;
use crate::inputs::{CatalogSecrets, Registries, catalog_connection, file_location};
use crate::open_ops;
use crate::registry_read::TableLoads;

/// One file of the listing of a files source (MG-REQ-0733.4).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ListedFile {
    /// Its path.
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
    /// Its modification time.
    pub modified: String,
}

/// What a `source` trigger's check found (MG-REQ-0733.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceCheck {
    /// The source has new data; for a files source, the listing of this firing.
    Fired(Vec<ListedFile>),
    /// Nothing new.
    Quiet,
    /// The check failed; it fires nothing and is tried again after `every`.
    Failed(Text),
}

/// What the check of a `source` trigger reads.
pub struct TriggerCheck<'a> {
    /// The DuckDB the ops zone is attached to.
    pub database: &'a dyn Database,
    /// The project's files.
    pub files: &'a dyn FileSystem,
    /// The secrets of a `cloud` ops catalog.
    pub secrets: &'a CatalogSecrets<'a>,
    /// The project root.
    pub root: &'a Path,
    /// The configuration the environment sees.
    pub configuration: &'a Configuration,
}

/// Attaches a database source through its care, or says why it cannot.
pub type AttachSource<'c> = dyn FnMut(&Source) -> Result<AttachedSource, Text> + 'c;

/// Checks the source `name` of `check`, whose previous firing listed `previous`.
pub fn check_source(
    check: &TriggerCheck<'_>,
    name: &str,
    previous: &[ListedFile],
    attach: &mut AttachSource<'_>,
) -> SourceCheck {
    match checked(check, name, previous, attach) {
        Ok(found) => found,
        Err(message) => SourceCheck::Failed(message),
    }
}

fn checked(
    check: &TriggerCheck<'_>,
    name: &str,
    previous: &[ListedFile],
    attach: &mut AttachSource<'_>,
) -> Result<SourceCheck, Text> {
    let source = check
        .configuration
        .sources
        .iter()
        .find(|source| source.name == name)
        .ok_or_else(|| text!("load-source-undeclared", name))?;
    let zone = zone_storage(check.configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Ops)
        .ok_or_else(|| text!("load-no-ops-zone"))?;
    let secret = catalog_connection(&zone, check.secrets, check.files, check.root)
        .map_err(|error| error.text())?;
    let value = secret
        .as_ref()
        .map(mergus_security::ExposeSecret::expose_secret);
    let ops = open_ops(
        check.database,
        check.files,
        &zone,
        check.root,
        value,
        std::sync::Arc::clone(&check.secrets.clock),
    )
    .map_err(|error| error.text())?;
    let version = ops.latest().map_err(|error| error.text())?;
    let registry = Registry {
        ops: &ops,
        version: version.as_ref(),
    };
    Ok(check_source_in(
        &registry,
        check.files,
        check.root,
        source,
        previous,
        attach,
    ))
}

/// The load registry the check reads: the ops zone at its latest version, `None` before its
/// first commit.
pub struct Registry<'r> {
    /// The adapter of the ops zone.
    pub ops: &'r dyn StorageAdapter,
    /// Its latest version.
    pub version: Option<&'r VersionRef>,
}

/// Checks `source` against `registry`, its files under `root` read through `files`, whose
/// previous firing listed `previous`.
pub fn check_source_in(
    registry: &Registry<'_>,
    files: &dyn FileSystem,
    root: &Path,
    source: &Source,
    previous: &[ListedFile],
    attach: &mut AttachSource<'_>,
) -> SourceCheck {
    match checked_in(registry, files, root, source, previous, attach) {
        Ok(found) => found,
        Err(message) => SourceCheck::Failed(message),
    }
}

fn checked_in(
    registry: &Registry<'_>,
    files: &dyn FileSystem,
    root: &Path,
    source: &Source,
    previous: &[ListedFile],
    attach: &mut AttachSource<'_>,
) -> Result<SourceCheck, Text> {
    let (ops, Some(version)) = (registry.ops, registry.version) else {
        return Ok(SourceCheck::Fired(Vec::new()));
    };
    let tables = declared_tables(source);
    let wanted = tables
        .iter()
        .map(|table| (source.name.clone(), table.name.clone()));
    let registries = Registries::of(wanted.collect());
    let mut loads = Vec::with_capacity(tables.len());
    for table in &tables {
        let found = registries
            .loads((ops, version), (&source.name, &table.name))
            .map_err(|error| error.text())?;
        loads.push(found);
    }
    let never = loads.iter().all(|found| found.ok.is_empty());
    if let Some(location) = file_location(source) {
        let directory = resolve_location(root, location);
        let table_files = TableFiles {
            registries: &registries,
            ops: (ops, version),
            files,
            source,
            location,
            directory: &directory,
        };
        let mut listing = Vec::new();
        let mut fired = never;
        for (table, found) in tables.iter().zip(&loads) {
            fired |= table_files.list(table, found, previous, &mut listing)?;
        }
        return Ok(if fired {
            SourceCheck::Fired(listing)
        } else {
            SourceCheck::Quiet
        });
    }
    if never {
        return Ok(SourceCheck::Fired(Vec::new()));
    }
    newer(source, &tables, &loads, attach)
}

/// Where the files of the tables of a files source are listed and recorded.
struct TableFiles<'t> {
    registries: &'t Registries,
    ops: (&'t dyn StorageAdapter, &'t VersionRef),
    files: &'t dyn FileSystem,
    source: &'t Source,
    location: &'t str,
    directory: &'t Path,
}

impl TableFiles<'_> {
    /// Adds the files of `table`, whose loads are `found`, to `listing`; returns whether one
    /// of them is neither unchanged (MG-REQ-0453.1) nor in `previous`.
    fn list(
        &self,
        table: &DeclaredTable,
        found: &TableLoads,
        previous: &[ListedFile],
        listing: &mut Vec<ListedFile>,
    ) -> Result<bool, Text> {
        let Some(options) = file_options(self.source, &table.name) else {
            return Ok(false);
        };
        let file_table = FileTable {
            source_name: &self.source.name,
            table: &table.name,
            location: self.location,
            directory: self.directory,
        };
        let listed =
            list_files(self.files, file_table, &options.globs).map_err(|error| error.text())?;
        let states = self
            .registries
            .files(self.ops, (&self.source.name, &table.name))
            .and_then(|rows| {
                rows.map_or_else(
                    || Ok(BTreeMap::new()),
                    |rows| file_states(rows, &found.ok_order),
                )
            })
            .map_err(|error| error.text())?;
        let mut fired = false;
        for file in listed.files {
            let unchanged = states.get(&file.path).is_some_and(|state| {
                u64::try_from(state.latest.size_bytes).ok() == Some(file.size)
                    && state.latest.modified_at == file.modified
            });
            let entry = ListedFile {
                path: format!("{}/{}", table.name, file.path),
                size: file.size,
                modified: file.modified.to_string(),
            };
            fired |= !unchanged && !previous.contains(&entry);
            listing.push(entry);
        }
        Ok(fired)
    }
}

/// Whether a table of the database source `source` has an `incremental` value greater than
/// its last `watermark_after`, asked of the source through `attach`.
fn newer(
    source: &Source,
    tables: &[DeclaredTable],
    loads: &[TableLoads],
    attach: &mut AttachSource<'_>,
) -> Result<SourceCheck, Text> {
    let mut attached = attach(source)?;
    for (table, found) in tables.iter().zip(loads) {
        let watermark = found
            .last
            .as_ref()
            .and_then(|last| last.watermark_after.as_deref());
        if table.incremental.is_some()
            && has_newer(&mut attached, table, watermark)
                .map_err(|error| error.text::<Text, _>())?
        {
            return Ok(SourceCheck::Fired(Vec::new()));
        }
    }
    Ok(SourceCheck::Quiet)
}
