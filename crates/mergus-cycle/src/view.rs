//! What the cycle works with: its ports, and the project as one environment sees it
//! (MG-REQ-1206.2).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_load::CatalogSecrets;
use mergus_ports::{
    Clock, Database, Environment, FileSystem, Keychain, PortError, Random, SqlParser, Writer,
};
use mergus_project::{
    Configuration, ReadModel, ReadProject, UndeclaredEnvironment, called, dev_folder, is_dev,
    work_folder,
};
use mergus_security::{PiiKey, SecretPlaces, Witness};

use crate::{CycleError, Stop};

#[cfg(test)]
mod tests;

/// The ports the cycle uses, and the environment it works on.
#[derive(Clone)]
pub struct CyclePorts<'a> {
    /// The files of the project.
    pub files: &'a dyn FileSystem,
    /// The variables that hold secret values, and the user cache directory.
    pub environment: &'a dyn Environment,
    /// The keychain that holds secret values (MG-REQ-1004).
    pub keychain: &'a dyn Keychain,
    /// The clock of a run.
    pub clock: &'a dyn Clock,
    /// The clock the DuckLake adapters read, only to expire snapshots: neither a run nor a
    /// read expires one.
    pub adapter_clock: Arc<dyn Clock>,
    /// Random numbers.
    pub random: &'a dyn Random,
    /// The SQL parser of DuckDB (MG-REQ-0193).
    pub sql_parser: &'a dyn SqlParser,
    /// The DuckDB that computes and reads sources; `None` without a user cache directory for
    /// its extensions.
    pub database: Option<&'a dyn Database>,
    /// Remembers each secret value read (MG-REQ-0145); `None` checks nothing.
    pub witness: Option<&'a Witness>,
    /// Who the versions of the store say wrote them (MG-REQ-0552.1); `None` for a command that
    /// writes none.
    pub writer: Option<&'a Writer>,
    /// The name of the environment (MG-REQ-1206.3).
    pub env: &'a str,
}

impl<'a> CyclePorts<'a> {
    /// Where the secret references of the project at `root` are resolved (MG-REQ-1001,
    /// MG-REQ-1008.4).
    #[must_use]
    pub fn secrets<'b>(&self, root: &'b Path) -> SecretPlaces<'b>
    where
        'a: 'b,
    {
        SecretPlaces {
            environment: self.environment,
            keychain: self.keychain,
            files: self.files,
            root,
            witness: self.witness,
        }
    }

    /// The work folder of the project at `root` with `configuration`, in the cache folder of the
    /// user (MG-REQ-0540).
    ///
    /// # Errors
    ///
    /// Fails with [`CycleError::NoDatabase`] when the user has no cache directory.
    pub fn work(&self, root: &Path, configuration: &Configuration) -> Result<PathBuf, CycleError> {
        let user = self.environment.cache_dir();
        let cache = configuration.cache(root, user.as_deref());
        Ok(work_folder(&cache.ok_or(CycleError::NoDatabase)?, root))
    }

    /// The secrets of the catalogs in PostgreSQL.
    #[must_use]
    pub fn catalog_secrets(&self) -> CatalogSecrets<'a> {
        CatalogSecrets {
            environment: self.environment,
            keychain: self.keychain,
            clock: Arc::clone(&self.adapter_clock),
            witness: self.witness,
            writer: self.writer,
        }
    }

    /// The key of the pseudonyms of a sampled `pii` value (MG-REQ-0815.4), resolved only when a
    /// source of `read` has `[pii]` decisions, which every `pii` label comes from; `None` when it
    /// does not resolve.
    #[must_use]
    pub fn pii_key(&self, read: &ReadProject) -> Option<PiiKey> {
        let mut sources = read.configuration.sources.iter();
        sources
            .any(|source| source.file.value.get("pii").is_some())
            .then(|| mergus_security::pii_key(self.env, self.environment, self.keychain).ok())
            .flatten()
    }

    /// The DuckDB of a command that needs one.
    ///
    /// # Errors
    ///
    /// Fails with [`CycleError::NoDatabase`] when there is none.
    pub fn needed_database(&self) -> Result<&'a dyn Database, CycleError> {
        self.database.ok_or(CycleError::NoDatabase)
    }
}

/// A project read whole, as one environment sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectView {
    /// The project, with the configuration of the environment.
    pub read: ReadProject,
    /// The configuration of every environment, as `project.toml` declares it.
    pub every: Configuration,
}

impl ProjectView {
    /// `read`, whose configuration is that of every environment, seen from the environment of
    /// `ports`.
    ///
    /// # Errors
    ///
    /// Fails with [`UndeclaredEnvironment`] when the project does not declare it.
    pub fn of(
        ports: &CyclePorts<'_>,
        mut read: ReadProject,
    ) -> Result<Self, UndeclaredEnvironment> {
        let seen = seen(ports, &read.root, &read.configuration)?;
        let every = std::mem::replace(&mut read.configuration, seen);
        Ok(Self { read, every })
    }
}

/// The model of `read` named `name`.
#[must_use]
pub fn find_model<'p>(read: &'p ReadProject, name: &str) -> Option<&'p ReadModel> {
    read.models.iter().find(|model| model.options.name == name)
}

/// The model of `read` that a person names `name`, however they write its capitals and its accents
/// (MG-REQ-0608).
///
/// # Errors
///
/// Fails with the closest name when there is none (MG-REQ-1352.3).
pub fn named_model<'p>(read: &'p ReadProject, name: &str) -> Result<&'p ReadModel, CycleError> {
    let mut models = read.models.iter();
    let found = models.find(|model| called(name, [model.options.name.as_str()]).is_some());
    found.ok_or_else(|| {
        let names = read.models.iter().map(|model| model.options.name.as_str());
        CycleError::unknown("model", name, names)
    })
}

/// The names of the models of `read` that read the model `name`, sorted.
#[must_use]
pub fn readers<'p>(read: &'p ReadProject, name: &str) -> Vec<&'p str> {
    let reads = |model: &&ReadModel| model.inputs.iter().any(|input| input == name);
    let readers = read.models.iter().filter(reads);
    let mut names: Vec<&str> = readers.map(|model| model.options.name.as_str()).collect();
    names.sort_unstable();
    names
}

/// `configuration`, that of the project at `root` for every environment, seen from the
/// environment of `ports`: its own store (MG-REQ-1206.2), which a `dev-*` one has in the cache
/// folder of the user in place of the project's (MG-REQ-1205.1). Operations are the project's:
/// their settings come from `configuration`.
///
/// # Errors
///
/// Fails with [`UndeclaredEnvironment`] when the project does not declare the environment.
pub fn seen(
    ports: &CyclePorts<'_>,
    root: &Path,
    configuration: &Configuration,
) -> Result<Configuration, UndeclaredEnvironment> {
    let seen = configuration.for_environment(ports.env)?;
    Ok(match own_store(ports, root, configuration) {
        Some(folder) => seen.with_own_store(folder),
        None => seen,
    })
}

/// The folder of the store of the environment of `ports` when it is a `dev-*` one
/// (MG-REQ-1205.1); `None` for another one, or without a cache folder.
fn own_store(
    ports: &CyclePorts<'_>,
    root: &Path,
    configuration: &Configuration,
) -> Option<PathBuf> {
    if !is_dev(ports.env) {
        return None;
    }
    let user = ports.environment.cache_dir();
    let cache = configuration.cache(root, user.as_deref())?;
    Some(dev_folder(&cache, root, ports.env))
}

/// Makes the folder of the store of a `dev-*` environment, which only the running user can read,
/// ready for a run (MG-REQ-1205.1). Another environment has none.
///
/// # Errors
///
/// Fails with [`CycleError::Unreadable`] when it cannot be made.
pub(crate) fn prepare_own_store(
    ports: &CyclePorts<'_>,
    root: &Path,
    configuration: &Configuration,
) -> Result<(), Stop> {
    if let Some(folder) = own_store(ports, root, configuration) {
        let made = ports.files.create_private_dir(&folder);
        made.map_err(|error: PortError| CycleError::Unreadable(error.text()))?;
    }
    Ok(())
}
