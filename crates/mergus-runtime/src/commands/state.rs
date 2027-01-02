//! What a command that needs state does first with its version (MG-REQ-1541).

use std::path::Path;

use mergus_contracts::Diagnostic;
use mergus_cycle::{CyclePorts, check_places, seen};
use mergus_project::{PROD, read_configuration};
use mergus_upkeep::State;

use crate::commands::args::{self, Invocation};
use crate::commands::error::CommandError;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{Command, DRY_RUN, ENV, MANIFEST, SOURCE_ENV, TARGET_ENV};

/// The error that stops the command of `arguments` before it runs, when it needs state and
/// the state is not of the binary's version (MG-REQ-1541.2, MG-REQ-1541.3); `None` when it
/// goes on. A command that writes is stopped too when a part of the project is where it cannot be
/// (MG-REQ-0538.4). When it goes on, the roots it may write are marked with the state version if they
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
    let written = written_environment(&invocation);
    if writes && let Some(problem) = misplaced(ports, &root, written) {
        return Some(CommandError::Misplaced(Box::new(problem)));
    }
    let marked = state
        .check()
        .and_then(|()| if writes { state.mark(written) } else { Ok(()) });
    marked.err().map(CommandError::from)
}

/// The first problem of the places of the project at `root` as `environment` sees them, so that
/// nothing is written where it cannot be (MG-REQ-0538.4).
fn misplaced(ports: &Ports<'_>, root: &Path, environment: &str) -> Option<Diagnostic> {
    let every = read_configuration(ports.files, root).ok()?;
    let cycle = CyclePorts {
        env: environment,
        ..ports.cycle()
    };
    let seen = seen(&cycle, root, &every).ok()?;
    let mut problems = check_places(ports.files, root, &seen).into_iter();
    problems.find(|problem| !problem.warning)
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
    let user = ports.environment.cache_dir();
    State::of(ports.files, root, user.as_deref())
}
