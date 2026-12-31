//! Two models with the same fingerprint, computed side by side: they have one candidate
//! (MG-REQ-0705.1), which lasts as long as it is the last result of one of them
//! (MG-REQ-0707.2).
// size: one result, over every run that may share it

use mergus_contracts::Text;
use std::collections::BTreeSet;
use std::sync::{Barrier, Mutex};
use std::time::Duration;

use mergus_cycle::{Executed, Run, RunError};
use mergus_plan::{Plan, StepFailure};
use mergus_ports::real::RealClock;
use mergus_ports::{CancelToken, Clock, FileSystem, Timestamp};
use mergus_project::ReadProject;
use mergus_publish::{ResultTests, ResultVerdict, TestedResult};
use mergus_sim::SimFileSystem;

use crate::run_cycle::fixture::{
    BIG, Log, STG, at, cleared, database, end, fingerprint, models, plan, plan_of, project, read,
    work as folder,
};
use crate::run_cycle::live::live;

/// The two models with the same SQL.
pub(super) const BOTH: [&str; 2] = ["intermediate.orders_big", "intermediate.orders_same"];

/// How often the second model looks for the candidate of the first one, 10 ms apart.
const LOOKS: u32 = 1000;

/// Tests that hold both models once their rows are staged, then let `second` complete only
/// after the other.
struct Ordered<'a> {
    files: &'a SimFileSystem,
    second: &'static str,
    fingerprint: String,
    staged: Barrier,
    tested: Mutex<BTreeSet<String>>,
    /// Whether a blocking test of the second model fails.
    blocks: bool,
}

#[cfg(test)]
impl ResultTests for Ordered<'_> {
    fn named(&self, _: &str) -> BTreeSet<String> {
        BTreeSet::new()
    }

    fn left(&self, _: &str) -> bool {
        false
    }

    fn run(&self, tested: &TestedResult<'_>) -> Result<ResultVerdict, StepFailure> {
        if BOTH.contains(&tested.model) {
            self.tested.lock().unwrap().insert(tested.model.to_owned());
            self.staged.wait();
        }
        if tested.model == self.second {
            let first = at("work/candidates").join(&self.fingerprint);
            let clock = RealClock::new();
            let done = (0..LOOKS).any(|_| {
                clock.sleep(Duration::from_millis(10));
                self.files.exists(&first).unwrap()
            });
            assert!(done, "the other model never completed");
            if self.blocks {
                return Ok(ResultVerdict {
                    records: Vec::new(),
                    blocked: Some(StepFailure {
                        rule: None,
                        name: self.second.to_owned(),
                        code: Some("MG-0804"),
                        message: Text::verbatim("blocked"),
                    }),
                });
            }
        }
        Ok(ResultVerdict::default())
    }
}

/// The project of `stg_orders` and [`BOTH`].
#[cfg(test)]
pub(super) fn both() -> SimFileSystem {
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

/// Runs every model of `files` as the run `id`, where `second` completes last and fails its test
/// when `blocks`; returns how it ended and its plan.
#[cfg(test)]
pub(super) fn ran(
    files: &SimFileSystem,
    id: &str,
    (second, blocks): (&'static str, bool),
) -> (Result<Executed, RunError>, Plan) {
    let database = database();
    let read = read(files);
    let run = Run::begin(files, folder(), id, CancelToken::new()).unwrap();
    let planned = plan(&read, run.available(), 2);
    let shared = fingerprint(&planned, "intermediate.orders_big");
    assert_eq!(shared, fingerprint(&planned, "intermediate.orders_same"));
    assert!(!run.available().contains(&shared));
    let tests = Ordered {
        files,
        second,
        fingerprint: shared,
        staged: Barrier::new(2),
        tested: Mutex::default(),
        blocks,
    };
    let mut work = models(files, &database, &read, &Log::default(), None);
    let adopted = run.adopt(&planned).unwrap().with_tests(&tests);
    let ended = run.execute(&adopted, &cleared(), &mut work);
    for model in BOTH {
        assert!(tests.tested.lock().unwrap().contains(model), "{model}");
    }
    if !blocks {
        let staged = files.list_dir(&run.scratch().join("candidates")).unwrap();
        assert!(staged.is_empty(), "{staged:?}");
    }
    end(run);
    (ended, planned)
}

/// The project after a run where `second` completed last, with the plan of the run.
#[cfg(test)]
pub(super) fn finished(second: &'static str) -> (SimFileSystem, ReadProject, Plan) {
    let files = both();
    let (ended, planned) = ran(&files, "run1", (second, false));
    let Ok(Executed::Finished { rows }) = ended else {
        panic!("{ended:?}");
    };
    for model in BOTH {
        assert_eq!(rows.get(model), Some(&2), "{model}");
    }
    let read = read(&files);
    (files, read, planned)
}

/// Adopts, in the run `id` of the project whose models are `there`, the plan of `selected`.
#[cfg(test)]
pub(super) fn adopt(
    files: &SimFileSystem,
    read: &ReadProject,
    id: &str,
    there: &[&str],
    selected: &[&str],
) {
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let run = Run::begin(files, folder(), id, CancelToken::new())
        .unwrap()
        .with_models(names(there));
    let planned = plan_of(read, run.available(), 1, names(selected));
    run.adopt(&planned).unwrap();
    end(run);
}

#[test]
fn mg_req_0705_two_models_with_one_fingerprint_are_computed_side_by_side() {
    for second in BOTH {
        let (files, _, planned) = finished(second);
        let found = Run::results(&files, folder()).unwrap();
        let expected =
            ["intermediate.stg_orders", second].map(|model| fingerprint(&planned, model));
        assert_eq!(found.proved, BTreeSet::from(expected), "{second}");
    }
}

#[test]
fn mg_req_0707_a_shared_result_lasts_as_long_as_one_model_uses_it() {
    for second in BOTH {
        for gone in BOTH {
            let (files, read, planned) = finished(second);
            let shared = at("work/candidates").join(fingerprint(&planned, second));
            let other = BOTH.into_iter().find(|name| *name != gone).unwrap();
            // `gone` is deleted, and the run is of another model only.
            adopt(
                &files,
                &read,
                "run2",
                &["intermediate.stg_orders", other],
                &["intermediate.stg_orders"],
            );
            assert!(files.exists(&shared).unwrap(), "{second} {gone}");
            adopt(
                &files,
                &read,
                "run3",
                &["intermediate.stg_orders"],
                &["intermediate.stg_orders"],
            );
            assert!(!files.exists(&shared).unwrap(), "{second} {gone}");
        }
    }
}

#[test]
fn mg_req_0707_a_shared_result_stays_when_one_model_has_a_newer_one() {
    for second in BOTH {
        for changed in BOTH {
            let (files, read, planned) = finished(second);
            let candidates = at("work/candidates");
            let shared = candidates.join(fingerprint(&planned, second));
            // A newer result of `changed`, then one of the other too.
            for (id, model) in [("run2", changed), ("run3", "")] {
                let model = BOTH
                    .into_iter()
                    .find(|name| *name == model || (model.is_empty() && *name != changed))
                    .unwrap();
                let complete = candidates.join(id).join("complete.json");
                files.create_dir_all(complete.parent().unwrap()).unwrap();
                let checksum = files.read(&shared.join("complete.json")).unwrap();
                let mut document: serde_json::Value = serde_json::from_slice(&checksum).unwrap();
                document["model"] = model.into();
                let bytes = document.to_string();
                files.write(&complete, bytes.as_bytes()).unwrap();
                let rows = files.read(&shared.join("result.arrow")).unwrap();
                let result = complete.with_file_name("result.arrow");
                files.write(&result, &rows).unwrap();
                files.set_modified(&complete, Timestamp::from_unix_nanos(1));
                let there = [
                    "intermediate.stg_orders",
                    "intermediate.orders_big",
                    "intermediate.orders_same",
                ];
                adopt(&files, &read, id, &there, &["intermediate.stg_orders"]);
                let expected = id == "run2";
                assert_eq!(files.exists(&shared).unwrap(), expected, "{second} {model}");
            }
        }
    }
}

// size: one result over the runs that share it, in order
/// MG-REQ-0803.3: a result whose test failed is of no later plan, also while another run is
/// alive, which may read it: its rows stay until none is, or until ones that passed replace them.
#[test]
fn mg_req_0803_3_a_failed_result_that_another_run_may_read_is_marked() {
    let files = both();
    let failed = |id: &str| {
        let (ended, planned) = ran(&files, id, ("intermediate.orders_same", true));
        assert_eq!(ended.unwrap_err().code(), Some("MG-0804"), "{id}");
        at("work/candidates").join(fingerprint(&planned, "intermediate.orders_same"))
    };
    let of_run = |dir: &std::path::Path| {
        let bytes = files.read(&dir.join("complete.json")).unwrap();
        let document: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        document["run_id"].as_str().unwrap().to_owned()
    };
    // No other run is alive: nothing is left of it.
    assert!(!files.exists(&failed("run1")).unwrap());

    let held = live(&files, "live");
    let dir = failed("run2");
    assert!(files.exists(&dir.join("result.arrow")).unwrap());
    let fingerprint = dir.file_name().unwrap().to_string_lossy().into_owned();
    let found = || {
        Run::results(&files, folder())
            .unwrap()
            .proved
            .contains(&fingerprint)
    };
    assert!(!found());
    let preview = Run::begin(&files, folder(), "run3", CancelToken::new()).unwrap();
    assert_eq!(preview.candidate(&fingerprint).unwrap(), None);
    end(preview);
    // The next run computes both again, and one fails again.
    assert_eq!(failed("run4"), dir);
    assert!(!found());

    // Rows that passed the tests replace the ones that failed.
    let (ended, _) = ran(&files, "run5", ("intermediate.orders_same", false));
    assert!(matches!(ended, Ok(Executed::Finished { .. })), "{ended:?}");
    assert!(found());
    assert_eq!(of_run(&dir), "run5");
    let there = [
        "intermediate.stg_orders",
        "intermediate.orders_big",
        "intermediate.orders_same",
    ];
    let project = read(&files);
    adopt(
        &files,
        &project,
        "run6",
        &there,
        &["intermediate.stg_orders"],
    );
    drop(held);
    adopt(
        &files,
        &project,
        "run7",
        &there,
        &["intermediate.stg_orders"],
    );
    assert!(files.exists(&dir).unwrap());
}

/// The mark goes with its candidate once no other run is alive, whether or not the plan names it.
#[test]
fn mg_req_0803_3_a_marked_result_is_deleted_once_no_other_run_is_alive() {
    for selected in [
        &["intermediate.stg_orders"][..],
        &["intermediate.stg_orders", "intermediate.orders_big"],
    ] {
        let files = both();
        let held = live(&files, "live");
        let (_, planned) = ran(&files, "run1", ("intermediate.orders_same", true));
        let dir = at("work/candidates").join(fingerprint(&planned, "intermediate.orders_big"));
        let there = [
            "intermediate.stg_orders",
            "intermediate.orders_big",
            "intermediate.orders_same",
        ];
        adopt(&files, &read(&files), "run2", &there, selected);
        assert!(files.exists(&dir).unwrap());
        drop(held);
        adopt(&files, &read(&files), "run3", &there, selected);
        assert!(!files.exists(&dir).unwrap(), "{selected:?}");
    }
}

// size: one result over the runs that share it, in order
/// A step whose result is marked while the run that took it reads it keeps those rows, unless it
/// has a pinned result, which a candidate without the mark goes before.
#[test]
fn mg_req_0803_3_a_marked_result_gives_way_to_a_pinned_one_only() {
    for (marked, pinned, expected) in [
        (false, false, 2),
        (false, true, 2),
        (true, false, 2),
        (true, true, 1),
    ] {
        let files = project(&[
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
            (
                "code/models/orders_same.sql",
                "SELECT id FROM stg_orders WHERE id > 2",
            ),
        ]);
        let (database, read) = (database(), read(&files));
        let run = Run::begin(&files, folder(), "run1", CancelToken::new()).unwrap();
        let first = plan(&read, run.available(), 1);
        let mut work = models(&files, &database, &read, &Log::default(), None);
        let adopted = run.adopt(&first).unwrap();
        run.execute(&adopted, &cleared(), &mut work).unwrap();
        end(run);

        let candidates = at("work/candidates");
        let of = |model: &str| candidates.join(fingerprint(&first, model));
        files
            .remove_dir_all(&of("intermediate.orders_big"))
            .unwrap();
        let run = Run::begin(&files, folder(), "run2", CancelToken::new()).unwrap();
        let planned = plan(&read, run.available(), 1);
        let mut adopted = run.adopt(&planned).unwrap();
        if marked {
            files
                .write(&of("intermediate.stg_orders").join("failed"), b"")
                .unwrap();
        }
        if pinned {
            // The one row of `orders_same` tells the pinned result from the candidate.
            let file = of("intermediate.orders_same").join("result.arrow");
            adopted = adopted.with_pinned([("intermediate.stg_orders".to_owned(), file)].into());
        }
        let mut work = models(&files, &database, &read, &Log::default(), None);
        let ended = run.execute(&adopted, &cleared(), &mut work).unwrap();
        let Executed::Finished { rows } = ended else {
            panic!("{ended:?}");
        };
        assert_eq!(
            rows.get("intermediate.orders_big"),
            Some(&expected),
            "{marked} {pinned}"
        );
        end(run);
    }
}

/// The time of the file of a model says since when the candidate is its last result. Windows
/// leaves the time of an empty file written again without a byte, so the file has some.
#[test]
fn mg_req_0707_2_the_file_of_a_model_is_never_empty() {
    for second in BOTH {
        let (files, _, planned) = finished(second);
        let shared = fingerprint(&planned, second);
        let candidate = at("work/candidates").join(shared);
        let written = files.read(&candidate.join("models").join(second)).unwrap();
        assert_eq!(written, second.as_bytes());
    }
}
