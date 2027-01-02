//! `mergus schedule status`: what the schedule of an environment will do next and why, as one
//! `mergus_schedule` 1.0.0 document (MG-REQ-0750.1).

use mergus_catalog::{Lease, rfc3339};
use mergus_contracts::generated::mergus_schedule_v1::{
    Lease as LeaseMember, MergusSchedule, Pending, Retry, RunInProgress, Table, Trigger,
    TriggerKind as Kind,
};
use mergus_contracts::{Contract, Text, Told, ValidDocument, validate};
use mergus_ports::Timestamp;
use mergus_project::{Schedule, TriggerKind};
use mergus_publish::{FreshTable, Judged, add};

use super::state::{ScheduleState, TriggerState};

/// Nanoseconds per minute.
const MINUTE: i128 = 60_000_000_000;
/// The most minutes the next time of a `cron` trigger is looked for: one year. A trigger
/// with no time in it, such as a 29 February or a 30 February, has no next time.
const HORIZON_MINUTES: i64 = 366 * 1440;

/// What `schedule status` reads.
pub struct StatusFacts<'a> {
    /// The environment.
    pub environment: &'a str,
    /// Whether a scheduler of the environment holds its lock.
    pub scheduler_running: bool,
    /// The schedule state.
    pub state: &'a ScheduleState,
    /// The live lease of the environment.
    pub lease: Option<&'a Lease>,
    /// The schedule of `project.toml`.
    pub schedule: &'a Schedule,
    /// Each gold table with `fresh`, judged at `now`.
    pub fresh: &'a [(FreshTable, Judged)],
    /// When the status is read.
    pub now: Timestamp,
}

/// The member of `trigger` in the document of `facts`: its next time or next check, and when
/// it last fired.
fn trigger_member(facts: &StatusFacts<'_>, trigger: &mergus_project::Trigger) -> Trigger {
    let remembered = facts.state.triggers.get(&trigger.name);
    let last_fired_at = remembered.and_then(|remembered| remembered.last_fired_at);
    let kind = match &trigger.kind {
        TriggerKind::Cron(_) => Kind::Cron,
        TriggerKind::Source { .. } => Kind::Source,
    };
    let next_at = next_time(trigger, remembered, facts.schedule, facts.now);
    Trigger {
        name: trigger.name.clone(),
        kind,
        next_at: next_at.map(rfc3339),
        last_fired_at: last_fired_at.map(rfc3339),
        load: trigger.load.as_ref().map(|load| shown(load.names())),
    }
}

/// The connections and tables `names`, or `all`.
fn shown(names: Option<&[String]>) -> Vec<String> {
    names.map_or_else(|| vec!["all".to_owned()], <[String]>::to_vec)
}

/// The next time of `trigger` after `now`, by what the state `remembered` of it: the next
/// minute a `cron` fires in the time zone of `schedule`, within a year, or when a `source` trigger is next
/// checked (MG-REQ-0750.1).
pub(super) fn next_time(
    trigger: &mergus_project::Trigger,
    remembered: Option<&TriggerState>,
    schedule: &Schedule,
    now: Timestamp,
) -> Option<Timestamp> {
    match &trigger.kind {
        TriggerKind::Cron(cron) => {
            let first = now.unix_nanos().div_euclid(MINUTE).saturating_add(1);
            let first = i64::try_from(first).unwrap_or(i64::MAX);
            (first..first.saturating_add(HORIZON_MINUTES))
                .find(|minute| cron.fires_at(*minute, &schedule.time_zone))
                .map(|minute| Timestamp::from_unix_nanos(i128::from(minute) * MINUTE))
        }
        TriggerKind::Source { every, .. } => {
            let checked = remembered.and_then(|remembered| remembered.last_checked_at);
            let next = checked.map_or(now, |checked| add(checked, *every));
            Some(next.max(now))
        }
    }
}

/// The tables with a `fresh`, by name, and when each is due.
fn tables(facts: &StatusFacts<'_>) -> Vec<Table> {
    let mut tables: Vec<Table> = facts
        .fresh
        .iter()
        .map(|(table, judged)| Table {
            model: table.model.clone(),
            fresh: table.fresh_text.clone(),
            age_seconds: judged.age.and_then(|age| i64::try_from(age.as_secs()).ok()),
            due_at: judged.due_at.map(rfc3339),
        })
        .collect();
    tables.sort_by(|left, right| left.model.cmp(&right.model));
    tables
}

/// The `mergus_schedule` document of `facts`.
///
/// # Errors
///
/// Fails with what is wrong when the document does not match its contract.
pub fn schedule_status(facts: &StatusFacts<'_>) -> Result<ValidDocument, Text> {
    let state = facts.state;
    let mut triggers: Vec<Trigger> = facts
        .schedule
        .triggers
        .iter()
        .map(|trigger| trigger_member(facts, trigger))
        .collect();
    triggers.sort_by(|left, right| left.name.cmp(&right.name));
    let document = MergusSchedule {
        contract: MergusSchedule::NAME.to_owned(),
        contract_version: i64::from(MergusSchedule::VERSION),
        environment: facts.environment.to_owned(),
        scheduler_running: facts.scheduler_running,
        paused: state.paused,
        paused_reason: state.paused_reason.clone(),
        failed_runs: i64::from(state.failed_runs),
        lease: facts.lease.map(|lease| LeaseMember {
            run_id: lease.run_id.clone(),
            command: lease.command.clone(),
            host: lease.host.clone(),
            expires_at: rfc3339(lease.expires_at),
        }),
        run_in_progress: state.run_in_progress.as_ref().map(|run| RunInProgress {
            run_id: run.run_id.clone(),
        }),
        pending: state.pending.as_ref().map(|pending| Pending {
            since: rfc3339(pending.since),
            reasons: pending.reasons.clone(),
        }),
        retry: state.retry.as_ref().map(|retry| Retry {
            at: rfc3339(retry.at),
            retries_left: i64::from(retry.retries_left),
        }),
        triggers,
        tables: tables(facts),
        loads_paused: Some(state.loads_paused),
        pending_loads: state.pending_loads.as_ref().map(|pending| {
            let names = pending.selections.as_ref();
            let names: Option<Vec<String>> = names.map(|names| names.iter().cloned().collect());
            shown(names.as_deref())
        }),
    };
    validate(&document).map_err(|error| error.text())
}
