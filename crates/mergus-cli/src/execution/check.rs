//! Stages 1 to 4 alone, executing and keeping nothing: what `mergus dev` runs after each save
//! (MG-REQ-1308).

use std::collections::{BTreeMap, BTreeSet};

use mergus_cycle::plan_project;
use mergus_plan::PlanError;
use mergus_project::{ReadModel, ReadProject};

use super::reuse::Reuse;
use super::{Stage1, gates, stage1, stages};
use crate::args::Invocation;
use crate::arrow_types::uncarried_columns;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::pii;
use crate::planning::refresh_diagnostics;
use crate::run::Ports;

/// Runs stages 1 to 4 on the whole project, as a run `run_id` of its environment does, and
/// returns the name of each model by its file, or every diagnostic of the stage that stops
/// it. No lock is taken, no source read and nothing published.
///
/// # Errors
///
/// Fails when the project cannot be read, or no DuckDB or Python is available.
pub(crate) fn check(
    ports: &Ports<'_>,
    invocation: &Invocation,
    run_id: &str,
) -> Result<Result<BTreeMap<String, String>, Vec<Diagnostic>>, CliError> {
    let Stage1 {
        project,
        read,
        mut request,
        every,
        prod,
        ..
    } = match stage1(ports, invocation, run_id)? {
        Ok(stage1) => stage1,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    // As in a run, why the tokens of the last loads cannot be read is said once the gates
    // passed.
    let unread = match stages::tokens(ports, &read)? {
        Ok(last) => {
            request.versions = last;
            None
        }
        Err(diagnostic) => {
            request.versions = stages::unknown(&read);
            Some(diagnostic)
        }
    };
    let plan = match plan_project(&read, &request, &BTreeSet::new()) {
        Ok(plan) => plan,
        Err(PlanError::Refresh(errors)) => {
            return Ok(Err(refresh_diagnostics(&project, &errors)));
        }
        Err(error) => return Err(CliError::Internal(error.to_string())),
    };
    let reuse = prod.as_ref().map(|prod| Reuse::new(prod, &read, &every));
    let shared = reuse.and_then(|reuse| reuse.shared_write(ports.env, &plan));
    if let Some(diagnostic) = shared {
        return Ok(Err(vec![diagnostic]));
    }
    let found = stage4(ports, &read)?;
    if !found.is_empty() {
        return Ok(Err(found));
    }
    let named = |model: &ReadModel| (model.options.path.clone(), model.options.name.clone());
    let models = read.models.iter().map(named).collect();
    Ok(unread.map_or(Ok(models), |diagnostic| Err(vec![diagnostic])))
}

/// The diagnostics of the gates of stage 4 that block `read`, else those of the columns whose
/// type no run carries (MG-REQ-0604.3).
fn stage4(ports: &Ports<'_>, read: &ReadProject) -> Result<Vec<Diagnostic>, CliError> {
    let pii = match pii::of_read(ports.sql_parser, read)? {
        Ok(pii) => pii,
        Err(diagnostics) => return Ok(diagnostics),
    };
    let cleared = gates::stage4(read, &pii)?.clear();
    Ok(match cleared {
        Ok(_) => uncarried_columns(ports, read, true),
        Err(found) => gates::blocked(&found),
    })
}
