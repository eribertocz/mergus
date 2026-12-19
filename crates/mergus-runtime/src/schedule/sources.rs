//! The check of a `source` trigger (MG-REQ-0733.4): it fires when the load registry has no
//! `ok` load of the source, when a files source lists a file that is neither unchanged
//! (MG-REQ-0453.1) nor in the listing of the trigger's previous firing, or when the largest
//! `incremental` value of a database table, asked of the source, is greater than the table's
//! last `watermark_after`.

use std::path::Path;

use mergus_adapter::{StorageAdapter, VersionRef};
use mergus_ports::{Database, FileSystem};
use mergus_project::{Configuration, Source};
use mergus_source::{
    AttachedSource, FileTable, declared_tables, file_options, has_newer, list_files,
};

use super::{ListedFile, SourceCheck};
use crate::file_registry::recorded_files;
use crate::inputs::{CatalogSecrets, connection, file_location};
use crate::registry_read::table_loads;
use crate::stage6::resolve;
use crate::{Zone, open_ops, zone_storage};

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
pub type AttachSource<'c> = dyn FnMut(&Source) -> Result<AttachedSource, String> + 'c;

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
) -> Result<SourceCheck, String> {
    let source = check
        .configuration
        .sources
        .iter()
        .find(|source| source.name == name)
        .ok_or_else(|| format!("source `{name}` is not declared"))?;
    let zone = zone_storage(check.configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Ops)
        .ok_or_else(|| "the project has no ops zone".to_owned())?;
    let secret = connection(&zone, check.secrets).map_err(|error| error.to_string())?;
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
    .map_err(|error| error.to_string())?;
    let version = ops.latest().map_err(|error| error.to_string())?;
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
) -> Result<SourceCheck, String> {
    let (ops, Some(version)) = (registry.ops, registry.version) else {
        return Ok(SourceCheck::Fired(Vec::new()));
    };
    let tables = declared_tables(source);
    let mut loads = Vec::with_capacity(tables.len());
    for table in &tables {
        let found = table_loads(ops, version, &source.name, &table.name)
            .map_err(|error| error.to_string())?;
        loads.push(found);
    }
    let never = loads.iter().all(|found| found.ok.is_empty());
    if let Some(location) = file_location(source) {
        let directory = resolve(root, location);
        let mut listing = Vec::new();
        let mut fired = never;
        for (table, found) in tables.iter().zip(&loads) {
            let Some(options) = file_options(source, &table.name) else {
                continue;
            };
            let file_table = FileTable {
                source_name: &source.name,
                table: &table.name,
                location,
                directory: &directory,
            };
            let listed =
                list_files(files, file_table, &options.globs).map_err(|error| error.to_string())?;
            let states = recorded_files(
                ops,
                Some(version),
                [source.name.as_str(), table.name.as_str()],
                &found.ok_order,
            )
            .map_err(|error| error.to_string())?;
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
                if !unchanged && !previous.contains(&entry) {
                    fired = true;
                }
                listing.push(entry);
            }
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
    let mut attached = attach(source)?;
    for (table, found) in tables.iter().zip(&loads) {
        let watermark = found
            .last
            .as_ref()
            .and_then(|last| last.watermark_after.as_deref());
        if table.incremental.is_some()
            && has_newer(&mut attached, table, watermark).map_err(|error| error.to_string())?
        {
            return Ok(SourceCheck::Fired(Vec::new()));
        }
    }
    Ok(SourceCheck::Quiet)
}
