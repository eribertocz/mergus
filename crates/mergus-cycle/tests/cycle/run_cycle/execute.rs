//! Stage 5 follows the plan, and leaves its results as candidates only in the work zone.

use mergus_contracts::Text;
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use mergus_contracts::generated::mergus_plan_v1::{StepAction, StepReason};
use mergus_cycle::{Executed, ModelWork, Run, RunError, StepContext};
use mergus_plan::{Plan, StepFailure};
use mergus_ports::real::RealDatabase;
use mergus_ports::{CancelToken, FileSystem};
use mergus_project::ReadProject;
use mergus_sim::SimFileSystem;
use serde_json::Value;

use crate::run_cycle::fixture::{
    COUNT, Log, at, cleared, database, end, fingerprint, models, orders, plan, read, root, tree,
    work as folder,
};

// size: one plan and what each of its steps ran
#[test]
fn mg_req_0704_execution_matches_plan() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let run = Run::begin(&files, folder(), "run1", CancelToken::new()).unwrap();
    let planned = plan(&project, run.available(), 2);
    let adopted = run.adopt(&planned).unwrap();
    let log = Log::default();
    let mut work = models(&files, &database, &project, &log, None);
    let extraction_log = log.clone();
    work.extractions
        .push(Box::new(move |_cancel: &CancelToken| {
            extraction_log.push("extract".to_owned());
            Ok(())
        }));
    let executed = run.execute(&adopted, &cleared(), &mut work).unwrap();
    end(run);

    let Executed::Finished { rows } = executed else {
        panic!("not finished");
    };
    let expected: Vec<(String, u64)> = vec![
        ("intermediate.orders_big".to_owned(), 2),
        ("intermediate.orders_count".to_owned(), 1),
        ("intermediate.stg_orders".to_owned(), 3),
    ];
    assert_eq!(rows.into_iter().collect::<Vec<_>>(), expected);
    let events = log.events();
    assert_eq!(
        events[..3],
        [
            "extract",
            "start intermediate.stg_orders",
            "end intermediate.stg_orders"
        ]
    );
    let mut readers: Vec<&String> = events[3..]
        .iter()
        .filter(|e| e.starts_with("start"))
        .collect();
    readers.sort();
    assert_eq!(
        readers,
        [
            "start intermediate.orders_big",
            "start intermediate.orders_count"
        ]
    );
    let most = log.most_at_once.load(Ordering::SeqCst);
    assert!(most <= 2, "{most} segments ran at once");

    one_at_a_time(&files, &database, &project, &planned);
}

/// A second plan with `max_parallel = 1` runs one segment at a time, and a step whose result
/// is available runs nothing.
#[cfg(test)]
fn one_at_a_time(
    files: &SimFileSystem,
    database: &RealDatabase,
    project: &ReadProject,
    planned: &Plan,
) {
    let run = Run::begin(files, folder(), "run2", CancelToken::new()).unwrap();
    let mut available = run.available().clone();
    available.remove(&fingerprint(planned, "intermediate.orders_big"));
    available.remove(&fingerprint(planned, "intermediate.orders_count"));
    files
        .remove_dir_all(
            &at("work/candidates").join(fingerprint(planned, "intermediate.orders_big")),
        )
        .unwrap();
    files
        .remove_dir_all(
            &at("work/candidates").join(fingerprint(planned, "intermediate.orders_count")),
        )
        .unwrap();
    let planned = plan(project, &available, 1);
    let stg = &planned.document().steps[0];
    assert_eq!(
        (stg.action, stg.reason),
        (StepAction::Skip, StepReason::ResultAvailable)
    );
    let log = Log::default();
    let mut work = models(files, database, project, &log, None);
    let executed = run
        .execute(&run.adopt(&planned).unwrap(), &cleared(), &mut work)
        .unwrap();
    end(run);
    assert_eq!(executed.exit_code(), 0);
    assert_eq!(
        log.events(),
        [
            "start intermediate.orders_big",
            "end intermediate.orders_big",
            "start intermediate.orders_count",
            "end intermediate.orders_count"
        ]
    );
    assert_eq!(log.most_at_once.load(Ordering::SeqCst), 1);
}

#[test]
fn mg_req_0705_candidates_invisible() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let before: BTreeSet<String> = tree(&files, root()).into_iter().collect();
    let run = Run::begin(&files, folder(), "run1", CancelToken::new()).unwrap();
    let planned = plan(&project, run.available(), 4);
    let log = Log::default();
    let mut work = models(&files, &database, &project, &log, None);
    // The completion of the first candidate crashes before its rename.
    files.crash_before_next_rename();
    let failed = run.execute(&run.adopt(&planned).unwrap(), &cleared(), &mut work);
    assert_eq!(failed.unwrap_err().code(), Some("MG-0704"));
    // The incomplete candidate is in the run's scratch directory, not among the others.
    let stg = at("work/candidates").join(fingerprint(&planned, "intermediate.stg_orders"));
    assert!(
        !files.exists(&stg).unwrap(),
        "an incomplete candidate is among the others"
    );
    let staged = run
        .scratch()
        .join("candidates")
        .join("intermediate.stg_orders");
    assert!(files.exists(&staged).unwrap());
    end(run);
    assert!(
        !files.exists(&stg).unwrap(),
        "an incomplete candidate is kept"
    );

    let run = Run::begin(&files, folder(), "run2", CancelToken::new()).unwrap();
    assert!(run.available().is_empty());
    let mut work = models(&files, &database, &project, &log, None);
    run.execute(&run.adopt(&planned).unwrap(), &cleared(), &mut work)
        .unwrap();
    end(run);

    let after: BTreeSet<String> = tree(&files, root()).into_iter().collect();
    for added in after.difference(&before) {
        assert!(
            added.starts_with("work/candidates") || added == "work" || added == "work/runs",
            "`{added}` is outside the candidates"
        );
    }
    assert_complete(&files, &planned);
}

/// Each candidate of `planned` holds its rows and its `complete.json`, written by `run2`.
#[cfg(test)]
fn assert_complete(files: &SimFileSystem, planned: &Plan) {
    for step in &planned.document().steps {
        let dir = at("work/candidates").join(&step.fingerprint);
        let entries: Vec<String> = files
            .list_dir(&dir)
            .unwrap()
            .iter()
            .map(|entry| entry.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, ["complete.json", "result.arrow"]);
        let complete: Value =
            serde_json::from_slice(&files.read(&dir.join("complete.json")).unwrap()).unwrap();
        assert_eq!(complete["fingerprint"], step.fingerprint.as_str());
        assert_eq!(complete["run_id"], "run2");
        assert!(complete["rows"].as_u64().is_some());
        assert_eq!(complete["checksum"].as_str().map(str::len), Some(64));
    }
}

/// A work that fails with `code`, or panics when it has none.
#[cfg(test)]
struct Broken(Option<&'static str>);

#[cfg(test)]
impl ModelWork for Broken {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let Some(code) = self.0 else {
            panic!("the work of `{}` panics", context.model);
        };
        Err(StepFailure {
            rule: None,
            name: context.model.to_owned(),
            code: Some(code),
            message: Text::verbatim("broken"),
        })
    }
}

#[test]
fn mg_req_0704_a_panicking_step_fails_the_run() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let run = Run::begin(&files, folder(), "run1", CancelToken::new()).unwrap();
    let planned = plan(&project, run.available(), 4);
    let mut work = models(&files, &database, &project, &Log::default(), None);
    work.models
        .insert("intermediate.orders_big".to_owned(), Box::new(Broken(None)));
    let adopted = run.adopt(&planned).unwrap();
    let failed = run.execute(&adopted, &cleared(), &mut work);
    assert_eq!(
        failed,
        Err(RunError::Panicked("intermediate.orders_big".to_owned()))
    );
    end(run);
}

#[test]
fn mg_req_0704_first_failure_in_plan_order() {
    for attempt in 0..5 {
        let files = orders(COUNT);
        let database = database();
        let project = read(&files);
        let run = Run::begin(&files, folder(), "run1", CancelToken::new()).unwrap();
        let planned = plan(&project, run.available(), 2);
        let mut work = models(&files, &database, &project, &Log::default(), None);
        work.models.insert(
            "intermediate.orders_big".to_owned(),
            Box::new(Broken(Some("MG-0101"))),
        );
        work.models.insert(
            "intermediate.orders_count".to_owned(),
            Box::new(Broken(Some("MG-0103"))),
        );
        let adopted = run.adopt(&planned).unwrap();
        let failed = run.execute(&adopted, &cleared(), &mut work).unwrap_err();
        assert_eq!(failed.code(), Some("MG-0101"), "attempt {attempt}");
        end(run);
    }
}

#[test]
fn an_extraction_stopped_by_the_token_cancels_the_run() {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let token = CancelToken::new();
    let run = Run::begin(&files, folder(), "run1", token.clone()).unwrap();
    let planned = plan(&project, run.available(), 2);
    let adopted = run.adopt(&planned).unwrap();
    let log = Log::default();
    let mut work = models(&files, &database, &project, &log, None);
    work.extractions.push(Box::new(move |cancel: &CancelToken| {
        cancel.cancel();
        Err(StepFailure {
            rule: None,
            name: "raw.sales".to_owned(),
            code: None,
            message: Text::verbatim("the load was cancelled"),
        })
    }));
    let executed = run.execute(&adopted, &cleared(), &mut work).unwrap();
    end(run);
    assert_eq!(executed, Executed::Cancelled);
    assert!(log.events().is_empty());
}
