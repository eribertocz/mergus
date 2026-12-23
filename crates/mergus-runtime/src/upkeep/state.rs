//! The state roots of a project and their state version: its check, and the marking of the roots
//! that hold no state yet (MG-REQ-1541).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::{Profile, Zone, zone_storage};
use mergus_catalog::{
    CatalogError, CatalogStore, STATE_FILE, STATE_VERSION, StateFound, read_marker,
};
use mergus_ops::{OpsSettings, ops_version};
use mergus_project::read_configuration;

use super::{UpkeepError, UpkeepPorts};

/// The directory of the state under the project root.
const STATE_DIR: &str = ".mergus";

/// The directories of `.mergus/` that only a run writes: a `.mergus/` that holds one of them
/// and no marker holds state of version `0` (MG-REQ-1552.1). The ops database, which may lie
/// in `.mergus/ops/`, carries its own version (MG-REQ-1547).
const STATE_ENTRIES: [&str; 1] = ["work"];

/// The state roots of a project: `.mergus/`, the ops database and each local catalog root
/// (MG-REQ-1553.1). A `cloud` gold cannot be read by this release.
pub struct State<'a> {
    pub(super) ports: UpkeepPorts<'a>,
    /// `.mergus/` under the project root.
    pub(super) dir: PathBuf,
    /// The ops directory and its database.
    pub(super) ops: OpsSettings,
    /// Each local catalog root, with the environments whose gold it is.
    pub(super) catalogs: Vec<(CatalogStore<'a>, Vec<String>)>,
}

impl<'a> State<'a> {
    /// The state roots of the project at `root`, whose ops database is that of `ops`. A
    /// project whose configuration cannot be read has no catalog root here: the command itself
    /// reports its configuration.
    #[must_use]
    pub fn of(ports: UpkeepPorts<'a>, root: &Path, ops: OpsSettings) -> Self {
        let mut golds: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
        if let Ok(configuration) = read_configuration(ports.files, root) {
            for environment in configuration.environments() {
                let Ok(seen) = configuration.for_environment(&environment) else {
                    continue;
                };
                let gold = zone_storage(&seen).into_iter().find(|storage| {
                    storage.zone == Zone::Gold && storage.profile != Profile::Cloud
                });
                if let Some(gold) = gold {
                    let location = Path::new(&gold.location);
                    let path = if location.is_absolute() {
                        location.to_path_buf()
                    } else {
                        root.join(location)
                    };
                    golds.entry(path).or_default().push(environment);
                }
            }
        }
        let catalogs = golds
            .into_iter()
            .map(|(gold, environments)| (CatalogStore::local(ports.files, &gold), environments))
            .collect();
        Self {
            ports,
            dir: root.join(STATE_DIR),
            ops,
            catalogs,
        }
    }

    /// The state version of `.mergus/`.
    pub(super) fn local(&self) -> Result<StateFound, UpkeepError> {
        let files = self.ports.files;
        if let Some(version) =
            read_marker(files, &self.dir).map_err(|error| UpkeepError::from(&error))?
        {
            return Ok(StateFound::Version(version));
        }
        for entry in STATE_ENTRIES {
            let path = self.dir.join(entry);
            if files
                .exists(&path)
                .map_err(|error| UpkeepError::unreadable(&path, &error))?
            {
                return Ok(StateFound::Version(0));
            }
        }
        Ok(StateFound::Fresh)
    }

    /// The `mergus_ops` version of the ops database, `None` when it does not exist or cannot
    /// be opened now, which the command itself reports.
    pub(super) fn ops_version(&self) -> Option<String> {
        let database = self.ports.ops_database?;
        ops_version(database, self.ports.files, &self.ops)
            .ok()
            .flatten()
    }

    /// Checks that every state root is of the version of the binary (MG-REQ-1541.2,
    /// MG-REQ-1541.3).
    ///
    /// # Errors
    ///
    /// Fails with [`UpkeepError::Older`] or [`UpkeepError::Newer`] when one is not, and with
    /// [`UpkeepError::Unreadable`] when `.mergus/` cannot be read.
    pub fn check(&self) -> Result<(), UpkeepError> {
        self.local()?
            .check(&self.dir.display().to_string())
            .map_err(|error| UpkeepError::from(&error))?;
        if let Some(error) = self
            .ops_version()
            .and_then(|found| UpkeepError::newer_ops(&self.ops.database(), &found))
        {
            return Err(error);
        }
        for (catalog, _) in &self.catalogs {
            match catalog.check_state() {
                Err(
                    error @ (CatalogError::StateVersion { .. }
                    | CatalogError::MalformedStateVersion { .. }),
                ) => return Err((&error).into()),
                Ok(()) | Err(_) => {}
            }
        }
        Ok(())
    }

    /// Marks `.mergus/` and the catalog root of `environment` with the version of the binary,
    /// when they hold no state yet (MG-REQ-1541.1).
    ///
    /// # Errors
    ///
    /// Fails when `.mergus/` cannot be read or a marker cannot be written.
    pub fn mark(&self, environment: &str) -> Result<(), UpkeepError> {
        if self.local()? == StateFound::Fresh {
            mergus_catalog::write_marker(self.ports.files, &self.dir, STATE_VERSION)
                .map_err(|error| UpkeepError::unwritable(&self.dir.join(STATE_FILE), &error))?;
        }
        let written = self
            .catalogs
            .iter()
            .filter(|(_, environments)| environments.iter().any(|name| name == environment));
        for (catalog, _) in written {
            catalog
                .mark_state()
                .map_err(|error| UpkeepError::unwritable(Path::new(&catalog.root()), &error))?;
        }
        Ok(())
    }
}

/// Lets older state pass, which a migration migrates, and refuses newer state.
pub(super) fn older_only(error: &CatalogError) -> Result<(), UpkeepError> {
    match error {
        CatalogError::StateVersion { found, binary, .. } if found < binary => Ok(()),
        error => Err(error.into()),
    }
}
