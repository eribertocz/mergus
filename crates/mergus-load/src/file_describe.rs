//! The raw columns of a file table before it is loaded, for the models that read it: the
//! columns raw holds, then those the files to read add, named and typed as their load names
//! and types them (MG-REQ-0455, MG-REQ-0456).

use std::collections::BTreeMap;

use mergus_ports::FileSystem;
use mergus_source::{FileOptions, FileTable, file_options, list_files};

use crate::Stores;
use crate::file_error::FileLoadError;
use crate::file_load::{
    FileLoad, FilePorts, in_catalog, raw_columns, raw_names, recorded, registry, rows_error,
};
use crate::file_pii::FilePii;
use crate::file_plan::{Action, Planned, plan};
use crate::file_prepare::prepare;
use crate::file_registry::PathState;
use crate::file_rows::{RawTypes, held_types};
use crate::file_types::raw_types;
use crate::mask::read_whole;
use crate::raw_reads::columns_at;
use crate::registry_read::TableLoads;

/// The source columns of the raw tables of `load` once it is loaded, each raw name with its
/// DuckDB type, in order: those raw holds, then those the new and changed files add. Nothing
/// is written; the files are listed and described, not read.
///
/// # Errors
///
/// Returns a [`FileLoadError`] when the table cannot be listed or a file described.
pub(crate) fn file_columns(
    stores: &Stores<'_>,
    ports: FilePorts<'_>,
    load: &FileLoad<'_>,
) -> Result<RawTypes, FileLoadError> {
    let whole = read_whole(load.source, load.table, load.pii_key);
    let load = &FileLoad {
        table: whole.as_ref().unwrap_or(load.table),
        ..load.clone()
    };
    let options =
        file_options(load.source, &load.table.name).ok_or_else(|| FileLoadError::NotFiles {
            source_name: load.source.name.clone(),
            table: load.table.name.clone(),
        })?;
    let loads = match &load.ops_version {
        Some(version) => registry(stores.ops, version, load)?,
        None => TableLoads::default(),
    };
    let (states, recorded) = recorded(stores, load, &loads)?;
    let changes = in_catalog(&load.table.raw(&load.source.name).changes);
    let history = columns_at(stores.raw, &changes, load.raw_version.as_ref())?;
    let pii = FilePii::of(load)?.with_existing(history.as_ref().map(raw_columns));
    let read = to_read(ports.fs, load, &options, &states)?;
    let held = history
        .as_ref()
        .map(held_types)
        .transpose()
        .map_err(|error| rows_error(load, error))?;
    let mut names = raw_names(held.as_ref(), &recorded);
    names.check_rename(&options.rename)?;
    let mut connection = ports.database.connect_files(load.directory)?;
    let mut files = Vec::new();
    for planned in read {
        files.push(prepare(
            (connection.as_mut(), ports.fs),
            (load.directory, &options, &pii),
            planned,
            None,
            &mut names,
        )?);
    }
    if files.is_empty() && held.is_none() {
        return Ok(RawTypes::new());
    }
    raw_types(&options, &files, held.as_ref())
}

/// The listed files of `load` its load reads: those new or changed since the states
/// `states` of its paths (MG-REQ-0452, MG-REQ-0453).
fn to_read(
    fs: &dyn FileSystem,
    load: &FileLoad<'_>,
    options: &FileOptions,
    states: &BTreeMap<String, PathState>,
) -> Result<Vec<Planned>, FileLoadError> {
    let table = FileTable {
        source_name: &load.source.name,
        table: &load.table.name,
        location: load.location,
        directory: load.directory,
    };
    let listing = list_files(fs, table, &options.globs)?;
    let plan = plan(fs, load.directory, &listing.files, states, options.vanished)?;
    Ok(plan
        .files
        .into_iter()
        .filter(|planned| planned.action == Action::Read)
        .collect())
}
