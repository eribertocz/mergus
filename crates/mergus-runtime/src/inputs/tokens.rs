//! The raw tokens of the tables models read (MG-REQ-0711.1): the `load_id` of the last `ok`
//! load of each table that added, changed or deleted a row in raw. A run reads them again
//! once its extractions are done (MG-REQ-0704.3); `mergus plan` reads those of the last loads
//! (MG-REQ-0711.2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use mergus_adapter::{AdapterError, BatchStream, StorageAdapter, VersionRef};
use mergus_adapter_ducklake::{DuckLakeAdapter, DuckLakeError};
use mergus_ports::{
    DatabaseConnection, DatabaseLocation, DuckLakeAccess, FileSystem, PortError, quote_identifier,
};
use mergus_project::{Configuration, Seed, Source};
use mergus_security::ExposeSecret;
use mergus_source::{DeclaredTable, copied_tables, declared_tables};

use super::planned::file_location;
use super::{InputError, Registries, connection};
use crate::file_current::texts;
use crate::file_registry::FileStatus;
use crate::raw_open::attach_kind;
use crate::raw_rows::METADATA;
use crate::schedule::TriggerCheck;
use crate::{
    Catalog, RAW_ALIAS, RawError, SqlCatalog, TableLoads, Zone, ZoneStorage, keeps_raw, open_ops,
    raw_catalog, zone_storage,
};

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
    /// database: `None` when a load may be recorded, so that its ops must be read.
    #[must_use]
    pub fn tokens_before_loads(
        (files, root): (&dyn FileSystem, &Path),
        configuration: &Configuration,
        seeds: &[Seed],
        inputs: &BTreeSet<String>,
    ) -> Option<BTreeMap<String, Option<String>>> {
        let (found, reads) = known(configuration, seeds, inputs);
        let ops = zone(files, root, configuration, Zone::Ops);
        (reads.is_empty() || ops.is_none()).then_some(found)
    }

    /// The version of each of `inputs`, tables `raw.<table>`: the raw token of a declared
    /// table, `None` before its first load (MG-REQ-0711.1), and the hash of a seed of `seeds`.
    /// A name that is neither is not in the result. A project whose raw or ops was never
    /// written has no load, and nothing of it is created. A table of a source read in place by
    /// its mode, `connect` or `live`, is never loaded.
    ///
    /// # Errors
    ///
    /// - [`InputError::Secret`] when the secret of a `cloud` catalog does not resolve;
    /// - [`InputError::Raw`] when raw or ops cannot be opened or read.
    pub fn raw_tokens(
        &self,
        seeds: &[Seed],
        inputs: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, Option<String>>, InputError> {
        let (mut found, reads) = known(self.configuration, seeds, inputs);
        let ops = match self.zone(Zone::Ops) {
            Some(zone) if !reads.is_empty() => self.open_ops(&zone)?,
            _ => return Ok(found),
        };
        let Some(version) = ops.latest().map_err(storage)? else {
            return Ok(found);
        };
        let mut raw = Changes::new(self);
        let wanted = reads
            .iter()
            .map(|(_, read)| (read.source.name.clone(), read.table.name.clone()));
        let registries = Registries::of(wanted.collect());
        for (input, read) in reads {
            let token = token(&read, (&registries, &ops, &version), &mut raw)?;
            found.insert(input.clone(), token);
        }
        Ok(found)
    }

    /// The storage of the zone `wanted`, when it can hold a load.
    fn zone(&self, wanted: Zone) -> Option<ZoneStorage> {
        zone(self.files, self.root, self.configuration, wanted)
    }

    /// The ops zone `zone`, opened encrypted.
    fn open_ops(&self, zone: &ZoneStorage) -> Result<DuckLakeAdapter, InputError> {
        let secret = connection(zone, self.secrets, self.files, self.root)?;
        open_ops(
            self.database,
            self.files,
            zone,
            self.root,
            secret.as_ref().map(ExposeSecret::expose_secret),
            Arc::clone(&self.secrets.clock),
        )
        .map_err(InputError::Raw)
    }
}

/// The raw token of `read`: its last `ok` load in the registries of `ops` at `version` that
/// changed it.
fn token(
    read: &Read<'_>,
    (registries, ops, version): (&Registries, &dyn StorageAdapter, &VersionRef),
    raw: &mut Changes<'_>,
) -> Result<Option<String>, InputError> {
    if copied_tables(read.source).is_empty() {
        return Ok(None);
    }
    let source = read.source.name.as_str();
    let of = (source, read.table.name.as_str());
    let loads = registries
        .loads((ops, version), of)
        .map_err(InputError::Raw)?;
    if loads.ok_order.is_empty() {
        return Ok(None);
    }
    let mut changed = match read.told {
        Told::Never => loads.ok.clone(),
        Told::ByRows | Told::ByFiles => raw.loads_of(&read.table.raw(source).changes)?,
    };
    if matches!(read.told, Told::ByFiles) {
        let files = registries.files((ops, version), of);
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

/// The storage of the zone `wanted` of the project at `root`; `None` when `configuration`
/// declares none, or when its catalog is a file that does not exist yet.
fn zone(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
    wanted: Zone,
) -> Option<ZoneStorage> {
    zone_storage(configuration)
        .into_iter()
        .find(|storage| storage.zone == wanted)
        .filter(|storage| written(files, root, &storage.catalog))
}

/// Whether the catalog `catalog` of the project at `root` can hold a load: a file one that
/// does not exist was never written. One that cannot be looked at is opened, which says why.
pub(crate) fn written(files: &dyn FileSystem, root: &Path, catalog: &Catalog) -> bool {
    match catalog {
        Catalog::DuckDb { file } | Catalog::Sqlite { file } => {
            files.exists(&root.join(file)).unwrap_or(true)
        }
        Catalog::Postgres { .. } => true,
    }
}

/// The loads of the file table whose rows of `ops.load_files` are `rows`, where a file that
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

/// The loads that left rows in the `__changes` tables of raw, read on one session attached
/// read-only at the first table asked for.
struct Changes<'c> {
    check: &'c TriggerCheck<'c>,
    session: Option<(Box<dyn DatabaseConnection>, BTreeSet<String>)>,
}

impl<'c> Changes<'c> {
    fn new(check: &'c TriggerCheck<'c>) -> Self {
        Self {
            check,
            session: None,
        }
    }

    /// The loads with a row in `changes`, `raw.<table>`; none when raw does not hold it.
    fn loads_of(&mut self, changes: &str) -> Result<BTreeSet<String>, InputError> {
        let Some(zone) = self.check.zone(Zone::Raw) else {
            return Ok(BTreeSet::new());
        };
        if self.session.is_none() {
            self.session = Some(self.open(&zone)?);
        }
        let Some((session, tables)) = &mut self.session else {
            return Ok(BTreeSet::new());
        };
        let name = changes
            .strip_prefix(RAW_ALIAS)
            .and_then(|rest| rest.strip_prefix('.'))
            .unwrap_or(changes);
        if !tables.contains(name) {
            return Ok(BTreeSet::new());
        }
        let sql = format!(
            // sql: identifiers quoted by quote_identifier
            "SELECT DISTINCT {} FROM {}.{}",
            quote_identifier(METADATA[0]),
            quote_identifier(RAW_ALIAS),
            quote_identifier(name)
        );
        first_column(session.as_mut(), &sql).map_err(|error| failed(&zone, &error))
    }

    /// A session with the raw zone `zone` attached encrypted and read-only, and the names of
    /// its tables.
    fn open(
        &self,
        zone: &ZoneStorage,
    ) -> Result<(Box<dyn DatabaseConnection>, BTreeSet<String>), InputError> {
        let check = self.check;
        let secret = connection(zone, check.secrets, check.files, check.root)?;
        let value = secret.as_ref().map(ExposeSecret::expose_secret);
        let raw = SqlCatalog {
            catalog: raw_catalog(check.files, zone, check.root, value).map_err(InputError::Raw)?,
            name: zone.catalog.name().to_owned(),
        };
        let access = DuckLakeAccess {
            read_only: true,
            snapshot: None,
        };
        let failed = |error: PortError| failed(zone, &error);
        let mut session = check
            .database
            .connect(&DatabaseLocation::InMemory)
            .map_err(failed)?;
        session
            .attach_ducklake_encrypted(&raw.catalog, &access)
            .map_err(failed)?;
        let sql = "SELECT table_name FROM duckdb_tables() WHERE database_name = 'raw'";
        let tables = first_column(session.as_mut(), sql).map_err(failed)?;
        Ok((session, tables))
    }
}

/// The values of the first column of `sql` on `session`.
fn first_column(
    session: &mut dyn DatabaseConnection,
    sql: &str,
) -> Result<BTreeSet<String>, PortError> {
    let mut found = BTreeSet::new();
    for batch in session.query_arrow(sql, &[])? {
        let schema = batch.schema();
        let values = texts(&batch, schema.field(0).name())
            .map_err(|error| PortError::Failed(error.to_string()))?;
        found.extend(values.into_iter().flatten());
    }
    Ok(found)
}

/// The failure `error` of a read of the raw zone `zone`. DuckDB's text can hold the catalog's
/// connection: only its kind is kept.
fn failed(zone: &ZoneStorage, error: &PortError) -> InputError {
    let catalog = zone.catalog.name().to_owned();
    InputError::Raw(match error {
        PortError::UnencryptedCatalog { .. } => RawError::UnencryptedCatalog {
            zone: Zone::Raw,
            catalog,
        },
        other => {
            let kind = attach_kind(other);
            let message = format!("the raw catalog `{catalog}` cannot be read: {kind}");
            RawError::Storage(DuckLakeError::Port(PortError::Failed(message)).into())
        }
    })
}

/// A failure to read the versions of ops.
fn storage(error: AdapterError) -> InputError {
    InputError::Raw(RawError::Storage(error))
}
