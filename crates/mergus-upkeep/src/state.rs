//! The published documents of the stores of a project and their state version: its check, and the
//! marking of those that hold no state yet (MG-REQ-1541). Operations carries its own version, and
//! one of another version is kept beside a new one (MG-REQ-0536.4).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_catalog::{CatalogError, CatalogStore};
use mergus_contracts::Told;
use mergus_ports::FileSystem;
use mergus_project::{dev_folder, is_dev, read_configuration};

use crate::UpkeepError;

/// The state roots of a project: the published documents of each store (MG-REQ-1541.1). Those in
/// an object store cannot be read by this release.
pub struct State<'a> {
    /// Each folder of published documents, with the environments whose gold it is.
    catalogs: Vec<(CatalogStore<'a>, Vec<String>)>,
}

impl<'a> State<'a> {
    /// The state roots of the project at `root`, whose user has the cache directory `user`. A
    /// project whose configuration cannot be read has none here: the command itself reports its
    /// configuration.
    #[must_use]
    pub fn of(files: &'a dyn FileSystem, root: &Path, user: Option<&Path>) -> Self {
        let mut published: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
        if let Ok(configuration) = read_configuration(files, root) {
            let cache = configuration.cache(root, user);
            for environment in configuration.environments() {
                let Ok(mut seen) = configuration.for_environment(&environment) else {
                    continue;
                };
                if is_dev(&environment) {
                    let Some(cache) = &cache else { continue };
                    seen = seen.with_own_store(dev_folder(cache, root, &environment));
                }
                let warehouse = seen.warehouse(root);
                if !warehouse.in_object_store() {
                    let environments = published.entry(warehouse.published).or_default();
                    environments.push(environment);
                }
            }
        }
        let catalogs = published
            .into_iter()
            .map(|(folder, environments)| (CatalogStore::local(files, &folder), environments))
            .collect();
        Self { catalogs }
    }

    /// Checks that every state root is of the version of the binary (MG-REQ-1541.2,
    /// MG-REQ-1541.3).
    ///
    /// # Errors
    ///
    /// Fails with [`UpkeepError::Version`] when one is not.
    pub fn check(&self) -> Result<(), UpkeepError> {
        for (catalog, _) in &self.catalogs {
            if let Err(
                error @ (CatalogError::StateVersion { .. }
                | CatalogError::MalformedStateVersion { .. }),
            ) = catalog.check_state()
            {
                return Err((&error).into());
            }
        }
        Ok(())
    }

    /// Marks the published documents of `environment` with the version of the binary, when they
    /// hold no state yet (MG-REQ-1541.1).
    ///
    /// # Errors
    ///
    /// Fails when the marker cannot be written.
    pub fn mark(&self, environment: &str) -> Result<(), UpkeepError> {
        let written = self
            .catalogs
            .iter()
            .filter(|(_, environments)| environments.iter().any(|name| name == environment));
        for (catalog, _) in written {
            catalog.mark_state().map_err(|error| {
                UpkeepError::unwritable(Path::new(&catalog.root()), error.text())
            })?;
        }
        Ok(())
    }
}
