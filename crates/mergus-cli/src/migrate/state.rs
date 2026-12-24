//! The state roots of a project and the check of their state version before a command that
//! needs state (MG-REQ-1541.2, MG-REQ-1541.3); the first command marks the roots that hold no
//! state yet (MG-REQ-1541.1).

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_adapter_ducklake::{Profile, Zone, zone_storage};
use mergus_catalog::{CatalogError, CatalogStore, STATE_FILE, StateFound, read_marker};
use mergus_ops::migrations::compare;
use mergus_ops::tables::CONTRACT_VERSION;
use mergus_ops::{OpsSettings, ops_version};
use mergus_ports::FileSystem;
use mergus_project::{PROD, read_configuration};

use crate::args::{self, Invocation};
use crate::commands::{Command, DRY_RUN, ENV, SOURCE_ENV, TARGET_ENV};
use crate::error::CliError;
use crate::project;
use crate::run::Ports;

/// The directory of the state under the project root.
const STATE_DIR: &str = ".mergus";

/// The directories of `.mergus/` that only a run writes: a `.mergus/` that holds one of them
/// and no marker holds state of version `0` (MG-REQ-1552.1). The ops database, which may lie
/// in `.mergus/ops/`, carries its own version (MG-REQ-1547).
const STATE_ENTRIES: [&str; 1] = ["work"];

/// The state roots of a project.
pub(super) struct State<'a> {
    /// `.mergus/` under the project root.
    pub(super) dir: PathBuf,
    /// The ops directory and its database.
    pub(super) ops: OpsSettings,
    /// Each local catalog root, with the environments whose gold it is.
    pub(super) catalogs: Vec<(CatalogStore<'a>, Vec<String>)>,
}

impl<'a> State<'a> {
    /// The state roots of the project at `root`. A project whose configuration cannot be read
    /// has no catalog root here: the command itself reports its configuration.
    pub(super) fn of(ports: &Ports<'a>, root: &Path) -> Self {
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
            dir: root.join(STATE_DIR),
            ops: crate::ops::settings(ports, root),
            catalogs,
        }
    }

    /// The state version of `.mergus/`.
    pub(super) fn local(&self, files: &dyn FileSystem) -> Result<StateFound, CliError> {
        if let Some(version) = read_marker(files, &self.dir).map_err(|error| refusal(&error))? {
            return Ok(StateFound::Version(version));
        }
        for entry in STATE_ENTRIES {
            let path = self.dir.join(entry);
            if files
                .exists(&path)
                .map_err(|error| unreadable(&path, &error))?
            {
                // The marker comes before any state: state another command wrote since the
                // first look has its marker now, and state without one is of 0.8.
                let marked = read_marker(files, &self.dir).map_err(|error| refusal(&error))?;
                return Ok(StateFound::Version(marked.unwrap_or(0)));
            }
        }
        Ok(StateFound::Fresh)
    }

    /// The `mergus_ops` version of the ops database, `None` when it does not exist or cannot
    /// be opened now, which the command itself reports.
    pub(super) fn ops_version(&self, ports: &Ports<'_>) -> Option<String> {
        let database = ports.ops_database?;
        ops_version(database, ports.files, &self.ops).ok().flatten()
    }

    /// Checks every state root (MG-REQ-1541.2, MG-REQ-1541.3).
    fn check(&self, ports: &Ports<'_>) -> Result<(), CliError> {
        self.local(ports.files)?
            .check(&shown(&self.dir))
            .map_err(|error| refusal(&error))?;
        if let Some(found) = self.ops_version(ports)
            && compare(&found, CONTRACT_VERSION) == Some(Ordering::Greater)
        {
            return Err(CliError::NewerState {
                path: shown(&self.ops.database()),
                found: format!("mergus_ops {found}"),
                binary: format!("mergus_ops {CONTRACT_VERSION}"),
            });
        }
        for (catalog, _) in &self.catalogs {
            match catalog.check_state() {
                Err(error @ CatalogError::StateVersion { .. }) => return Err(refusal(&error)),
                Err(error @ CatalogError::MalformedStateVersion { .. }) => {
                    return Err(refusal(&error));
                }
                Ok(()) | Err(_) => {}
            }
        }
        Ok(())
    }
}

/// The error that stops the command of `arguments` before it runs, when it needs state and
/// the state is not of the binary's version (MG-REQ-1541.2, MG-REQ-1541.3); `None` when it
/// goes on. When it goes on, `.mergus/` and the catalog root it may write are marked with the
/// state version if they hold no state yet (MG-REQ-1541.1).
pub(crate) fn refused(ports: &Ports<'_>, arguments: &[String]) -> Option<CliError> {
    let invocation = args::parse(arguments).ok()?;
    if !invocation.command.needs_state() {
        return None;
    }
    let root = project::find(ports.environment, ports.files).ok()?;
    let state = State::of(ports, &root);
    if let Err(error) = state.check(ports) {
        return Some(error);
    }
    mark(ports, &state, &invocation).err()
}

/// Whether the state of the project at `root` is of the binary's version, so that a command
/// may write its journal there.
pub(crate) fn current(ports: &Ports<'_>, root: &Path) -> bool {
    State::of(ports, root).check(ports).is_ok()
}

/// Marks `.mergus/` and the catalog root that the command of `invocation` may write, when it
/// writes state and they hold no state yet; nothing with `--dry-run`.
fn mark(ports: &Ports<'_>, state: &State<'_>, invocation: &Invocation) -> Result<(), CliError> {
    if invocation.flag(DRY_RUN) || !invocation.command.writes_catalog() {
        return Ok(());
    }
    if state.local(ports.files)? == StateFound::Fresh {
        mergus_catalog::create_marker(ports.files, &state.dir)
            .map_err(|error| unwritable(&state.dir.join(STATE_FILE), &error))?;
    }
    let environment = match invocation.command {
        Command::Promote => invocation.value(TARGET_ENV),
        Command::Rollback => invocation.value(SOURCE_ENV),
        _ => invocation.value(ENV),
    }
    .unwrap_or(PROD);
    let written = state
        .catalogs
        .iter()
        .filter(|(_, environments)| environments.iter().any(|name| name == environment));
    for (catalog, _) in written {
        catalog
            .mark_state()
            .map_err(|error| unwritable(Path::new(&catalog.root()), &error))?;
    }
    Ok(())
}

/// Lets older state pass, which `migrate` migrates, and refuses newer state.
pub(super) fn older_only(error: &CatalogError) -> Result<(), CliError> {
    match error {
        CatalogError::StateVersion { found, binary, .. } if found < binary => Ok(()),
        error => Err(refusal(error)),
    }
}

/// The error of the binary for `error` of the state.
pub(super) fn refusal(error: &CatalogError) -> CliError {
    match error {
        CatalogError::StateVersion { key, found, binary } => {
            let path = key.clone();
            let newer = found > binary;
            let found = format!("state version {found}");
            let binary = format!("state version {binary}");
            if newer {
                CliError::NewerState {
                    path,
                    found,
                    binary,
                }
            } else {
                CliError::OlderState {
                    path,
                    found,
                    binary,
                }
            }
        }
        error => CliError::Unreadable(error.to_string()),
    }
}

pub(super) fn unreadable(path: &Path, error: &impl std::fmt::Display) -> CliError {
    CliError::Unreadable(format!("`{}`: {error}", shown(path)))
}

pub(super) fn unwritable(path: &Path, error: &impl std::fmt::Display) -> CliError {
    CliError::Unwritable {
        path: shown(path),
        message: error.to_string(),
    }
}

pub(super) fn shown(path: &Path) -> String {
    path.display().to_string()
}
