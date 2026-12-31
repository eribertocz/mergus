//! The loads of a run, before any model is planned (MG-REQ-0754): each table alone, so that one
//! that fails changes nothing of the others, and is tried again when its error can pass
//! (MG-REQ-0753.3).

use std::time::Duration;

use mergus_load::Extraction;
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Clock, MonotonicTime, RETRIES, Random, retry_wait};

use super::RunError;
use super::execute::halted;
use super::limits::Meter;

/// The code of a load that did not begin because its connection failed too often
/// (MG-REQ-0428): trying it again inside the run gives the same.
const BRAKED: &str = "MG-0406";

/// How long a run waits, at most, before it looks at its token again.
const WAIT: Duration = Duration::from_millis(200);

/// How a load that failed is tried again.
#[derive(Clone, Copy)]
pub struct Retries<'a> {
    /// The clock that its waits are measured on.
    pub clock: &'a dyn Clock,
    /// What spreads its waits (MG-REQ-0736.1).
    pub random: &'a dyn Random,
    /// Whether an error of a code can pass by itself.
    pub transient: &'a dyn Fn(&str) -> bool,
}

/// How the loads of a run ended.
#[derive(Debug, Default)]
pub struct Extracted {
    /// Whether the token of the run stopped them.
    pub cancelled: bool,
    /// Why each table that did not load did not, in the order of the loads.
    pub failed: Vec<StepFailure>,
}

/// A table to load again.
struct Again {
    index: usize,
    attempt: u32,
    due: MonotonicTime,
}

/// Runs each of `extractions`, in order. One that failed because of an error that can pass runs
/// again after the waits of `retries`, at most [`RETRIES`] times, while the others go on.
/// `cancel` is the token of the run, and `engines` the one the extractions see.
///
/// # Errors
///
/// Fails when a limit stopped the run.
pub(crate) fn extract(
    extractions: &mut [Extraction<'_>],
    (cancel, engines): (&CancelToken, &CancelToken),
    meter: &Meter<'_>,
    retries: Retries<'_>,
) -> Result<Extracted, RunError> {
    let cancelled = Extracted {
        cancelled: true,
        failed: Vec::new(),
    };
    let mut first = 0..extractions.len();
    let mut waiting: Vec<Again> = Vec::new();
    let mut failed: Vec<(usize, StepFailure)> = Vec::new();
    loop {
        if halted((cancel, engines), meter)? {
            return Ok(cancelled);
        }
        let now = retries.clock.monotonic();
        let due = waiting.iter().position(|again| again.due <= now);
        let (index, attempt) = match due {
            Some(due) => {
                let again = waiting.remove(due);
                (again.index, again.attempt)
            }
            None => match first.next() {
                Some(index) => (index, 0),
                None if waiting.is_empty() => break,
                None => {
                    wait(&waiting, now, retries.clock);
                    continue;
                }
            },
        };
        let Some(extraction) = extractions.get_mut(index) else {
            continue;
        };
        let Err(failure) = extraction.run(engines) else {
            continue;
        };
        // A load stopped by the token ends the run cancelled (MG-REQ-0708), or stopped at its
        // wall time (MG-REQ-0718).
        if halted((cancel, engines), meter)? {
            return Ok(cancelled);
        }
        let code = failure.code.filter(|code| *code != BRAKED);
        if attempt < RETRIES && code.is_some_and(retries.transient) {
            let now = retries.clock.monotonic().elapsed();
            let due = now + retry_wait(attempt, retries.random);
            waiting.push(Again {
                index,
                attempt: attempt + 1,
                due: MonotonicTime::from_elapsed(due),
            });
        } else {
            failed.push((index, failure));
        }
    }
    failed.sort_by_key(|(index, _)| *index);
    Ok(Extracted {
        cancelled: false,
        failed: failed.into_iter().map(|(_, failure)| failure).collect(),
    })
}

/// Waits for the first of `waiting`, a step of [`WAIT`] at most.
fn wait(waiting: &[Again], now: MonotonicTime, clock: &dyn Clock) {
    let next = waiting.iter().map(|again| again.due).min();
    let left = next.map_or(Duration::ZERO, |due| {
        due.elapsed().saturating_sub(now.elapsed())
    });
    clock.sleep(left.min(WAIT));
}
