//! What a command that needs state does first with its version (MG-REQ-1541).

use std::path::Path;

use mergus_project::PROD;
use mergus_upkeep::State;

use crate::commands::args::{self, Invocation};
use crate::commands::error::CommandError;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{Command, DRY_RUN, ENV, MANIFEST, SOURCE_ENV, TARGET_ENV};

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
