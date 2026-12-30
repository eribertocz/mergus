//! The check of a `source` trigger (MG-REQ-0733.4): it fires when the load registry has no
//! `ok` load of the source, when a files source lists a file that is neither unchanged
//! (MG-REQ-0453.1) nor in the listing of the trigger's previous firing, or when the largest
//! `incremental` value of a database table, asked of the source, is greater than the table's
//! last `watermark_after`.

use mergus_contracts::{Text, Told, text};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use mergus_adapter::{StorageAdapter, VersionRef};
use mergus_adapter_ducklake::{DuckLakeAdapter, DuckLakeSession};
use mergus_ports::{Database, FileSystem};
use mergus_project::{Configuration, Source};
use mergus_source::{
    AttachedSource, DeclaredTable, FileTable, declared_tables, file_options, has_newer, list_files,
};

use crate::file_registry::file_states;
use crate::inputs::{CatalogSecrets, InputError, Registries, file_location};
use crate::registry_read::TableLoads;
use crate::store_open::read_store;
use crate::{keeps_raw, store_of, written};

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

impl SourceCheck {
    /// What a check that found new data, or did not, says of the files in `listing`.
    fn of(fired: bool, listing: Vec<ListedFile>) -> Self {
        if fired {
            Self::Fired(listing)
        } else {
            Self::Quiet
        }
    }
}

/// What the check of a `source` trigger reads.
pub struct TriggerCheck<'a> {
    /// The DuckDB the store is attached to.
    pub database: &'a dyn Database,
    /// The project's files.
    pub files: &'a dyn FileSystem,
    /// The secrets of a catalog in PostgreSQL.
    pub secrets: &'a CatalogSecrets<'a>,
    /// The project root.
    pub root: &'a Path,
    /// The configuration the environment sees.
    pub configuration: &'a Configuration,
}

impl TriggerCheck<'_> {
    /// The store, opened read-only; `None` when it was never written, and nothing of it is
    /// created.
    ///
    /// # Errors
    ///
    /// Fails when the secret of its catalog does not resolve, or it cannot be opened.
    pub(crate) fn store(&self) -> Result<Option<DuckLakeAdapter>, InputError> {
        let warehouse = self.configuration.warehouse(self.root);
        if !written(self.files, &warehouse.catalog) {
            return Ok(None);
        }
        let store = store_of(self.configuration, self.root, self.secrets, self.files)?;
        let session = read_store(self.database, &store).map_err(InputError::Raw)?;
        let session = DuckLakeSession::on(session, &store.catalog);
        let clock = Arc::clone(&self.secrets.clock);
        Ok(Some(DuckLakeAdapter::on(session, clock)))
    }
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
    let store = check.store().map_err(|error| error.text())?;
    let version = match &store {
        Some(store) => store.latest().map_err(|error| error.text())?,
        None => None,
    };
    let registry = store.as_ref().zip(version.as_ref());
    let registry = registry.map(|(store, version)| Registry { store, version });
    Ok(check_source_in(
        registry.as_ref(),
        check.files,
        check.root,
        source,
        previous,
        attach,
    ))
}

/// The marks of the loads the check reads: the store at its latest version.
pub struct Registry<'r> {
    /// The adapter of the store.
    pub store: &'r dyn StorageAdapter,
    /// Its latest version.
    pub version: &'r VersionRef,
}

/// Checks `source` against `registry`, `None` before the first commit of the store, its files under
/// `root` read through `files`, whose previous firing listed `previous`.
pub fn check_source_in(
    registry: Option<&Registry<'_>>,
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
    registry: Option<&Registry<'_>>,
    files: &dyn FileSystem,
    root: &Path,
    source: &Source,
    previous: &[ListedFile],
    attach: &mut AttachSource<'_>,
) -> Result<SourceCheck, Text> {
    let direct = !keeps_raw(source);
    let Some(Registry { store, version }) = registry else {
        // Nothing of a source read directly is in the store: only its files or its values tell.
        return if direct {
            newer(source, &declared_tables(source), &[], attach)
        } else {
            Ok(SourceCheck::Fired(Vec::new()))
        };
    };
    let tables = declared_tables(source);
    let wanted = |table: &DeclaredTable| (source.name.clone(), table.name.clone());
    let registries = Registries::of(tables.iter().map(wanted).collect());
    let loads = tables
        .iter()
        .map(|table| registries.loads((*store, version), (&source.name, &table.name)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.text())?;
    let never = loads.iter().all(|found| found.ok.is_empty());
    if let Some(location) = file_location(source) {
        let table_files = TableFiles {
            registries: &registries,
            store: (*store, version),
            files,
            source,
            location,
            directory: &root.join(location),
        };
        let mut listing = Vec::new();
        let mut fired = never && !direct;
        for (table, found) in tables.iter().zip(&loads) {
            fired |= table_files.list(table, found, previous, &mut listing)?;
        }
        return Ok(SourceCheck::of(fired, listing));
    }
    if never && !direct {
        return Ok(SourceCheck::Fired(Vec::new()));
    }
    newer(source, &tables, &loads, attach)
}

/// Where the files of the tables of a files source are listed and recorded.
struct TableFiles<'t> {
    registries: &'t Registries,
    store: (&'t dyn StorageAdapter, &'t VersionRef),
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
            .files(self.store, (&self.source.name, &table.name))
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
    for (index, table) in tables.iter().enumerate() {
        let watermark = loads
            .get(index)
            .and_then(|found| found.last.as_ref()?.watermark_after.as_deref());
        if table.incremental.is_some()
            && has_newer(&mut attached, table, watermark)
                .map_err(|error| error.text::<Text, _>())?
        {
            return Ok(SourceCheck::Fired(Vec::new()));
        }
    }
    Ok(SourceCheck::Quiet)
}
