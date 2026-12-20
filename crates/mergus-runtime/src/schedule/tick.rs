//! One tick of the scheduler (MG-REQ-0748.3): in order, the pause, the breaches, the `cron`
//! times since the previous tick, the `source` triggers whose `every` passed, the due gold
//! tables, then the retry planned (MG-REQ-0736.1) or the pending run (MG-REQ-0735.2).

use std::collections::BTreeMap;
use std::time::Duration;

use mergus_catalog::rfc3339;
use mergus_ports::Timestamp;
use mergus_project::{Schedule, TriggerKind};
use serde_json::{Map, Value, json};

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
    /// Whether it is busy because of a live lease of a run it did not start.
    pub leased: bool,
}

/// The retries of a run the scheduler starts (MG-REQ-0736.1).
pub const RETRIES: u32 = 3;

/// What a tick decided.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decision {
    /// The run to start: its reasons and its selection, empty for the whole environment.
    pub start: Option<(Vec<String>, Vec<String>)>,
    /// The `--retries-left` of the run to start (MG-REQ-0736.2).
    pub retries_left: u32,
    /// One line per check that failed.
    pub lines: Vec<String>,
}

/// One reason a run is wanted, and its selection; `None` for the whole environment.
type Reason = (String, Option<String>);

/// A `source` trigger to check at a tick: its name, its source and the listing of its
/// previous firing.
pub type DueCheck = (String, String, Vec<ListedFile>);

/// The `source` triggers of `schedule` whose `every` has passed at `now` by `state`
/// (MG-REQ-0733.4). The caller checks them before the tick, without the state lock, so that
/// `pause` and `resume` never wait for a source (MG-REQ-0750.2).
#[must_use]
pub fn due_checks(state: &ScheduleState, schedule: &Schedule, now: Timestamp) -> Vec<DueCheck> {
    schedule
        .triggers
        .iter()
        .filter_map(|trigger| {
            let TriggerKind::Source { source, every } = &trigger.kind else {
                return None;
            };
            let remembered = state.triggers.get(&trigger.name);
            let checked = remembered.and_then(|remembered| remembered.last_checked_at);
            if checked.is_some_and(|checked| add(checked, *every) > now) {
                return None;
            }
            let files = remembered.map(|remembered| remembered.files.clone());
            Some((
                trigger.name.clone(),
                source.clone(),
                files.unwrap_or_default(),
            ))
        })
        .collect()
}

/// Runs one tick on `state`, with `checks` the result of each `source` trigger checked for it,
/// by trigger name. Due gold tables are evaluated at every tick (MG-REQ-0748.3); while a run
/// is in progress, their reasons join the one pending run (MG-REQ-0735.1).
pub fn tick(
    state: &mut ScheduleState,
    tick: &Tick<'_>,
    checks: &BTreeMap<String, SourceCheck>,
) -> Decision {
    let mut decision = Decision::default();
    let mut reasons = fired(state, tick, checks, &mut decision.lines);
    for (table, _) in tick.fresh.iter().filter(|(_, judged)| judged.due) {
        let reason = format!("`{}` is due: fresh `{}`", table.model, table.fresh_text);
        reasons.push((reason, Some(format!("+{}", table.model))));
    }
    for (reason, selection) in &reasons {
        state.add_pending(tick.now, reason, selection.as_deref());
    }
    if !tick.busy && !state.paused {
        start(state, tick.now, &mut decision);
    }
    decide(state, tick, &decision);
    state.last_tick = Some(tick.now);
    decision
}

/// Fills `decision` with the retry planned once its time is reached, else with the pending
/// run; a retry not yet due holds the pending run (MG-REQ-0748.3).
fn start(state: &mut ScheduleState, now: Timestamp, decision: &mut Decision) {
    match state.retry.take() {
        Some(retry) if retry.at <= now => {
            decision.start = Some((retry.reasons, retry.selection));
            decision.retries_left = retry.retries_left;
        }
        Some(retry) => state.retry = Some(retry),
        None => {
            if let Some(pending) = state.pending.take() {
                let selection = pending
                    .selections
                    .map(|selections| selections.into_iter().collect())
                    .unwrap_or_default();
                decision.start = Some((pending.reasons, selection));
                decision.retries_left = RETRIES;
            }
        }
    }
}

/// What holds a run that waits at `tick`: the pause, a live lease, a run in progress or a
/// retry planned (MG-REQ-0740.1).
fn held_by(state: &ScheduleState, tick: &Tick<'_>) -> Option<&'static str> {
    if state.paused {
        Some("pause")
    } else if tick.leased {
        Some("lease")
    } else if tick.busy {
        Some("run")
    } else {
        state.retry.is_some().then_some("retry")
    }
}

/// Records the decision of `tick` about each gold table with `fresh` (MG-REQ-0749.1): `ran`
/// with the reasons of the run started when it selects the table, else `waiting` with when it
/// becomes due and what holds it.
fn decide(state: &mut ScheduleState, tick: &Tick<'_>, decision: &Decision) {
    let held = held_by(state, tick);
    for (table, judged) in tick.fresh {
        let mut entry = Map::new();
        entry.insert("at".to_owned(), json!(rfc3339(tick.now)));
        let ran = decision.start.as_ref().filter(|(_, selection)| {
            selection.is_empty() || selection.contains(&format!("+{}", table.model))
        });
        if let Some((reasons, _)) = ran {
            entry.insert("decision".to_owned(), json!("ran"));
            entry.insert("reasons".to_owned(), json!(reasons));
        } else {
            entry.insert("decision".to_owned(), json!("waiting"));
            if let Some(due_at) = judged.due_at {
                entry.insert("due_at".to_owned(), json!(rfc3339(due_at)));
            }
            if let Some(held) = held.filter(|_| judged.due) {
                entry.insert("held_by".to_owned(), json!(held));
            }
        }
        state
            .decisions
            .insert(table.model.clone(), Value::Object(entry));
    }
}

/// The reasons of the triggers that fire at `tick`, the `cron` times since the previous tick
/// first, then the `source` triggers whose `every` passed; one line per failed check.
fn fired(
    state: &mut ScheduleState,
    tick: &Tick<'_>,
    checks: &BTreeMap<String, SourceCheck>,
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
                let Some(check) = checks.get(&trigger.name) else {
                    continue;
                };
                remembered.last_checked_at = Some(tick.now);
                match check {
                    SourceCheck::Fired(listing) => {
                        remembered.last_fired_at = Some(tick.now);
                        remembered.files.clone_from(listing);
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
