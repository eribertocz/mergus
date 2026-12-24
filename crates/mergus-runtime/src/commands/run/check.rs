//! Stages 1 to 4 alone, executing and keeping nothing: what `mergus dev` runs after each save
//! (MG-REQ-1308).

use std::collections::BTreeMap;

use mergus_cycle::check_run;

use super::{Stage1, stage1};
use crate::commands::args::Invocation;
use crate::commands::halt::Halt;
use crate::commands::ports::Ports;

/// Runs stages 1 to 4 on the whole project, as a run `run_id` of its environment does, and
/// returns the name of each model by its file. No lock is taken, no source read and nothing
/// published.
///
/// # Errors
///
/// Halts with every diagnostic of the stage that stops the run, and when the project cannot be
/// read, or no DuckDB or Python is available.
pub(crate) fn check(
    ports: &Ports<'_>,
    invocation: &Invocation,
    run_id: &str,
) -> Result<BTreeMap<String, String>, Halt> {
    let Stage1 { view, asked, .. } = stage1(ports, invocation, run_id)?;
    Ok(check_run(&ports.cycle(), &view, asked.request)?)
}
