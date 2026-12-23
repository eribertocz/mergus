//! The state version of a project (MG-REQ-1541): the check before a command that needs state,
//! and `mergus migrate [--rollback] [--dry-run] [--yes]`, which brings the state to the
//! binary's state version after a backup, or restores the newest backup (MG-REQ-1552,
//! MG-REQ-1553). `mergus migrate --project` rewrites the project's files instead
//! (MG-REQ-1554).
//!
//! The state roots are `.mergus/`, the ops database and the catalog root of every
//! environment of `project.toml` (MG-REQ-1553.1). Only a local catalog root is read: a
//! `cloud` gold cannot be read by this release.

mod backup;
mod checks;
mod partition_by;
mod secret_reference;
mod state;
mod values;

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use mergus_catalog::{CatalogStore, Rewrite, STATE_FILE, STATE_VERSION, StateFound, marker};
use mergus_ops::OpsStore;
use mergus_ops::migrations::compare;
use mergus_ops::tables::CONTRACT_VERSION;
use serde_json::json;

use crate::commands::args::Invocation;
use crate::commands::diagnostic::Diagnostic;
use crate::commands::error::CliError;
use crate::commands::exit;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{DRY_RUN, FILES, RESTORE};
use state::{State, older_only, refusal, shown, unwritable};

pub use secret_reference::{deprecated, references};
pub use state::{current, refused};

/// One planned change of a migration: the store it is in, `None` for `.mergus/`, and the
/// file.
struct Change<'s, 'a> {
    store: Option<&'s CatalogStore<'a>>,
    rewrite: Rewrite,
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
            changed.push(shown(&state.ops.database()));
        }
        changed.sort();
        changed
    }
}

/// Runs `migrate` for `invocation` (MG-REQ-1553) and returns its exit code and diagnostics.
///
/// # Errors
///
/// Fails when the project cannot be found, the state is newer than the binary or cannot be
/// read or written, or the output cannot be written.
pub fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CliError> {
    if invocation.flag(FILES) {
        let left = secret_reference::rewrite(ports, invocation, output)?;
        return Ok((exit::SUCCESS, left));
    }
    let root = project::find(ports.environment, ports.files)?;
    let state = State::of(ports, &root);
    if invocation.flag(RESTORE) {
        let restored = backup::restore(ports, &state, invocation.flag(DRY_RUN))?;
        return finish(output, restored);
    }
    let planned = plan(ports, &state)?;
    let changed = planned.changed(&state);
    if changed.is_empty() || invocation.flag(DRY_RUN) {
        return finish(output, Outcome::new(planned.from, None, changed));
    }
    let backup = backup::save(ports, &state, planned.from, &planned.changes)?;
    if planned.ops
        && let Some(database) = ports.ops_database
    {
        OpsStore::open(database, ports.files, &state.ops)
            .map_err(|error| CliError::Unreadable(error.to_string()))?;
    }
    for change in &planned.changes {
        write(ports, change)?;
    }
    finish(output, Outcome::new(planned.from, Some(backup), changed))
}

/// Plans the migration of every state root to the binary's state version.
///
/// # Errors
///
/// Fails with [`CliError::NewerState`] when a root is newer than the binary, and with
/// [`CliError::Unreadable`] when one cannot be read.
fn plan<'s, 'a>(ports: &Ports<'_>, state: &'s State<'a>) -> Result<Planned<'s, 'a>, CliError> {
    let mut from = STATE_VERSION;
    let mut changes = Vec::new();
    for (catalog, environments) in &state.catalogs {
        if let StateFound::Version(found) = catalog.state_version().map_err(|e| refusal(&e))? {
            from = from.min(found);
        }
        let rewrites = catalog.migration(environments).map_err(|e| refusal(&e))?;
        changes.extend(rewrites.into_iter().map(|rewrite| Change {
            store: Some(catalog),
            rewrite,
        }));
    }
    let ops = match state.ops_version(ports) {
        Some(found) => match compare(&found, CONTRACT_VERSION) {
            Some(Ordering::Greater) => {
                return Err(CliError::NewerState {
                    path: shown(&state.ops.database()),
                    found: format!("mergus_ops {found}"),
                    binary: format!("mergus_ops {CONTRACT_VERSION}"),
                });
            }
            Some(Ordering::Less) => true,
            Some(Ordering::Equal) | None => false,
        },
        None => false,
    };
    let local = state.local(ports.files)?;
    local
        .check(&shown(&state.dir))
        .or_else(|error| older_only(&error))?;
    if let StateFound::Version(found) = local
        && found != STATE_VERSION
    {
        from = from.min(found);
        let key = shown(&state.dir.join(STATE_FILE));
        let before = ports.files.read(Path::new(&key)).ok();
        let after = marker(STATE_VERSION);
        changes.push(Change {
            store: None,
            rewrite: Rewrite { key, before, after },
        });
    }
    Ok(Planned { from, changes, ops })
}

/// Writes the file of `change`.
fn write(ports: &Ports<'_>, change: &Change<'_, '_>) -> Result<(), CliError> {
    let Rewrite { key, after, .. } = &change.rewrite;
    match change.store {
        Some(store) => store.put_raw(key, after),
        None => {
            let dir = Path::new(key).parent().unwrap_or(Path::new(""));
            mergus_catalog::write_marker(ports.files, dir, STATE_VERSION)
        }
    }
    .map_err(|error| unwritable(Path::new(key), &error))
}

/// What `migrate` did or would do (MG-REQ-1553.4).
struct Outcome {
    from: u32,
    to: u32,
    backup: Option<PathBuf>,
    changed: Vec<String>,
}

impl Outcome {
    fn new(from: u32, backup: Option<PathBuf>, changed: Vec<String>) -> Self {
        Self {
            from,
            to: STATE_VERSION,
            backup,
            changed,
        }
    }
}

/// Prints `outcome`: with `--json` one object alone, otherwise a line and the paths.
fn finish(output: &mut Output<'_>, outcome: Outcome) -> Result<(u8, Vec<Diagnostic>), CliError> {
    if output.json() {
        let object = json!({
            "from": outcome.from,
            "to": outcome.to,
            "backup": outcome.backup.as_deref().map(shown),
            "changed": outcome.changed,
        });
        output.object(&object)?;
        return Ok((exit::SUCCESS, Vec::new()));
    }
    let mut text = if outcome.changed.is_empty() {
        format!(
            "The state is at state version {}: nothing to change.\n",
            outcome.to
        )
    } else {
        match &outcome.backup {
            Some(backup) => format!(
                "The state went from state version {} to {}; its backup is in {}.\n",
                outcome.from,
                outcome.to,
                shown(backup)
            ),
            None => format!(
                "The state would go from state version {} to {}, changing:\n",
                outcome.from, outcome.to
            ),
        }
    };
    for path in &outcome.changed {
        text.push_str(&format!("  {path}\n"));
    }
    output.report(&text)?;
    Ok((exit::SUCCESS, Vec::new()))
}
