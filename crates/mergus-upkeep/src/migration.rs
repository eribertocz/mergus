//! The migration of the state of a project to the version of the binary, after a backup, and
//! the restore of the newest one (MG-REQ-1552, MG-REQ-1553).

use mergus_contracts::Told;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use mergus_catalog::{CatalogStore, Rewrite, STATE_FILE, STATE_VERSION, StateFound, marker};
use mergus_ops::OpsStore;
use mergus_ops::migrations::compare;
use mergus_ops::tables::CONTRACT_VERSION;

use crate::state::{State, older_only};
use crate::{UpkeepError, saved};

/// What a migration of the state did, or would do (MG-REQ-1553.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Migrated {
    /// The state version it started from.
    pub from: u32,
    /// The state version it ended at.
    pub to: u32,
    /// Where the backup is; `None` when nothing was changed.
    pub backup: Option<PathBuf>,
    /// The paths it changed, sorted.
    pub changed: Vec<String>,
}

/// One planned change of a migration: the store it is in, `None` for `.mergus/`, and the
/// file.
pub(crate) struct Change<'s, 'a> {
    pub(crate) store: Option<&'s CatalogStore<'a>>,
    pub(crate) rewrite: Rewrite,
}

/// What a migration changes: the state version it starts from, the files it writes, in
/// order, `.mergus/` last so that an interrupted migration is found again (MG-REQ-1552.2),
/// and whether the ops database is migrated.
struct Planned<'s, 'a> {
    from: u32,
    changes: Vec<Change<'s, 'a>>,
    ops: bool,
}

impl Planned<'_, '_> {
    /// The paths it changes, sorted (MG-REQ-1553.4).
    fn changed(&self, state: &State<'_>) -> Vec<String> {
        let mut changed: Vec<String> = self
            .changes
            .iter()
            .map(|change| change.rewrite.key.clone())
            .collect();
        if self.ops {
            changed.push(state.ops.database().display().to_string());
        }
        changed.sort();
        changed
    }
}

impl State<'_> {
    /// Brings every state root to the version of the binary after a backup; with `dry_run`,
    /// only says what it would change (MG-REQ-1553).
    ///
    /// # Errors
    ///
    /// Fails when the state is newer than the binary, or cannot be read or written.
    pub fn migrate(&self, dry_run: bool) -> Result<Migrated, UpkeepError> {
        let planned = plan(self)?;
        let changed = planned.changed(self);
        let mut migrated = Migrated {
            from: planned.from,
            to: STATE_VERSION,
            backup: None,
            changed,
        };
        if migrated.changed.is_empty() || dry_run {
            return Ok(migrated);
        }
        let backup = saved::save(self, planned.from, &planned.changes)?;
        if planned.ops
            && let Some(database) = self.ports.ops_database
        {
            OpsStore::open(database, self.ports.files, &self.ops)
                .map_err(|error| UpkeepError::Unreadable(error.text()))?;
        }
        for change in &planned.changes {
            write(self, change)?;
        }
        migrated.backup = Some(backup);
        Ok(migrated)
    }
}

/// Plans the migration of every state root to the binary's state version.
///
/// # Errors
///
/// Fails with [`UpkeepError::Newer`] when a root is newer than the binary, and with
/// [`UpkeepError::Unreadable`] when one cannot be read.
fn plan<'s, 'a>(state: &'s State<'a>) -> Result<Planned<'s, 'a>, UpkeepError> {
    let mut from = STATE_VERSION;
    let mut changes = Vec::new();
    for (catalog, environments) in &state.catalogs {
        if let StateFound::Version(found) =
            catalog.state_version().map_err(|e| UpkeepError::from(&e))?
        {
            from = from.min(found);
        }
        let rewrites = catalog
            .migration(environments)
            .map_err(|e| UpkeepError::from(&e))?;
        changes.extend(rewrites.into_iter().map(|rewrite| Change {
            store: Some(catalog),
            rewrite,
        }));
    }
    let ops = match state.ops_version() {
        Some(found) => {
            if let Some(error) = UpkeepError::newer_ops(&state.ops.database(), &found) {
                return Err(error);
            }
            compare(&found, CONTRACT_VERSION) == Some(Ordering::Less)
        }
        None => false,
    };
    let local = state.local()?;
    local
        .check(&state.dir.display().to_string())
        .or_else(|error| older_only(&error))?;
    if let StateFound::Version(found) = local
        && found != STATE_VERSION
    {
        from = from.min(found);
        let key = state.dir.join(STATE_FILE).display().to_string();
        let before = state.ports.files.read(Path::new(&key)).ok();
        let after = marker(STATE_VERSION);
        changes.push(Change {
            store: None,
            rewrite: Rewrite { key, before, after },
        });
    }
    Ok(Planned { from, changes, ops })
}

/// Writes the file of `change`.
fn write(state: &State<'_>, change: &Change<'_, '_>) -> Result<(), UpkeepError> {
    let Rewrite { key, after, .. } = &change.rewrite;
    match change.store {
        Some(store) => store.put_raw(key, after),
        None => {
            let dir = Path::new(key).parent().unwrap_or(Path::new(""));
            mergus_catalog::write_marker(state.ports.files, dir, STATE_VERSION)
        }
    }
    .map_err(|error| UpkeepError::unwritable(Path::new(key), error.text()))
}
