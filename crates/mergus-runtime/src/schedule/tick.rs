//! One tick of the scheduler (MG-REQ-0748.3): in order, the pause, the breaches, the `cron`
//! times since the previous tick, the `source` triggers whose `every` passed, the due gold
//! tables, then the pending run (MG-REQ-0735.2).

use std::collections::BTreeSet;
use std::time::Duration;

use mergus_ports::Timestamp;
use mergus_project::{Schedule, TriggerKind};

use super::state::ScheduleState;
use super::{ListedFile, SourceCheck};
use crate::{FreshTable, Judged, add};

/// Nanoseconds per minute.
const MINUTE: i128 = 60_000_000_000;

/// What one tick sees besides the state.
pub struct Tick<'a> {
    /// The time of the tick.
    pub now: Timestamp,
    /// The schedule of `project.toml`.
    pub schedule: &'a Schedule,
    /// Each gold table with `fresh`, judged now.
    pub fresh: &'a [(FreshTable, Judged)],
    /// Whether a run of the environment is in progress or its lease is live
    /// (MG-REQ-0735.1).
    pub busy: bool,
}

/// What a tick decided.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decision {
    /// The run to start: its reasons and its selection, empty for the whole environment.
    pub start: Option<(Vec<String>, Vec<String>)>,
    /// One line per check that failed.
    pub lines: Vec<String>,
}

/// One reason a run is wanted, and its selection; `None` for the whole environment.
type Reason = (String, Option<String>);

/// Runs one tick on `state`. `check` checks a `source` trigger; `became_due` holds the models
/// already reported due, so that a table that stays due is reported once, when it becomes
/// due (MG-REQ-0735.1).
pub fn tick(
    state: &mut ScheduleState,
    tick: &Tick<'_>,
    check: &mut dyn FnMut(&str, &[ListedFile]) -> SourceCheck,
    became_due: &mut BTreeSet<String>,
) -> Decision {
    let mut decision = Decision::default();
    let mut reasons = fired(state, tick, check, &mut decision.lines);
    for (table, judged) in tick.fresh {
        if !judged.due {
            became_due.remove(&table.model);
            continue;
        }
        if became_due.insert(table.model.clone()) {
            let reason = format!("`{}` is due: fresh `{}`", table.model, table.fresh_text);
            reasons.push((reason, Some(format!("+{}", table.model))));
        }
    }
    if tick.busy || state.paused {
        for (reason, selection) in &reasons {
            state.add_pending(tick.now, reason, selection.as_deref());
        }
    } else {
        for (reason, selection) in &reasons {
            state.add_pending(tick.now, reason, selection.as_deref());
        }
        if let Some(pending) = state.pending.take() {
            let selection = pending
                .selections
                .map(|selections| selections.into_iter().collect())
                .unwrap_or_default();
            decision.start = Some((pending.reasons, selection));
        }
    }
    state.last_tick = Some(tick.now);
    decision
}

/// The reasons of the triggers that fire at `tick`, the `cron` times since the previous tick
/// first, then the `source` triggers whose `every` passed; one line per failed check.
fn fired(
    state: &mut ScheduleState,
    tick: &Tick<'_>,
    check: &mut dyn FnMut(&str, &[ListedFile]) -> SourceCheck,
    lines: &mut Vec<String>,
) -> Vec<Reason> {
    let mut reasons: Vec<Reason> = Vec::new();
    let previous = state.last_tick;
    for trigger in &tick.schedule.triggers {
        let remembered = state.triggers.entry(trigger.name.clone()).or_default();
        match &trigger.kind {
            TriggerKind::Cron(cron) => {
                let fired = minutes(previous, tick.now)
                    .any(|minute| cron.fires_at(minute, &tick.schedule.time_zone));
                if fired {
                    remembered.last_fired_at = Some(tick.now);
                    let reason = format!("trigger `{}` fired at its time", trigger.name);
                    reasons.push((reason, None));
                }
            }
            TriggerKind::Source { source, every } => {
                let checked = remembered.last_checked_at;
                if checked.is_some_and(|checked| add(checked, *every) > tick.now) {
                    continue;
                }
                remembered.last_checked_at = Some(tick.now);
                match check(source, &remembered.files) {
                    SourceCheck::Fired(listing) => {
                        remembered.last_fired_at = Some(tick.now);
                        remembered.files = listing;
                        let reason = format!(
                            "trigger `{}` found new data in source `{source}`",
                            trigger.name
                        );
                        reasons.push((reason, Some(format!("source:{source}+"))));
                    }
                    SourceCheck::Quiet => {}
                    SourceCheck::Failed(message) => lines.push(format!(
                        "trigger `{}`: the check of source `{source}` failed: {message}; it is \
                         tried again in {}",
                        trigger.name,
                        shown(*every)
                    )),
                }
            }
        }
    }
    reasons
}

/// Every minute after the one of `previous` up to the one of `now`, in minutes since the
/// epoch; the minute of `now` alone without `previous`, and none when the clock went back.
fn minutes(previous: Option<Timestamp>, now: Timestamp) -> impl Iterator<Item = i64> {
    let to = now.unix_nanos().div_euclid(MINUTE);
    let from = previous.map_or(to, |previous| {
        previous.unix_nanos().div_euclid(MINUTE).saturating_add(1)
    });
    let from = i64::try_from(from).unwrap_or(i64::MAX);
    let to = i64::try_from(to).unwrap_or(i64::MIN);
    from..=to
}

/// A duration as `<n>s`, `<n>m` or `<n>h`.
fn shown(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds.is_multiple_of(3600) {
        format!("{}h", seconds / 3600)
    } else if seconds.is_multiple_of(60) {
        format!("{}m", seconds / 60)
    } else {
        format!("{seconds}s")
    }
}
