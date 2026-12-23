//! The work zone across runs: scratch deleted, finished work reused, cancellation cleaned.

use std::sync::atomic::AtomicBool;

use mergus_contracts::generated::mergus_plan_v1::{StepAction, StepReason};
use mergus_plan::Plan;
use mergus_ports::real::RealDatabase;
use mergus_ports::{FileSystem, Timestamp};
use mergus_runtime::{
    CANCELLED_EXIT_CODE, CancelToken, Executed, ModelWork, Run, StepContext, StepFailure,
};
use mergus_sim::SimFileSystem;

use crate::run_cycle::fixture::{
    COUNT, CrashAfter, Log, at, cleared, database, end, fingerprint, models, orders, plan, plan_of,
    read, root, tree,
};

const CANDIDATES: &str = ".mergus/work/candidates";

/// A work that fails with `MG-0101`.
#[cfg(test)]
struct Failing;

#[cfg(test)]
impl ModelWork for Failing {
    fn run(&self, _context: &StepContext<'_>) -> Result<(), StepFailure> {
        Err(StepFailure {
            name: "orders_big".to_owned(),
            code: Some("MG-0101"),
            message: "no".to_owned(),
        })
    }
}

#[test]
fn mg_req_0503_work_zone_cleaned() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    files
        .create_dir_all(&at(".mergus/work/runs/crashed/steps"))
        .unwrap();
    files
        .write(&at(".mergus/work/runs/crashed/steps/spill"), b"x")
        .unwrap();
    files.write(&at(".mergus/work/runs/stray"), b"x").unwrap();

    let run = Run::begin(&files, root(), "run1", CancelToken::new()).unwrap();
    assert_eq!(
        tree(&files, &at(".mergus/work/runs")),
        [".mergus/work/runs/run1", ".mergus/work/runs/run1.lock"]
    );
    let planned = plan(&project, run.available(), 4);
    let mut work = models(&files, &database, &project, &Log::default(), None);
    run.execute(&run.adopt(&planned).unwrap(), &cleared(), &mut work)
        .unwrap();
    assert!(!tree(&files, run.scratch()).is_empty());
    end(run);
    assert!(tree(&files, &at(".mergus/work/runs")).is_empty());
    assert_eq!(tree(&files, &at(CANDIDATES)).len(), 9);

    // A failed run deletes its scratch directory too.
    let files = orders(COUNT);
    let run = Run::begin(&files, root(), "run2", CancelToken::new()).unwrap();
    let mut work = models(&files, &database, &project, &Log::default(), None);
    work.models
        .insert("orders_big".to_owned(), Box::new(Failing));
    let failed = run
        .execute(&run.adopt(&planned).unwrap(), &cleared(), &mut work)
        .unwrap_err();
    assert_eq!(failed.code(), Some("MG-0101"));
    end(run);
    assert!(tree(&files, &at(".mergus/work/runs")).is_empty());

    // Two runs at once: neither deletes what the other uses.
    crate::run_cycle::live::work_zone_spares_a_live_run();
}

#[test]
fn mg_req_0707_retry_reuses_finished_work() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let run = Run::begin(&files, root(), "run1", CancelToken::new()).unwrap();
    let first = plan(&project, run.available(), 4);
    let mut work = models(&files, &database, &project, &Log::default(), None);
    run.execute(&run.adopt(&first).unwrap(), &cleared(), &mut work)
        .unwrap();
    end(run);
    // An incomplete candidate is deleted at the start of the next run.
    files.create_dir_all(&at(CANDIDATES).join("half")).unwrap();
    files
        .write(&at(CANDIDATES).join("half").join("result.arrow"), b"x")
        .unwrap();

    // The retried run reuses every result: nothing runs.
    let run = Run::begin(&files, root(), "run2", CancelToken::new()).unwrap();
    assert!(!files.exists(&at(CANDIDATES).join("half")).unwrap());
    assert_eq!(run.available().len(), 3);
    let retried = plan(&project, run.available(), 4);
    for step in &retried.document().steps {
        assert_eq!(
            (step.action, step.reason),
            (StepAction::Skip, StepReason::ResultAvailable)
        );
    }
    let log = Log::default();
    let mut work = models(&files, &database, &project, &log, None);
    run.execute(&run.adopt(&retried).unwrap(), &cleared(), &mut work)
        .unwrap();
    end(run);
    assert!(log.events().is_empty());

    changed_model(&files, &database, &first);
    crate::run_cycle::live::resume_spares_a_live_run(&first);
}

#[test]
fn mg_req_0707_truncated_candidate_not_reused() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let run = Run::begin(&files, root(), "run1", CancelToken::new()).unwrap();
    let first = plan(&project, run.available(), 4);
    let mut work = models(&files, &database, &project, &Log::default(), None);
    run.execute(&run.adopt(&first).unwrap(), &cleared(), &mut work)
        .unwrap();
    end(run);
    // The rows of `orders_big` lose their end after `complete.json` was written, as a full
    // disk leaves them; `complete.json` still stands.
    let big = at(CANDIDATES).join(fingerprint(&first, "orders_big"));
    let rows = files.read(&big.join("result.arrow")).unwrap();
    files
        .write(&big.join("result.arrow"), &rows[..rows.len() / 2])
        .unwrap();
    assert!(files.exists(&big.join("complete.json")).unwrap());

    // The retried run does not reuse it: it is deleted and `orders_big` is computed again.
    let run = Run::begin(&files, root(), "run2", CancelToken::new()).unwrap();
    assert!(!files.exists(&big).unwrap());
    assert_eq!(run.available().len(), 2);
    let retried = plan(&project, run.available(), 4);
    let log = Log::default();
    let mut work = models(&files, &database, &project, &log, None);
    run.execute(&run.adopt(&retried).unwrap(), &cleared(), &mut work)
        .unwrap();
    end(run);
    assert_eq!(log.events(), ["start orders_big", "end orders_big"]);
    assert_eq!(files.read(&big.join("result.arrow")).unwrap(), rows);
}

/// A changed model is computed alone, from the candidate of its input; the candidate of its
/// old fingerprint, which no step names, stays until a newer one of the model is complete
/// (MG-REQ-0707.2).
#[cfg(test)]
fn changed_model(files: &SimFileSystem, database: &RealDatabase, first: &Plan) {
    let files_changed = orders("SELECT count(*) AS n FROM stg_orders WHERE id > 0");
    for path in tree(files, &at(CANDIDATES)) {
        let path = at(&path);
        if files.list_dir(&path).is_ok() {
            files_changed.create_dir_all(&path).unwrap();
        } else {
            files_changed
                .write(&path, &files.read(&path).unwrap())
                .unwrap();
        }
    }
    let changed = read(&files_changed);
    let run = Run::begin(&files_changed, root(), "run3", CancelToken::new()).unwrap();
    let third = plan(&changed, run.available(), 4);
    let adopted = run.adopt(&third).unwrap();
    let old = at(CANDIDATES).join(fingerprint(first, "orders_count"));
    assert!(files_changed.exists(&old).unwrap());
    let log = Log::default();
    let mut work = models(&files_changed, database, &changed, &log, None);
    let executed = run.execute(&adopted, &cleared(), &mut work).unwrap();
    end(run);
    assert_eq!(log.events(), ["start orders_count", "end orders_count"]);
    let Executed::Finished { rows } = executed else {
        panic!("not finished");
    };
    assert_eq!(rows.get("orders_count"), Some(&1));

    let new = at(CANDIDATES).join(fingerprint(&third, "orders_count"));
    let later = Timestamp::from_unix_nanos(1);
    files_changed.set_modified(&new.join("complete.json"), later);
    let run = Run::begin(&files_changed, root(), "run4", CancelToken::new()).unwrap();
    run.adopt(&third).unwrap();
    end(run);
    assert!(!files_changed.exists(&old).unwrap());
    assert!(files_changed.exists(&new).unwrap());
}

/// MG-REQ-0707.2: a run of some models keeps the last result of the others of the project, and
/// deletes those of a model the project no longer has and those that name no model.
#[test]
fn mg_req_0707_a_run_of_some_models_keeps_the_results_of_the_others() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let run = Run::begin(&files, root(), "run1", CancelToken::new()).unwrap();
    let first = plan(&project, run.available(), 4);
    let mut work = models(&files, &database, &project, &Log::default(), None);
    run.execute(&run.adopt(&first).unwrap(), &cleared(), &mut work)
        .unwrap();
    end(run);
    // A result of an earlier version of Mergus names no model.
    let unnamed = at(CANDIDATES).join(fingerprint(&first, "orders_big"));
    let complete = unnamed.join("complete.json");
    let mut document: serde_json::Value =
        serde_json::from_slice(&files.read(&complete).unwrap()).unwrap();
    assert_eq!(document["model"], "orders_big");
    document.as_object_mut().unwrap().remove("model");
    files
        .write(&complete, document.to_string().as_bytes())
        .unwrap();

    let kept = |model: &str| {
        let path = at(CANDIDATES).join(fingerprint(&first, model));
        files.exists(&path).unwrap()
    };
    let named = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let results = Run::results(&files, root()).unwrap();
    assert_eq!(results.len(), 3);
    // Asking for the results deletes nothing.
    files.create_dir_all(&at(CANDIDATES).join("half")).unwrap();
    assert_eq!(Run::results(&files, root()).unwrap(), results);
    assert!(files.exists(&at(CANDIDATES).join("half")).unwrap());

    let only = |run: &Run<'_>| plan_of(&project, run.available(), 4, named(&["stg_orders"]));
    let run = Run::begin(&files, root(), "run2", CancelToken::new())
        .unwrap()
        .with_models(named(&["stg_orders", "orders_count", "orders_big"]));
    run.adopt(&only(&run)).unwrap();
    end(run);
    assert!(kept("stg_orders") && kept("orders_count") && !kept("orders_big"));

    let run = Run::begin(&files, root(), "run3", CancelToken::new())
        .unwrap()
        .with_models(named(&["orders_big"]));
    run.adopt(&only(&run)).unwrap();
    end(run);
    // What the plan names stays, whatever the models.
    assert!(kept("stg_orders") && !kept("orders_count"));
}

/// Runs the fixture with one step at a time, crashing right after the first rename of a
/// file named `file`, or the first move of a candidate into a folder named `file`, then runs
/// it again. Returns the results available to the second run
/// and the models it started.
#[cfg(test)]
fn crash_then_retry(file: &'static str) -> (Vec<String>, Vec<String>) {
    let files = orders(COUNT);
    let crashing = CrashAfter {
        inner: &files,
        file,
        armed: AtomicBool::new(true),
    };
    let database = database();
    let project = read(&files);
    let run = Run::begin(&crashing, root(), "run1", CancelToken::new()).unwrap();
    let planned = plan(&project, run.available(), 1);
    let adopted = run.adopt(&planned).unwrap();
    let mut work = models(&files, &database, &project, &Log::default(), None);
    let crashed = run.execute(&adopted, &cleared(), &mut work);
    assert_eq!(crashed.unwrap_err().code(), Some("MG-0704"));
    end(run);

    let run = Run::begin(&files, root(), "run2", CancelToken::new()).unwrap();
    let available = run
        .available()
        .iter()
        .map(|available| {
            let stg = fingerprint(&planned, "stg_orders");
            if *available == stg {
                "stg_orders".to_owned()
            } else {
                available.clone()
            }
        })
        .collect();
    let retried = plan(&project, run.available(), 1);
    let adopted = run.adopt(&retried).unwrap();
    let log = Log::default();
    let mut work = models(&files, &database, &project, &log, None);
    run.execute(&adopted, &cleared(), &mut work).unwrap();
    end(run);
    let started = log
        .events()
        .into_iter()
        .filter_map(|event| event.strip_prefix("start ").map(str::to_owned))
        .collect();
    (available, started)
}

#[test]
fn mg_req_0707_candidate_renamed_before_a_crash_is_reused() {
    // `stg_orders`, the first step, moves its complete candidate among the others, then
    // the run crashes.
    let (available, started) = crash_then_retry("candidates");
    assert_eq!(available, ["stg_orders"]);
    assert_eq!(started, ["orders_big", "orders_count"]);
}

#[test]
fn mg_req_0705_candidate_not_moved_before_a_crash_is_incomplete() {
    // `stg_orders` renames its `complete.json` in the run's scratch directory, then the run
    // crashes before the move: the candidate is scratch, deleted and computed again.
    let (available, started) = crash_then_retry("complete.json");
    assert!(available.is_empty(), "{available:?}");
    assert_eq!(started, ["stg_orders", "orders_big", "orders_count"]);
}

#[test]
fn mg_req_0705_rows_without_complete_json_are_incomplete() {
    // `stg_orders` renames its rows to `result.arrow`, then the run crashes before
    // `complete.json` exists: the candidate is incomplete, deleted and computed again.
    let (available, started) = crash_then_retry("result.arrow");
    assert!(available.is_empty(), "{available:?}");
    assert_eq!(started, ["stg_orders", "orders_big", "orders_count"]);
}

#[test]
fn mg_req_0708_cancel_cleans_and_exits_7() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let cancel = CancelToken::new();
    let run = Run::begin(&files, root(), "run1", cancel.clone()).unwrap();
    let planned = plan(&project, run.available(), 1);
    let log = Log::default();
    // `orders_big` sets the token while it runs: its rows are not copied, `orders_count`
    // never starts.
    let mut work = models(&files, &database, &project, &log, Some("orders_big"));
    let executed = run
        .execute(&run.adopt(&planned).unwrap(), &cleared(), &mut work)
        .unwrap();
    assert!(cancel.is_cancelled());
    assert_eq!(executed, Executed::Cancelled);
    assert_eq!(executed.exit_code(), CANCELLED_EXIT_CODE);
    assert_eq!(CANCELLED_EXIT_CODE, 7);
    assert_eq!(
        log.events(),
        [
            "start stg_orders",
            "end stg_orders",
            "start orders_big",
            "end orders_big"
        ]
    );
    let scratch = run.scratch().to_path_buf();
    end(run);
    assert!(!files.exists(&scratch).unwrap());
    let kept = tree(&files, &at(CANDIDATES));
    let stg = format!("{CANDIDATES}/{}", fingerprint(&planned, "stg_orders"));
    assert_eq!(
        kept,
        [
            stg.clone(),
            format!("{stg}/complete.json"),
            format!("{stg}/result.arrow")
        ]
    );
}

#[test]
fn mg_req_0708_token_set_before_stage_5_starts_nothing() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let cancel = CancelToken::new();
    cancel.cancel();
    let run = Run::begin(&files, root(), "run2", cancel).unwrap();
    let planned = plan(&project, run.available(), 1);
    let log = Log::default();
    let mut work = models(&files, &database, &project, &log, None);
    let executed = run
        .execute(&run.adopt(&planned).unwrap(), &cleared(), &mut work)
        .unwrap();
    end(run);
    assert_eq!(executed, Executed::Cancelled);
    assert!(log.events().is_empty());
}
