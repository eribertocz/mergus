//! The journal and the actor of a run that starts.

use mergus_contracts::generated::mergus_events_v1::{Actor, ActorKind};
use mergus_contracts::{Text, text};

use super::Ops;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::limits;
use crate::commands::output::Output;
use crate::commands::ports::Ports;

/// Opens the journal of the run of `invocation`, when its command has one: only `run`,
/// `backfill` and `promote` (MG-REQ-1102.1, MG-REQ-1222.4). The journals other runs left are
/// loaded before anything else (MG-REQ-1102.4), and who started the run is the account of the
/// process (MG-REQ-1108.1).
pub(crate) fn journal<'a>(
    ports: &Ports<'a>,
    invocation: &Invocation,
    output: &mut Output<'a>,
) -> Result<(), CommandError> {
    if invocation.command.journals() {
        let retries_left = limits::retries_of(invocation);
        let ops = Ops::open(ports, output.run_id()).map(|ops| ops.with_retries_left(retries_left));
        output.attach(ops, actor(ports)?);
    }
    Ok(())
}

/// The person who started the command: the account the operating system reports for the
/// process, never a variable, an argument or a project file (MG-REQ-1108.1).
///
/// # Errors
///
/// Fails with [`CommandError::Internal`] when the system cannot say: a run with no actor is not
/// possible.
fn actor(ports: &Ports<'_>) -> Result<Actor, CommandError> {
    let id = ports.environment.account().map_err(|error| {
        CommandError::Internal(text!(
            "runtime-unknown-actor",
            error = error.text::<Text, _>()
        ))
    })?;
    Ok(Actor {
        id,
        kind: ActorKind::Person,
        on_behalf_of: None,
    })
}
