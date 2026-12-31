//! The last decision of the scheduler about one gold table (MG-REQ-0749.1), which `why`
//! shows (MG-REQ-0740.1), and the gold tables a run or a trigger reaches.

use std::collections::{BTreeMap, BTreeSet};

use mergus_ports::Timestamp;
use mergus_project::{Schedule, Trigger, TriggerKind};
use mergus_publish::Judged;

use super::state::ScheduleState;
use super::status::next_time;
use super::tick::{Decision, Tick};

/// What holds a table that waits (MG-REQ-0740.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldBy {
    /// The schedule is paused.
    Pause,
    /// A live lease of a run the scheduler did not start.
    Lease,
    /// A run in progress.
    Run,
    /// A retry planned.
    Retry,
}

impl HeldBy {
    /// Every value, in the order of the contract.
    pub const ALL: [Self; 4] = [Self::Pause, Self::Lease, Self::Run, Self::Retry];

    /// Its name, as `held_by` writes it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Lease => "lease",
            Self::Run => "run",
            Self::Retry => "retry",
        }
    }

    /// The value named `name`, or `None`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|held| held.name() == name)
    }
}

/// The last decision of the scheduler about one gold table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableDecision {
    /// A run that reaches the table was started.
    Ran {
        /// When.
        at: Timestamp,
        /// Its reasons.
        reasons: Vec<String>,
        /// Its `run_id`, once its `run_started` was seen.
        run_id: Option<String>,
    },
    /// The table waits.
    Waiting {
        /// When this was decided.
        at: Timestamp,
        /// When it becomes due, or the next time of its triggers.
        due_at: Option<Timestamp>,
        /// What holds it, when it is wanted now.
        held_by: Option<HeldBy>,
    },
}

impl TableDecision {
    /// When it was decided.
    #[must_use]
    pub const fn at(&self) -> Timestamp {
        match self {
            Self::Ran { at, .. } | Self::Waiting { at, .. } => *at,
        }
    }

    /// Whether `other` decides the same as `self`, whatever their times of decision.
    #[must_use]
    pub fn same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Waiting {
                    due_at, held_by, ..
                },
                Self::Waiting {
                    due_at: other_due,
                    held_by: other_held,
                    ..
                },
            ) => due_at == other_due && held_by == other_held,
            _ => self == other,
        }
    }
}

/// A gold table of the project, by its model, with the sources its lineage reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScheduledTable {
    /// Its model.
    pub model: String,
    /// The sources of the raw tables it reads through its lineage.
    pub sources: BTreeSet<String>,
}

impl ScheduledTable {
    /// Whether the run of `selection`, empty for the whole environment, reaches the table:
    /// the whole environment, `+<model>` of its model, or `source:<source>+` of a source it
    /// reads (MG-REQ-0733, MG-REQ-0731.2).
    #[must_use]
    pub fn reached_by(&self, selection: &[String]) -> bool {
        selection.is_empty()
            || selection.iter().any(|selector| {
                selector.strip_prefix('+') == Some(self.model.as_str())
                    || selector
                        .strip_prefix("source:")
                        .and_then(|rest| rest.strip_suffix('+'))
                        .is_some_and(|source| self.sources.contains(source))
            })
    }
}

/// What holds a run that waits at `tick`: the pause, a live lease, a run in progress or a
/// retry planned (MG-REQ-0740.1).
fn held_by(state: &ScheduleState, tick: &Tick<'_>) -> Option<HeldBy> {
    if state.paused {
        Some(HeldBy::Pause)
    } else if tick.leased {
        Some(HeldBy::Lease)
    } else if tick.busy {
        Some(HeldBy::Run)
    } else {
        state.retry.as_ref().map(|_| HeldBy::Retry)
    }
}

/// The gold tables a tick decides about, each with its freshness when it has `fresh`: those
/// with `fresh`, and those a trigger reaches (MG-REQ-0749.1).
fn tables<'t>(tick: &'t Tick<'_>) -> Vec<(ScheduledTable, Option<&'t Judged>)> {
    let mut found: BTreeMap<String, (ScheduledTable, Option<&Judged>)> = BTreeMap::new();
    for (table, judged) in tick.fresh {
        let gold = tick
            .gold
            .iter()
            .find(|gold| gold.model == table.model)
            .cloned()
            .unwrap_or_else(|| ScheduledTable {
                model: table.model.clone(),
                sources: table.raw.iter().map(|(source, _)| source.clone()).collect(),
            });
        found.insert(table.model.clone(), (gold, Some(judged)));
    }
    for gold in tick.gold {
        if !triggers_of(tick.schedule, gold).is_empty() && !found.contains_key(&gold.model) {
            found.insert(gold.model.clone(), (gold.clone(), None));
        }
    }
    found.into_values().collect()
}

/// The triggers of `schedule` that reach `gold`: every `cron`, and each `source` trigger of a
/// source it reads.
fn triggers_of<'s>(schedule: &'s Schedule, gold: &ScheduledTable) -> Vec<&'s Trigger> {
    schedule
        .triggers
        .iter()
        .filter(|trigger| trigger.load.is_none())
        .filter(|trigger| match &trigger.kind {
            TriggerKind::Cron(_) => true,
            TriggerKind::Source { source, .. } => gold.sources.contains(source),
        })
        .collect()
}

/// Whether the selections of the run pending or retried in `state` reach `gold`.
fn wanted_later(state: &ScheduleState, gold: &ScheduledTable) -> bool {
    let pending = state.pending.as_ref().is_some_and(|pending| {
        pending.selections.as_ref().is_none_or(|selections| {
            gold.reached_by(&selections.iter().cloned().collect::<Vec<_>>())
        })
    });
    let retried = state
        .retry
        .as_ref()
        .is_some_and(|retry| gold.reached_by(&retry.selection));
    pending || retried
}

/// Records what `tick`, which decided `decision`, decides about each gold table: a table the
/// run to start reaches goes to `decision.reached`, and is recorded `ran` once the run
/// started; a table that is due, or that a run pending or retried reaches, is `waiting` with
/// what holds it; another keeps its last decision, or is `waiting` until it becomes due or
/// the next time of its triggers. A decision is rewritten only when it changes.
pub(super) fn decide(state: &mut ScheduleState, tick: &Tick<'_>, decision: &mut Decision) {
    let held = held_by(state, tick);
    for (gold, judged) in tables(tick) {
        if let Some((_, selection)) = decision.start.as_ref().filter(|_| !decision.loads)
            && gold.reached_by(selection)
        {
            decision.reached.push(gold.model.clone());
            continue;
        }
        let wanted = judged.is_some_and(|judged| judged.due) || wanted_later(state, &gold);
        let next = triggers_of(tick.schedule, &gold)
            .into_iter()
            .filter_map(|trigger| {
                let remembered = state.triggers.get(&trigger.name);
                next_time(trigger, remembered, tick.schedule, tick.now)
            })
            .min();
        let due_at = judged.and_then(|judged| judged.due_at).or(next);
        let new = TableDecision::Waiting {
            at: tick.now,
            due_at,
            held_by: held.filter(|_| wanted),
        };
        match state.decisions.get(&gold.model) {
            Some(TableDecision::Ran { .. }) if !wanted => {}
            Some(existing) if existing.same_as(&new) => {}
            _ => {
                state.decisions.insert(gold.model, new);
            }
        }
    }
}

/// Records in `state` that the run started at `now` with `reasons` ran each table of
/// `reached` (MG-REQ-0749.1).
pub(super) fn ran(
    state: &mut ScheduleState,
    reached: &[String],
    now: Timestamp,
    reasons: &[String],
) {
    for model in reached {
        let ran = TableDecision::Ran {
            at: now,
            reasons: reasons.to_vec(),
            run_id: None,
        };
        state.decisions.insert(model.clone(), ran);
    }
}
