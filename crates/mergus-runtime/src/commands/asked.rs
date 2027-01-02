//! What `mergus run`, `mergus backfill` and `mergus plan` ask of the project: the selection, the
//! backfilled range and the most steps at once (MG-REQ-0655.1, MG-REQ-0657).

use mergus_cycle::{Asked, ProjectView};
use mergus_plan::{Backfill, Instant};

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::halt::Halt;
use crate::commands::ports::Ports;
use crate::commands::settings::max_parallel;
use crate::commands::table::{Command, EXCLUDE, FROM, MAX_PARALLEL, MODEL, SELECTION, TO};

/// What `invocation` asks of `view`, for a run that starts now: the models it selects, or the
/// backfilled model and its range (MG-REQ-0657), and `max_parallel`.
///
/// # Errors
///
/// Halts when the selection, a date or a setting is invalid, and when the changed models are
/// not known.
pub(crate) fn asked(
    ports: &Ports<'_>,
    invocation: &Invocation,
    view: &ProjectView,
) -> Result<Asked, Halt> {
    let backfilled = invocation.value(MODEL);
    let backfilled = backfilled.filter(|_| invocation.command == Command::Backfill);
    let words = match backfilled {
        Some(model) => vec![model],
        None => invocation.values(SELECTION),
    };
    let excluded = invocation.value(EXCLUDE);
    let mut asked = Asked::of(&ports.cycle(), view, &words, excluded)?;
    let flag = invocation
        .value(MAX_PARALLEL)
        .map(|value| (MAX_PARALLEL, value));
    asked.request.max_parallel = max_parallel(flag, ports.environment, ports.files)
        .map_err(CommandError::from)?
        .value;
    if let (Some(model), Some(start)) = (backfilled, asked.request.run_start) {
        let range = range(invocation, start)?;
        asked.request.backfill.insert(model.to_owned(), range);
    }
    Ok(asked)
}

/// The range of a backfill: `--from`, and `--to` or the run's start (MG-REQ-0657.1).
fn range(invocation: &Invocation, start: Instant) -> Result<Backfill, CommandError> {
    let from_text = invocation.value(FROM).unwrap_or_default();
    let from = date(FROM, from_text)?;
    let to = match invocation.value(TO) {
        Some(text) => date(TO, text)?,
        None => start,
    };
    if to < from {
        return Err(CommandError::InvertedBackfill {
            from: from_text.to_owned(),
            to: invocation.value(TO).unwrap_or_default().to_owned(),
        });
    }
    Ok(Backfill { from, to })
}

/// The date `YYYY-MM-DD` given to `option`.
fn date(option: &'static str, given: &str) -> Result<Instant, CommandError> {
    let invalid = || CommandError::InvalidDate {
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
