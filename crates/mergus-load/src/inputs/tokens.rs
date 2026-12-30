//! The raw tokens of the tables models read (MG-REQ-0711.1): the `load_id` of the last `ok`
//! load of each table that added, changed or deleted a row in raw. A run reads them again
//! once its extractions are done (MG-REQ-0704.3); `mergus plan` reads those of the last loads
//! (MG-REQ-0711.2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_adapter::{AdapterError, BatchStream, VersionRef};
use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_ports::FileSystem;
use mergus_project::{Configuration, Seed, Source};
use mergus_source::{DeclaredTable, copied_tables, declared_tables};

use super::planned::file_location;
use super::{InputError, Registries};
use crate::file_current::texts;
use crate::file_registry::FileStatus;
use crate::raw_rows::METADATA;
use crate::{RawError, TableLoads, TriggerCheck, keeps_raw, written};

#[cfg(test)]
mod tests;

/// How the loads of a table tell whether they changed it.
#[derive(Clone, Copy)]
enum Told {
    /// They do not: every load gives a new token. A table without a key is read whole, and
    /// nothing of a source with `raw = false` is in raw.
    Never,
    /// By their rows in `__changes`, which hold only what changed.
    ByRows,
    /// By their rows in `__changes`, or by a file whose earlier rows left the table without a
    /// row of their own: a file table without a key.
    ByFiles,
}

/// A declared table a model reads.
#[derive(Clone)]
struct Read<'c> {
    source: &'c Source,
    table: DeclaredTable,
    told: Told,
}

impl TriggerCheck<'_> {
    /// The [`TriggerCheck::raw_tokens`] of a project no run loaded anything for, which need no
    /// database: `None` when a load may be recorded, so that the store must be read.
    #[must_use]
    pub fn tokens_before_loads(
        (files, root): (&dyn FileSystem, &Path),
        configuration: &Configuration,
        seeds: &[Seed],
        inputs: &BTreeSet<String>,
    ) -> Option<BTreeMap<String, Option<String>>> {
        let (found, reads) = known(configuration, seeds, inputs);
        let catalog = configuration.warehouse(root).catalog;
        (reads.is_empty() || !written(files, &catalog)).then_some(found)
    }

    /// The version of each of `inputs`, tables `raw.<table>`: the raw token of a declared
    /// table, `None` before its first load (MG-REQ-0711.1), and the hash of a seed of `seeds`.
    /// A name that is neither is not in the result. A project whose store was never
    /// written has no load, and nothing of it is created. A table of a source read in place by
    /// its mode, `connect` or `live`, is never loaded.
    ///
    /// # Errors
    ///
    /// - [`InputError::Secret`] when the secret of a catalog in PostgreSQL does not resolve;
    /// - [`InputError::Raw`] when the store cannot be opened or read.
    pub fn raw_tokens(
        &self,
        seeds: &[Seed],
        inputs: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, Option<String>>, InputError> {
        let (mut found, reads) = known(self.configuration, seeds, inputs);
        if reads.is_empty() {
            return Ok(found);
        }
        let Some(store) = self.store()? else {
            return Ok(found);
        };
        let Some(version) = store.latest().map_err(storage)? else {
            return Ok(found);
        };
        let wanted = reads
            .iter()
            .map(|(_, read)| (read.source.name.clone(), read.table.name.clone()));
        let registries = Registries::of(wanted.collect());
        for (input, read) in reads {
            let token = token(&read, &registries, (&store, &version))?;
            found.insert(input.clone(), token);
        }
        Ok(found)
    }
}

/// The raw token of `read`: its last `ok` load in the marks of `store` at `version` that
/// changed it.
fn token(
    read: &Read<'_>,
    registries: &Registries,
    (store, version): (&DuckLakeAdapter, &VersionRef),
) -> Result<Option<String>, InputError> {
    if copied_tables(read.source).is_empty() {
        return Ok(None);
    }
    let source = read.source.name.as_str();
    let of = (source, read.table.name.as_str());
    let loads = registries
        .loads((store, version), of)
        .map_err(InputError::Raw)?;
    if loads.ok_order.is_empty() {
        return Ok(None);
    }
    let mut changed = match read.told {
        Told::Never => loads.ok.clone(),
        Told::ByRows | Told::ByFiles => loads_in(store, &read.table.raw(source).changes)?,
    };
    if matches!(read.told, Told::ByFiles) {
        let files = registries.files((store, version), of);
        let left = files
            .and_then(|rows| rows.map_or_else(|| Ok(BTreeSet::new()), |rows| left(rows, &loads)));
        changed.extend(left.map_err(InputError::Raw)?);
    }
    let last = loads.ok_order.iter().rev();
    Ok(last
        .map(|(_, load_id)| load_id)
        .find(|load_id| changed.contains(*load_id))
        .cloned())
}

/// The versions of `inputs` known without a load, and the declared tables among them, whose
/// token is `None` until a load of theirs is found.
type Known<'c, 'i> = (
    BTreeMap<String, Option<String>>,
    Vec<(&'i String, Read<'c>)>,
);

/// What is [`Known`] of `inputs`: the hashes of `seeds`, and the tables `configuration`
/// declares.
fn known<'c, 'i>(
    configuration: &'c Configuration,
    seeds: &[Seed],
    inputs: &'i BTreeSet<String>,
) -> Known<'c, 'i> {
    let (mut found, mut reads) = (BTreeMap::new(), Vec::new());
    let mut hashes = BTreeMap::new();
    for seed in seeds {
        hashes
            .entry(seed.table().to_lowercase())
            .or_insert(&seed.hash);
    }
    let declared = declared(configuration);
    for input in inputs {
        let name = input.to_lowercase();
        if let Some(hash) = hashes.get(&name) {
            found.insert(input.clone(), Some((*hash).clone()));
        } else if let Some(read) = declared.get(&name).cloned() {
            found.insert(input.clone(), None);
            reads.push((input, read));
        }
    }
    (found, reads)
}

/// The tables `configuration` declares, by each lowercase name the models read them by, their
/// own and that of their `__changes`; of two tables with one name, the first.
fn declared(configuration: &Configuration) -> BTreeMap<String, Read<'_>> {
    let mut found = BTreeMap::new();
    for source in &configuration.sources {
        for table in declared_tables(source) {
            let names = table.raw(&source.name);
            let keyed = !table.key.is_empty();
            let told = match file_location(source) {
                _ if !keeps_raw(source) => Told::Never,
                Some(_) if !keyed => Told::ByFiles,
                None if !keyed => Told::Never,
                _ => Told::ByRows,
            };
            let read = Read {
                source,
                table,
                told,
            };
            for name in [names.current, names.changes] {
                let entry = found.entry(name.to_lowercase());
                entry.or_insert_with(|| read.clone());
            }
        }
    }
    found
}

/// The loads of the file table whose rows of `mergus.load_files` are `rows`, where a file that
/// already had rows was read again or became the duplicate of another: its earlier rows left the
/// table, which `__changes` does not say when the file gives no row (MG-REQ-0457.3).
fn left(rows: BatchStream, loads: &TableLoads) -> Result<BTreeSet<String>, RawError> {
    let unreadable = |error| RawError::Registry(AdapterError::Storage(Box::new(error)));
    let mut files: BTreeMap<String, Vec<(String, Option<String>)>> = BTreeMap::new();
    for batch in rows {
        let batch = batch.map_err(unreadable)?;
        let column = |name: &str| texts(&batch, name).map_err(unreadable);
        let (ids, paths, statuses) = (column("load_id")?, column("path")?, column("status")?);
        for (row, id) in ids.into_iter().enumerate() {
            if let (Some(id), Some(path)) = (id, &paths[row]) {
                let of_load = files.entry(id).or_default();
                of_load.push((path.clone(), statuses[row].clone()));
            }
        }
    }
    let gone = [FileStatus::Read, FileStatus::Duplicate].map(FileStatus::name);
    let mut seen = BTreeSet::new();
    let mut found = BTreeSet::new();
    for (_, load_id) in &loads.ok_order {
        for (path, status) in files.remove(load_id).unwrap_or_default() {
            let known = !seen.insert(path);
            if known && status.is_some_and(|status| gone.contains(&status.as_str())) {
                found.insert(load_id.clone());
            }
        }
    }
    Ok(found)
}

/// The loads with a row in `changes`, `raw.<table>`, of `store`; none when it does not hold it.
fn loads_in(store: &DuckLakeAdapter, changes: &str) -> Result<BTreeSet<String>, InputError> {
    match store.distinct(changes, METADATA[0]) {
        Ok(found) => Ok(found),
        Err(AdapterError::VersionUnavailable { .. }) => Ok(BTreeSet::new()),
        Err(error) => Err(storage(error)),
    }
}

/// A failure to read the store.
fn storage(error: AdapterError) -> InputError {
    InputError::Raw(RawError::Storage(error))
}
