//! Opening raw and ops for the inputs of a run, with the secrets of `cloud` catalogs.

use mergus_contracts::Text;
use std::path::Path;
use std::sync::Arc;

use mergus_adapter_ducklake::{Catalog, DuckLakeError, Zone, ZoneStorage, zone_storage};
use mergus_plan::{Plan, StepFailure};
use mergus_ports::{Clock, Environment, FileSystem, Keychain, PortError};
use mergus_project::ReadProject;
use mergus_security::{
    ExposeSecret, PiiKey, Reference, SecretPlaces, SecretString, Witness, run_pii_key,
};
use mergus_source::check_pii;

use super::{Attach, InputError, InputPorts, InputStores, RunInputs, planned};
use crate::{RawError, open_ops, open_raw, raw_catalog};

/// What opening the catalogs needs besides [`InputPorts`].
#[derive(Clone)]
pub struct CatalogSecrets<'a> {
    /// The environment the secrets of `cloud` catalogs resolve from first (MG-REQ-1001).
    pub environment: &'a dyn Environment,
    /// The keychain they resolve from next.
    pub keychain: &'a dyn Keychain,
    /// The clock of the DuckLake adapters.
    pub clock: Arc<dyn Clock>,
    /// The witness of the secret values the process read, which checks every row written to
    /// ops (MG-REQ-0145); `None` checks nothing.
    pub witness: Option<&'a Witness>,
}

impl<'a> RunInputs<'a> {
    /// The inputs of `plan`, the entry point of a run: when the plan reads a raw table or a
    /// seed, opens raw and ops encrypted (MG-REQ-0515), each at its latest version, then
    /// prepares them as [`RunInputs::with_stores`] does. A plan that reads none opens
    /// nothing.
    ///
    /// # Errors
    ///
    /// - [`InputError::NoZone`] when `project.toml` declares no `[raw]` or no `[ops]`;
    /// - [`InputError::Pii`] when a `[pii]` key names no declared table, or blocks or
    ///   pseudonymizes a key, incremental or delete column or a column of a source not
    ///   copied into raw;
    /// - [`InputError::PiiKey`] when a decision pseudonymizes and `pii_key` is missing or too
    ///   short, before any source is read (MG-REQ-1033.1);
    /// - [`InputError::Secret`] when the secret of a `cloud` catalog does not resolve;
    /// - [`InputError::Raw`] when a catalog cannot be opened or its versions read;
    /// - [`InputError::Source`] when a source cannot be attached or described.
    pub fn open(
        ports: &InputPorts<'a>,
        secrets: &CatalogSecrets<'a>,
        project: &'a ReadProject,
        plan: &Plan,
        attach: &mut Attach<'_>,
    ) -> Result<Self, InputError> {
        if planned(project, plan).is_empty() {
            return Ok(Self::none());
        }
        // MG-REQ-1031: the decisions are valid, and the key resolved once, before any
        // source is read (MG-REQ-1033.1).
        let problems =
            check_pii(ports.files, &project.root, &project.configuration).map_err(|error| {
                InputError::Source(StepFailure {
                    name: "sources".to_owned(),
                    code: error.code(),
                    message: Text::verbatim(error.to_string()),
                })
            })?;
        if let Some(problem) = problems.into_iter().next() {
            return Err(InputError::Pii(Box::new(problem)));
        }
        let pii_key = run_pii_key(
            ports.environment,
            &project.configuration.sources,
            secrets.environment,
            secrets.keychain,
        )
        .map_err(InputError::PiiKey)?;
        let stores = stores(ports, secrets, project, pii_key)?;
        Self::with_stores(ports, project, plan, stores, attach)
    }
}

/// Raw and ops opened encrypted, each at its latest version, with the key of pseudonyms.
fn stores<'a>(
    ports: &InputPorts<'a>,
    secrets: &CatalogSecrets<'a>,
    project: &ReadProject,
    pii_key: Option<PiiKey>,
) -> Result<InputStores<'a>, InputError> {
    let zones = zone_storage(&project.configuration);
    let zone = |wanted: Zone| {
        zones
            .iter()
            .find(|storage| storage.zone == wanted)
            .ok_or(InputError::NoZone(wanted))
    };
    let (raw_zone, ops_zone) = (zone(Zone::Raw)?, zone(Zone::Ops)?);
    let (database, root) = (ports.database, project.root.as_path());
    let clock = || Arc::clone(&secrets.clock);
    let port = |error| InputError::Raw(RawError::Storage(DuckLakeError::Port(error).into()));
    for zone in [raw_zone, ops_zone] {
        create_catalog_directory(zone, ports.files, root).map_err(port)?;
    }
    let value = catalog_connection(raw_zone, secrets, ports.files, root)?;
    let raw = open_raw(
        database,
        ports.files,
        raw_zone,
        root,
        value.as_ref().map(ExposeSecret::expose_secret),
        clock(),
    )
    .map_err(InputError::Raw)?;
    let value = catalog_connection(ops_zone, secrets, ports.files, root)?;
    let ops = open_ops(
        database,
        ports.files,
        ops_zone,
        root,
        value.as_ref().map(ExposeSecret::expose_secret),
        clock(),
    )
    .map_err(InputError::Raw)?;
    let latest = |error| InputError::Raw(RawError::Storage(error));
    Ok(InputStores {
        raw_version: raw.latest().map_err(latest)?,
        ops_version: ops.latest().map_err(latest)?,
        raw: Box::new(raw),
        ops: Box::new(ops),
        pii_key,
        witness: secrets.witness,
    })
}

/// Creates the directory of the catalog of `storage` when it is a local file, which DuckDB
/// does not create: with only `location` set, the first run finds none (MG-REQ-1550). A
/// catalog that opening refuses, inside `root`, creates nothing (MG-REQ-0515.2).
///
/// # Errors
///
/// The failure of the file system when it cannot create the directory.
pub fn create_catalog_directory(
    storage: &ZoneStorage,
    files: &dyn FileSystem,
    root: &Path,
) -> Result<(), PortError> {
    let (Catalog::DuckDb { file } | Catalog::Sqlite { file }) = &storage.catalog else {
        return Ok(());
    };
    let path = root.join(file);
    match path.parent() {
        Some(directory) if raw_catalog(files, storage, root, None).is_ok() => {
            files.create_dir_all(directory)
        }
        _ => Ok(()),
    }
}

/// The value of the secret of the catalog of `storage` when it is a `cloud` one, kept in a
/// [`SecretString`], which is zeroized when dropped (MG-REQ-1002). A secret file is one of
/// `files`, a relative path starting at `root`, the project root (MG-REQ-1008.4).
///
/// # Errors
///
/// Fails when the reference is malformed or its secret has no value.
pub fn catalog_connection(
    storage: &ZoneStorage,
    secrets: &CatalogSecrets<'_>,
    files: &dyn FileSystem,
    root: &Path,
) -> Result<Option<SecretString>, InputError> {
    let Catalog::Postgres { secret } = &storage.catalog else {
        return Ok(None);
    };
    let reference = Reference::parse(secret).ok_or_else(|| {
        InputError::Raw(RawError::MissingConnection {
            zone: storage.zone,
            secret: secret.clone(),
        })
    })?;
    let places = SecretPlaces {
        environment: secrets.environment,
        keychain: secrets.keychain,
        files,
        root,
        witness: secrets.witness,
    };
    let key = format!("{}.catalog", storage.zone.name());
    let value = places
        .resolve(&reference, &key)
        .map_err(InputError::Secret)?;
    Ok(Some(value))
}
