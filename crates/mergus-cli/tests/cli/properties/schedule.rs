//! Any state of the scheduler.

use std::collections::BTreeMap;

use mergus_load::ListedFile;
use mergus_schedule::{
    HeldBy, InProgress, Pending, Retry, ScheduleState, TableDecision, TriggerState,
};
use proptest::collection::{btree_map, btree_set, vec};
use proptest::option;
use proptest::prelude::*;

use super::{lists, texts, times};

fn in_progress() -> impl Strategy<Value = InProgress> {
    let counts = (any::<u32>(), any::<u32>());
    let loads = (any::<bool>(), any::<bool>());
    let run = (option::of(texts()), loads);
    (counts, times(), run, lists(), lists()).prop_map(
        |((pid, retries_left), started_at, (run_id, (loads, loads_failed)), reasons, selection)| {
            InProgress {
                pid,
                started_at,
                run_id,
                reasons,
                selection,
                retries_left,
                loads,
                loads_failed,
            }
        },
    )
}

fn triggers() -> impl Strategy<Value = BTreeMap<String, TriggerState>> {
    let file = (texts(), any::<u64>(), texts()).prop_map(|(path, size, modified)| ListedFile {
        path,
        size,
        modified,
    });
    let trigger = (option::of(times()), option::of(times()), vec(file, 0..3)).prop_map(
        |(last_fired_at, last_checked_at, files)| TriggerState {
            last_fired_at,
            last_checked_at,
            files,
        },
    );
    btree_map(texts(), trigger, 0..3)
}

fn decisions() -> impl Strategy<Value = BTreeMap<String, TableDecision>> {
    let held_by = option::of(proptest::sample::select(HeldBy::ALL.to_vec()));
    let decision = prop_oneof![
        (times(), lists(), option::of(texts())).prop_map(|(at, reasons, run_id)| {
            TableDecision::Ran {
                at,
                reasons,
                run_id,
            }
        }),
        (times(), option::of(times()), held_by).prop_map(|(at, due_at, held_by)| {
            TableDecision::Waiting {
                at,
                due_at,
                held_by,
            }
        }),
    ];
    btree_map(texts(), decision, 0..3)
}

fn pending() -> impl Strategy<Value = Pending> {
    let selections = option::of(btree_set(texts(), 0..3));
    (times(), lists(), selections).prop_map(|(since, reasons, selections)| Pending {
        since,
        reasons,
        selections,
    })
}

fn retry() -> impl Strategy<Value = Retry> {
    (times(), any::<u32>(), lists(), lists()).prop_map(|(at, retries_left, reasons, selection)| {
        Retry {
            at,
            retries_left,
            reasons,
            selection,
        }
    })
}

/// Any state of the scheduler.
pub(super) fn schedule_states() -> impl Strategy<Value = ScheduleState> {
    let plain = (
        (any::<bool>(), any::<bool>()),
        option::of(texts()),
        any::<u32>(),
        option::of(times()),
        option::of(texts()),
        any::<bool>(),
    );
    let runs = (
        option::of(in_progress()),
        option::of(pending()),
        option::of(pending()),
        option::of(retry()),
    );
    (plain, runs, triggers(), decisions()).prop_map(|(plain, runs, triggers, decisions)| {
        let (
            (paused, loads_paused),
            paused_reason,
            failed_runs,
            last_tick,
            last_run_id,
            brake_unrecorded,
        ) = plain;
        let (run_in_progress, pending, pending_loads, retry) = runs;
        ScheduleState {
            paused,
            loads_paused,
            paused_reason,
            failed_runs,
            last_tick,
            run_in_progress,
            triggers,
            pending,
            pending_loads,
            retry,
            last_run_id,
            brake_unrecorded,
            decisions,
        }
    })
}
