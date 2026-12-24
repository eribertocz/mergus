//! The plan request of `mergus run` and `mergus backfill`: the selection, the backfilled
//! range and the run's start (MG-REQ-0655.1, MG-REQ-0657).

use std::collections::BTreeSet;

use mergus_plan::{Backfill, Instant, PlanRequest};
use mergus_runtime::ReadProject;

use super::found::selected;
use super::upstream;
use crate::args::Invocation;
use crate::commands::{Command, EXCLUDE, FROM, MAX_PARALLEL, MODEL, SELECTION, TO};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::models::Project;
use crate::run::Ports;
use crate::settings::max_parallel;
use crate::time::run_start;

/// The models `invocation` names of `project`, read as `read`, and its plan request: these and
/// the unpublished models they need (MG-REQ-0717.2), or the backfilled model and its range
/// (MG-REQ-0657), `max_parallel`, and the run's start, read once (MG-REQ-0655.1). Or the
/// diagnostics of why the changed models are not known.
pub(super) fn request(
    ports: &Ports<'_>,
    invocation: &Invocation,
    project: &Project,
    read: &ReadProject,
) -> Result<Result<upstream::Requested, Vec<Diagnostic>>, CliError> {
    let backfill = invocation.command == Command::Backfill;
    let words = match invocation.value(MODEL) {
        Some(model) if backfill => vec![model],
        _ => invocation.values(SELECTION),
    };
    let excluded = invocation.value(EXCLUDE);
    let selected = match selected(ports, project, &read.configuration, (&words, excluded))? {
        Ok(selected) => selected,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let asked: BTreeSet<String> = selected.into_keys().collect();
    let names = upstream::with_unpublished(project, &asked);
    let flag = invocation
        .value(MAX_PARALLEL)
        .map(|value| (MAX_PARALLEL, value));
    let setting = max_parallel(flag, ports.environment, ports.files)?;
    let mut request = PlanRequest::new(env!("CARGO_PKG_VERSION"), ports.env, names);
    request.max_parallel = setting.value;
    let start = run_start(ports.clock)?;
    request.run_start = Some(start);
    if let (true, Some(model)) = (backfill, invocation.value(MODEL)) {
        request
            .backfill
            .insert(model.to_owned(), range(invocation, start)?);
    }
    Ok(Ok((asked, request)))
}

/// The range of a backfill: `--from`, and `--to` or the run's start (MG-REQ-0657.1).
fn range(invocation: &Invocation, start: Instant) -> Result<Backfill, CliError> {
    let from_text = invocation.value(FROM).unwrap_or_default();
    let from = date(FROM, from_text)?;
    let to = match invocation.value(TO) {
        Some(text) => date(TO, text)?,
        None => start,
    };
    if to < from {
        return Err(CliError::InvertedBackfill {
            from: from_text.to_owned(),
            to: invocation.value(TO).unwrap_or_default().to_owned(),
        });
    }
    Ok(Backfill { from, to })
}

/// The date `YYYY-MM-DD` given to `option`.
fn date(option: &'static str, given: &str) -> Result<Instant, CliError> {
    let invalid = || CliError::InvalidDate {
        option,
        given: given.to_owned(),
    };
    let mut parts = given.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(invalid());
    };
    let digits = |text: &str, width: usize| {
        (text.len() == width && text.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| text.parse::<u32>().ok())
            .flatten()
    };
    let (Some(year), Some(month), Some(day)) = (digits(year, 4), digits(month, 2), digits(day, 2))
    else {
        return Err(invalid());
    };
    let year = i32::try_from(year).map_err(|_| invalid())?;
    Instant::from_date(year, month, day).ok_or_else(invalid)
}
