//! The results whose blocking tests are left to stage 6 (MG-REQ-0803.3): which plans take them,
//! and what the next results of the same fingerprint do to them.

use mergus_contracts::Text;
use std::collections::BTreeSet;
use std::sync::Arc;

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_cycle::{Found, Run, judge_results};
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, FileSystem};
use mergus_publish::{JudgedResults, ResultTests, ResultVerdict, TestedResult};
use mergus_sim::{CrashingFileSystem, SimCrash, SimFileSystem};

use crate::run_cycle::fixture::{
    BIG, Log, STG, at, cleared, database, end, fingerprint, models, plan, project, read,
    work as folder,
};
use crate::run_cycle::live::live;
use crate::run_cycle::results::damage;

/// Tests that leave those of the models of `left` to stage 6, and fail that of `blocks`.
struct Left {
    left: &'static [&'static str],
    blocks: Option<&'static str>,
}

#[cfg(test)]
impl ResultTests for Left {
    fn named(&self, _: &str) -> BTreeSet<String> {
        BTreeSet::new()
    }

    fn left(&self, model: &str) -> bool {
        self.left.contains(&model)
    }

    fn run(&self, tested: &TestedResult<'_>) -> Result<ResultVerdict, StepFailure> {
        let blocked = (self.blocks == Some(tested.model)).then(|| StepFailure {
            rule: None,
            name: tested.model.to_owned(),
            code: Some("MG-0804"),
            message: Text::verbatim("blocked"),
        });
        Ok(ResultVerdict {
            records: Vec::new(),
            blocked,
        })
    }
}

/// `stg_orders`, and two models with the same SQL.
#[cfg(test)]
fn both() -> SimFileSystem {
    project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/stg_orders.sql", STG),
        (
            "code/models/orders_big.model.yaml",
            "pauta: 1\nname: intermediate.orders_big\n\
             inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_big.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders_big.sql", BIG),
        (
            "code/models/orders_same.model.yaml",
            "pauta: 1\nname: intermediate.orders_same\n\
             inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_same.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders_same.sql", BIG),
    ])
}

/// Computes every model of `files`, one at a time, in the run `id` with `tests`, whatever is in
/// work; returns the run of the candidate of the two models, whether its rows are proved, and
/// whether any plan may take them.
#[cfg(test)]
fn ran(files: &SimFileSystem, id: &str, tests: &Left) -> (String, bool, bool) {
    let (database, project) = (database(), read(files));
    let run = Run::begin(files, folder(), id, CancelToken::new()).unwrap();
    let planned = plan(&project, &BTreeSet::new(), 1);
    let mut work = models(files, &database, &project, &Log::default(), None);
    let adopted = run.adopt(&planned).unwrap().with_tests(tests);
    let ended = run.execute(&adopted, &cleared(), &mut work);
    assert_eq!(ended.is_err(), tests.blocks.is_some(), "{ended:?}");
    end(run);
    let shared = fingerprint(&planned, "intermediate.orders_big");
    let complete = at("work/candidates").join(&shared).join("complete.json");
    let document: serde_json::Value =
        serde_json::from_slice(&files.read(&complete).unwrap()).unwrap();
    let Found { proved, unproved } = Run::results(files, folder()).unwrap();
    let next = Run::begin(files, folder(), "next", CancelToken::new()).unwrap();
    assert_eq!(next.found().proved, proved);
    assert_eq!(next.found().unproved, unproved);
    assert_eq!(next.available(), &proved);
    end(next);
    let of = document["run_id"].as_str().unwrap().to_owned();
    let (proved, unproved) = (proved.contains(&shared), unproved.contains(&shared));
    assert!(!(proved && unproved));
    (of, proved, proved || unproved)
}

const NONE: Left = Left {
    left: &[],
    blocks: None,
};

#[test]
fn mg_req_0803_3_a_result_is_proved_once_the_tests_of_each_of_its_models_passed() {
    // Whichever of the two completes first.
    for left in [
        &["intermediate.orders_big"][..],
        &["intermediate.orders_same"],
    ] {
        let files = both();
        let _held = live(&files, "live");
        let tests = Left { left, blocks: None };
        assert_eq!(ran(&files, "run1", &tests), ("run1".into(), false, true));
        // Another run that leaves them again changes nothing.
        assert_eq!(ran(&files, "run2", &tests), ("run1".into(), false, true));
        // One that tests them in stage 5 gives the rows it tested.
        assert_eq!(ran(&files, "run3", &NONE), ("run3".into(), true, true));
        // They stay proved whatever a later run does.
        assert_eq!(ran(&files, "run4", &tests), ("run3".into(), true, true));
        assert_eq!(ran(&files, "run5", &NONE), ("run3".into(), true, true));
    }
}

/// Rows that replace damaged ones are proved only when their own tests passed (MG-REQ-0707.1).
#[test]
fn mg_req_0803_3_a_result_that_replaces_a_damaged_one_waits_for_its_own_tests() {
    let files = both();
    let left = Left {
        left: &["intermediate.orders_big", "intermediate.orders_same"],
        blocks: None,
    };
    assert_eq!(ran(&files, "run1", &NONE), ("run1".into(), true, true));
    let project = read(&files);
    let shared = fingerprint(
        &plan(&project, &BTreeSet::new(), 1),
        "intermediate.orders_big",
    );
    let rows = at("work/candidates").join(shared).join("result.arrow");
    let whole = files.read(&rows).unwrap();
    for (id, tests, proved) in [("run2", &left, false), ("run3", &NONE, true)] {
        damage(&files, &rows);
        let expected = (id.to_owned(), proved, true);
        assert_eq!(ran(&files, id, tests), expected);
        assert_eq!(files.read(&rows).unwrap(), whole);
    }
}

/// Rows that replace the ones that failed are proved only when their own tests passed.
#[test]
fn mg_req_0803_3_a_result_that_replaces_a_failed_one_waits_for_its_own_tests() {
    let files = both();
    let _held = live(&files, "live");
    let blocks = Some("intermediate.orders_same");
    let failing = Left { left: &[], blocks };
    assert_eq!(ran(&files, "run1", &failing), ("run1".into(), false, false));
    let left = Left {
        left: &["intermediate.orders_big", "intermediate.orders_same"],
        blocks: None,
    };
    assert_eq!(ran(&files, "run2", &left), ("run2".into(), false, true));
    assert_eq!(ran(&files, "run3", &NONE), ("run3".into(), true, true));
}

/// The plan of the run whose stage 6 tests an unproved result takes it, and no other one.
#[test]
fn mg_req_0803_3_only_the_run_that_tests_a_result_takes_it_unproved() {
    let gold = [
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/stg_orders.sql", STG),
        (
            "code/models/gold/sales/orders.model.yaml",
            "pauta: 1\nname: gold.sales.orders\ninputs: {stg_orders: intermediate.stg_orders}\n\
             code: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
        ),
        (
            "code/models/gold/sales/orders.sql",
            "SELECT id FROM stg_orders",
        ),
    ];
    let project = read(&project(&gold));
    let first = plan(&project, &BTreeSet::new(), 1);
    let print = |model: &str| fingerprint(&first, model);
    let prints =
        |models: &[&str]| -> BTreeSet<String> { models.iter().map(|m| print(m)).collect() };
    let skipped = |proved: &[&str], unproved: &[&str], publishes: bool| {
        let found = Found {
            proved: prints(proved),
            unproved: prints(unproved),
        };
        let made = found.plan(
            |_| publishes,
            |available| Ok::<_, ()>(plan(&project, available, 1)),
        );
        let steps = &made.unwrap().document().steps.clone();
        let skipped = steps.iter().filter(|step| step.action == StepAction::Skip);
        skipped.map(|it| it.model.clone()).collect::<Vec<_>>()
    };
    let (stg, orders) = ("intermediate.stg_orders", "gold.sales.orders");
    assert_eq!(skipped(&[stg], &[orders], true), [stg, orders]);
    assert_eq!(skipped(&[stg], &[orders], false), [stg]);
    // Stage 6 tests no result of a model that is not published.
    assert_eq!(skipped(&[orders], &[stg], true), [orders]);
    assert_eq!(skipped(&[], &[stg, orders], true), Vec::<String>::new());
    assert_eq!(skipped(&[stg, orders], &[], false), [stg, orders]);
}

/// How many calls of the file system the run of the crashes makes, at most.
const CALLS: u64 = 1_000;

/// A model never owns a result whose tests are left before the mark that says so is there: a
/// crash at any call leaves none that a plan takes as proved.
#[test]
fn mg_req_0803_3_a_crash_never_leaves_a_result_without_its_mark() {
    let tests = Left {
        left: &["intermediate.orders_big", "intermediate.orders_same"],
        blocks: None,
    };
    let database = database();
    let mut owned = 0;
    let whole = (0..CALLS).find(|step| {
        let files = Arc::new(both());
        let crash = Arc::new(SimCrash::at(*step));
        let dying = CrashingFileSystem::new(files.clone(), Arc::clone(&crash));
        let project = read(files.as_ref());
        let planned = plan(&project, &BTreeSet::new(), 1);
        if let Ok(run) = Run::begin(&dying, folder(), "run1", CancelToken::new()) {
            let mut work = models(files.as_ref(), &database, &project, &Log::default(), None);
            if let Ok(adopted) = run.adopt(&planned) {
                let _ = run.execute(&adopted.with_tests(&tests), &cleared(), &mut work);
            }
        }
        let candidate =
            at("work/candidates").join(fingerprint(&planned, "intermediate.orders_big"));
        for model in tests.left {
            if files.exists(&candidate.join("models").join(model)).unwrap() {
                owned += 1;
                let mark = candidate.join("unproved").join(model);
                assert!(files.exists(&mark).unwrap(), "{model} at step {step}");
            }
        }
        !crash.crashed()
    });
    assert!(whole.is_some() && owned > 2, "{whole:?} {owned}");
}

/// What stage 6 says of the results left to it: one of two models is proved once both passed,
/// and one that failed is deleted with no other run alive, and marked while one is.
#[test]
fn mg_req_0803_3_stage_6_proves_or_discards_the_results_it_tests() {
    for beside in [false, true] {
        let files = both();
        let tests = Left {
            left: &["intermediate.orders_big", "intermediate.orders_same"],
            blocks: None,
        };
        assert_eq!(ran(&files, "run1", &tests), ("run1".into(), false, true));
        let _held = beside.then(|| live(&files, "live"));
        let shared = fingerprint(
            &plan(&read(&files), &BTreeSet::new(), 1),
            "intermediate.orders_big",
        );
        let judge = |passed: &[&str], failed: &[&String]| {
            let judged = JudgedResults {
                passed: passed.iter().map(|model| (&*shared, *model)).collect(),
                failed: failed.to_vec(),
            };
            let run = ("run2", &*at("work/runs/run2"));
            judge_results(&files, folder(), run, &judged).unwrap();
            Run::results(&files, folder()).unwrap()
        };
        assert!(
            judge(&["intermediate.orders_big"], &[])
                .unproved
                .contains(&shared)
        );
        assert!(
            judge(&["intermediate.orders_same"], &[])
                .proved
                .contains(&shared)
        );

        let found = judge(&[], &[&shared]);
        assert!(!found.proved.contains(&shared) && !found.unproved.contains(&shared));
        let dir = at("work/candidates").join(&shared);
        assert_eq!(files.exists(&dir).unwrap(), beside);
    }
}
