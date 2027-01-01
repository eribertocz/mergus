//! `mergus versions [<table>] [--limit <n>]` (MG-REQ-0552.2).

use mergus_command::values::count;
use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_events_v1::{CommandResult, StoreVersion};
use mergus_contracts::time::rfc3339;
use mergus_cycle::{CycleError, ProjectView, Stop, Version, read_loads, versions};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::halt::Halt;
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{LIMIT, TABLE};

/// The versions `--limit` lists when it is not given.
const DEFAULT_LIMIT: u64 = 20;

/// Lists the versions the store keeps, or those that changed a table. It reads no model, so that a
/// person finds an earlier version when one has an error.
///
/// # Errors
///
/// Halts with the problems of `project.toml`, and when the store cannot be read or the output cannot
/// be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, Halt> {
    let root = project::find(ports.environment, ports.files)?;
    let (read, _) = read_loads(ports.files, &root).map_err(Stop::from)?;
    let view = ProjectView::of(&ports.cycle(), read).map_err(CycleError::from)?;
    let limit = invocation.value(LIMIT).and_then(count);
    let limit = usize::try_from(limit.unwrap_or(DEFAULT_LIMIT)).unwrap_or(usize::MAX);
    let table = invocation.value(TABLE);
    let versions = versions(&ports.cycle(), &view.read, table, limit)?;
    output.outcome(Outcome::Result(Box::new(CommandResult {
        versions: Some(versions.into_iter().map(said).collect()),
        ..no_result()
    })))?;
    Ok(Vec::new())
}

/// What a result says of `version`.
pub(crate) fn said(version: Version) -> StoreVersion {
    StoreVersion {
        number: version.number,
        committed_at: rfc3339(version.at.unix_nanos()),
        reason: version.reason,
        by: version.by,
        run_id: version.run_id,
    }
}
