//! `mergus migrate [--rollback] [--dry-run]`, which brings the state to the version of the
//! binary after a backup or restores the newest one (MG-REQ-1553), `mergus migrate --project`,
//! which rewrites the project's files (MG-REQ-1554), and what every other command does first
//! with the version of the state (MG-REQ-1541).

use std::path::Path;

use mergus_project::PROD;
use mergus_upkeep::{Migrated, Rewriting, State};

use crate::Outcome;
use crate::commands::args::{self, Invocation};
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{
    Command, DRY_RUN, ENV, FILES, MANIFEST, RESTORE, SOURCE_ENV, TARGET_ENV,
};
use crate::commands::validate::source_line;
use mergus_contracts::Diagnostic;

/// Runs `migrate` for `invocation` (MG-REQ-1553) and returns its exit code and diagnostics.
///
/// # Errors
///
/// Fails when the project cannot be found, the state is newer than the binary or cannot be
/// read or written, or the output cannot be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CommandError> {
    let root = project::find(ports.environment, ports.files)?;
    let dry_run = invocation.flag(DRY_RUN);
    if invocation.flag(FILES) {
        let Rewriting { changed, left } =
            mergus_upkeep::rewrite(ports.files, ports.sql_parser, &root, dry_run)?;
        output.outcome(Outcome::ProjectMigrated {
            changed,
            left: left.iter().map(|list| list.message.clone()).collect(),
            dry_run,
        })?;
        let left = left.into_iter().collect();
        return Ok((exit::SUCCESS, left));
    }
    let state = state(ports, &root);
    let Migrated {
        from,
        to,
        backup,
        changed,
    } = if invocation.flag(RESTORE) {
        state.restore(dry_run)?
    } else {
        state.migrate(dry_run)?
    };
    output.outcome(Outcome::StateMigrated {
        from,
        to,
        backup,
        changed,
    })?;
    Ok((exit::SUCCESS, Vec::new()))
}

/// The error that stops the command of `arguments` before it runs, when it needs state and
/// the state is not of the binary's version (MG-REQ-1541.2, MG-REQ-1541.3); `None` when it
/// goes on. When it goes on, the roots it may write are marked with the state version if they
/// hold no state yet (MG-REQ-1541.1).
pub(crate) fn refused(ports: &Ports<'_>, arguments: &[String]) -> Option<CommandError> {
    let invocation = args::parse(arguments).ok()?;
    // `ui --manifest` reads nothing of the project.
    if !invocation.command.needs_state() || invocation.flag(MANIFEST) {
        return None;
    }
    let root = project::find(ports.environment, ports.files).ok()?;
    let state = state(ports, &root);
    let writes = invocation.command.writes_catalog() && !invocation.flag(DRY_RUN);
    let marked = state.check().and_then(|()| {
        if writes {
            state.mark(written_environment(&invocation))
        } else {
            Ok(())
        }
    });
    marked.err().map(CommandError::from)
}

/// The environment whose catalog root the command of `invocation` may write.
fn written_environment(invocation: &Invocation) -> &str {
    match invocation.command {
        Command::Promote => invocation.value(TARGET_ENV),
        Command::Rollback => invocation.value(SOURCE_ENV),
        _ => invocation.value(ENV),
    }
    .unwrap_or(PROD)
}

/// Whether the state of the project at `root` is of the binary's version, so that a command
/// may write its journal there.
pub(crate) fn current(ports: &Ports<'_>, root: &Path) -> bool {
    state(ports, root).check().is_ok()
}

/// The state roots of the project at `root`.
fn state<'a>(ports: &Ports<'a>, root: &Path) -> State<'a> {
    let settings = crate::commands::ops::settings(ports, root);
    State::of(ports.upkeep(), root, settings)
}

/// The warning of each deprecated form of the project of `command`, with the text of its
/// line; none for a command that does not give them, or when the project cannot be read,
/// which the command itself reports.
pub(crate) fn deprecated(ports: &Ports<'_>, command: Command) -> Vec<Diagnostic> {
    if !matches!(
        command,
        Command::Validate | Command::Plan | Command::Run | Command::Backfill
    ) {
        return Vec::new();
    }
    let Ok(root) = project::find(ports.environment, ports.files) else {
        return Vec::new();
    };
    mergus_upkeep::deprecated(ports.files, ports.sql_parser, &root)
        .into_iter()
        .map(|found| {
            let mut warning = found;
            warning.source = source_line(ports.files, &root, &warning);
            warning
        })
        .collect()
}
