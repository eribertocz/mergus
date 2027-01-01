//! What the end of a scheduled run changes (MG-REQ-0736, MG-REQ-0737): a transient error is
//! retried, a run and its retries count as one run, and repeated failed runs pause the
//! schedule.

use mergus_contracts::{Text, text};

use mergus_catalog::rfc3339;
use mergus_ports::{RETRIES, Random, Timestamp, retry_wait};
use mergus_publish::add;

use super::state::{Retry, ScheduleState};

/// The exit code of a cancelled run, which is not a failure (MG-REQ-0737.1).
const CANCELLED: i32 = 7;

/// Records in `state` the end at `now`, with exit `code`, of the run in progress, and returns
/// the lines of its decisions: the end, then the retry planned (MG-REQ-0748.5). A run that ends with 3 or 4 and has retries left plans its retry
/// after 1, 2 or 4 minutes times a factor from 0.8 to 1.2 drawn from `random`, and counts
/// nothing yet; else 0 sets the count of failed runs to 0, 7 leaves it, and any other end adds
/// one (MG-REQ-0736.4, MG-REQ-0737.1). A run whose loads failed tried them again itself, and says
/// nothing of the models: it plans no retry and counts nothing (MG-REQ-0736.5, MG-REQ-0737.4).
pub(super) fn ended(
    state: &mut ScheduleState,
    code: Option<i32>,
    now: Timestamp,
    random: &dyn Random,
) -> Vec<Text> {
    let run = state.run_in_progress.take();
    if let Some(run_id) = run.as_ref().and_then(|run| run.run_id.clone()) {
        state.last_run_id = Some(run_id);
    }
    let mut lines = vec![match code {
        Some(code) => text!("schedule-ended", code),
        None => text!("schedule-ended-by-signal"),
    }];
    if run
        .as_ref()
        .is_some_and(|run| run.loads || run.loads_failed)
    {
        return lines;
    }
    match (code, run) {
        (Some(3 | 4), Some(run)) if run.retries_left > 0 => {
            let attempt = RETRIES.saturating_sub(run.retries_left);
            let at = add(now, retry_wait(attempt, random));
            lines.push(text!(
                "schedule-retry-planned",
                at = rfc3339(at),
                left = run.retries_left - 1
            ));
            state.retry = Some(Retry {
                at,
                retries_left: run.retries_left - 1,
                reasons: run.reasons,
                selection: run.selection,
            });
        }
        (Some(0), _) => state.failed_runs = 0,
        (Some(CANCELLED), _) => {}
        _ => state.failed_runs = state.failed_runs.saturating_add(1),
    }
    lines
}

/// Pauses the computing of models of `state`, and not the loads (MG-REQ-0737.4), once its consecutive failed runs reach `pause_after`, and
/// marks the brake's incident to record; returns the line of the decision (MG-REQ-0737).
pub(super) fn brake(state: &mut ScheduleState, pause_after: u32) -> Option<Text> {
    if state.paused || pause_after == 0 || state.failed_runs < pause_after {
        return None;
    }
    let reason = text!("schedule-braked", count = state.failed_runs);
    state.paused = true;
    state.paused_reason = Some(reason.to_string());
    state.brake_unrecorded = true;
    Some(text!("schedule-is", reason))
}
