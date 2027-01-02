//! One tick of the scheduler (MG-REQ-0748.3): in order, the pause, the breaches, the `cron`
//! times since the previous tick, the `source` triggers whose `every` passed, the due gold
//! tables, then the retry planned (MG-REQ-0736.1) or the pending run (MG-REQ-0735.2).

use mergus_contracts::{Recorded, Text, text};
use std::collections::BTreeMap;
use std::time::Duration;

use mergus_load::{ListedFile, SourceCheck};
use mergus_ports::{RETRIES, Timestamp};
use mergus_project::{Schedule, Trigger, TriggerKind};
use mergus_publish::{FreshTable, Judged, add};

use super::decision::{ScheduledTable, decide};
use super::state::ScheduleState;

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
    /// The gold tables of the project, which the triggers reach (MG-REQ-0749.1).
    pub gold: &'a [ScheduledTable],
}

/// What a tick decided.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decision {
    /// The run to start: its reasons and its selection, empty for the whole environment.
    pub start: Option<(Vec<String>, Vec<String>)>,
    /// Whether the run to start is a `mergus load` of the connections and tables of its selection,
    /// empty for every one (MG-REQ-0733.8).
    pub loads: bool,
    /// The `--retries-left` of the run to start (MG-REQ-0736.2).
    pub retries_left: u32,
    /// One line per check that failed.
    pub lines: Vec<Text>,
    /// The gold tables the run to start reaches, whose decision is `ran` once it started
    /// (MG-REQ-0749.1).
    pub reached: Vec<String>,
}

/// One reason a run is wanted, and its selection; `None` for the whole environment.
type Reason = (Text, Option<String>);

/// The messages of the reasons and of the pauses that the state holds in English
/// (MG-REQ-1320.2).
const RECORDED: [Recorded; 5] = [
    ("schedule-due", &["model", "fresh"]),
    ("schedule-fired", &["trigger"]),
    ("schedule-found", &["trigger", "source"]),
    ("schedule-braked", &["count"]),
    ("schedule-paused", &[]),
];

/// The text of `reason`, the English of the state of a schedule, as a person reads it.
#[must_use]
pub fn recorded(reason: &str) -> Text {
    Text::recorded(reason, &RECORDED)
}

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
        let reason = text!(
            "schedule-due",
            model = &table.model,
            fresh = &table.fresh_text
        );
        reasons.push((reason, Some(format!("+{}", table.model))));
    }
    for (reason, selection) in &reasons {
        state.add_pending(tick.now, &reason.to_string(), selection.as_deref());
    }
    if !tick.busy && !state.paused {
        start(state, tick.now, &mut decision);
    }
    if !tick.busy && !state.loads_paused && decision.start.is_none() {
        start_loads(state, &mut decision);
    }
    decide(state, tick, &mut decision);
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

/// Fills `decision` with the loads that wait, which no retry of the models holds.
fn start_loads(state: &mut ScheduleState, decision: &mut Decision) {
    if let Some(pending) = state.pending_loads.take() {
        let names = pending.selections.map(|names| names.into_iter().collect());
        decision.start = Some((pending.reasons, names.unwrap_or_default()));
        decision.loads = true;
    }
}

/// Adds what the `trigger` that fired for `reason` loads to the loads that wait: what its `load`
/// says, or, for one of models while only their computing is paused, every table, or those of the
/// `source` that has news (MG-REQ-0756.4). Whether the models of `trigger` are to run.
fn loads(
    state: &mut ScheduleState,
    trigger: &Trigger,
    (now, reason): (Timestamp, &Text),
    source: Option<&String>,
) -> bool {
    let reason = reason.to_string();
    if let Some(load) = &trigger.load {
        state.add_loads(now, &reason, load.names());
        return false;
    }
    if state.paused && !state.loads_paused {
        state.add_loads(now, &reason, source.map(std::slice::from_ref));
    }
    true
}

/// The reasons of the triggers that fire at `tick`, the `cron` times since the previous tick
/// first, then the `source` triggers whose `every` passed; one line per failed check.
fn fired(
    state: &mut ScheduleState,
    tick: &Tick<'_>,
    checks: &BTreeMap<String, SourceCheck>,
    lines: &mut Vec<Text>,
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
                    let reason = text!("schedule-fired", trigger = &trigger.name);
                    if loads(state, trigger, (tick.now, &reason), None) {
                        reasons.push((reason, None));
                    }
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
                        let reason = text!("schedule-found", trigger = &trigger.name, source);
                        if loads(state, trigger, (tick.now, &reason), Some(source)) {
                            reasons.push((reason, Some(format!("source:{source}+"))));
                        }
                    }
                    SourceCheck::Quiet => {}
                    SourceCheck::Failed(message) => lines.push(text!(
                        "schedule-check-failed",
                        trigger = &trigger.name,
                        source,
                        message,
                        every = shown(*every)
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
