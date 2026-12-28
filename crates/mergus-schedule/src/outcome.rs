//! What the end of a scheduled run changes (MG-REQ-0736, MG-REQ-0737): a transient error is
//! retried, a run and its retries count as one run, and repeated failed runs pause the
//! schedule.

use mergus_contracts::{Text, text};
use std::time::Duration;

use mergus_catalog::rfc3339;
use mergus_ports::{Random, Timestamp};
use mergus_publish::add;

use super::state::{Retry, ScheduleState};

/// The wait before the first retry; each next one waits twice as long (MG-REQ-0736.1).
const FIRST_WAIT: Duration = Duration::from_secs(60);
/// The exit code of a cancelled run, which is not a failure (MG-REQ-0737.1).
const CANCELLED: i32 = 7;

/// Records in `state` the end at `now`, with exit `code`, of the run in progress, and returns
/// the lines of its decisions: the end, then the retry planned (MG-REQ-0748.5). A run that ends with 3 or 4 and has retries left plans its retry
/// after 1, 2 or 4 minutes times a factor from 0.8 to 1.2 drawn from `random`, and counts
/// nothing yet; else 0 sets the count of failed runs to 0, 7 leaves it, and any other end adds
/// one (MG-REQ-0736.4, MG-REQ-0737.1).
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
    match (code, run) {
        (Some(3 | 4), Some(run)) if run.retries_left > 0 => {
            let attempt = super::tick::RETRIES.saturating_sub(run.retries_left).min(2);
            let at = add(now, wait(attempt, random));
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

/// The wait before the retry after attempt `attempt`, counted from 0: `2^attempt` minutes
/// times a factor from 0.8 to 1.2 (MG-REQ-0736.1).
fn wait(attempt: u32, random: &dyn Random) -> Duration {
    let per_mille = 800 + u32::try_from(random.next_u64() % 401).unwrap_or_default();
    (FIRST_WAIT * (1 << attempt)) * per_mille / 1000
}

/// Pauses the schedule of `state` once its consecutive failed runs reach `pause_after`, and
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
