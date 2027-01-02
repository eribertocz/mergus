//! MG-REQ-0803.3 and MG-REQ-0803.4: stage 5 tests a result before any reader of it runs, and
//! the models its tests name go first, or its last tests wait for those that read it.

use mergus_contracts::Text;
use std::collections::{BTreeMap, BTreeSet};

use mergus_cycle::{Executed, Run, RunError};
use mergus_plan::{Plan, StepFailure};
use mergus_ports::CancelToken;
use mergus_publish::{ResultTests, ResultVerdict, TestedResult};

use crate::run_cycle::fixture::{
    COUNT, Log, cleared, database, end, fingerprint, models, orders, plan, read, work as folder,
};

/// Tests that log what they are given; those of the model `blocks` fail it.
struct Named {
    log: Log,
    names: BTreeMap<&'static str, &'static str>,
    blocks: Option<&'static str>,
}

#[cfg(test)]
impl ResultTests for Named {
    fn named(&self, model: &str) -> BTreeSet<String> {
        let named = self.names.get(model).into_iter();
        named.map(|name| (*name).to_owned()).collect()
    }

    fn left(&self, _: &str) -> bool {
        false
    }

    fn run(&self, tested: &TestedResult<'_>) -> Result<ResultVerdict, StepFailure> {
        let named: Vec<&str> = tested.named.keys().map(String::as_str).collect();
        let later: Vec<&str> = tested.later.iter().map(String::as_str).collect();
        let (model, last) = (tested.model, tested.last);
        let given = format!("test {model} {named:?} {later:?} {last}");
        self.log.push(given);
        let blocked = (self.blocks == Some(model)).then(|| StepFailure {
            rule: None,
            name: model.to_owned(),
            code: Some("MG-0804"),
            message: Text::verbatim("blocked"),
        });
        Ok(ResultVerdict {
            records: Vec::new(),
            blocked,
        })
    }
}

/// What the run of the three models did, one at a time, with `names` and `blocks` of [`Named`];
/// how it ended, the plan, and the results a next run finds.
#[cfg(test)]
fn ran(
    names: &[(&'static str, &'static str)],
    blocks: Option<&'static str>,
) -> (
    Vec<String>,
    Result<Executed, RunError>,
    Plan,
    BTreeSet<String>,
) {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let run = Run::begin(&files, folder(), "run1", CancelToken::new()).unwrap();
    let planned = plan(&project, run.available(), 1);
    let log = Log::default();
    let mut work = models(&files, &database, &project, &log, None);
    let tests = Named {
        log: log.clone(),
        names: names.iter().copied().collect(),
        blocks,
    };
    let adopted = run.adopt(&planned).unwrap().with_tests(&tests);
    let ended = run.execute(&adopted, &cleared(), &mut work);
    end(run);
    let next = Run::begin(&files, folder(), "run2", CancelToken::new()).unwrap();
    let available = next.available().clone();
    end(next);
    (log.events(), ended, planned, available)
}

#[test]
fn mg_req_0803_4_the_model_a_test_names_goes_first() {
    let (events, ended, planned, available) = ran(
        &[("intermediate.orders_big", "intermediate.orders_count")],
        None,
    );
    assert!(matches!(ended, Ok(Executed::Finished { .. })), "{ended:?}");
    let expected = [
        "start intermediate.stg_orders",
        "end intermediate.stg_orders",
        "test intermediate.stg_orders [] [] false",
        "start intermediate.orders_count",
        "end intermediate.orders_count",
        "test intermediate.orders_count [] [] false",
        "start intermediate.orders_big",
        "end intermediate.orders_big",
        "test intermediate.orders_big [\"intermediate.orders_count\"] [] false",
    ];
    assert_eq!(events, expected);
    assert_eq!(available.len(), planned.document().steps.len());
}

#[test]
fn mg_req_0803_4_two_models_whose_tests_name_each_other_both_end() {
    let names = [
        ("intermediate.orders_big", "intermediate.orders_count"),
        ("intermediate.orders_count", "intermediate.orders_big"),
    ];
    let (events, ended, planned, available) = ran(&names, None);
    assert!(matches!(ended, Ok(Executed::Finished { .. })), "{ended:?}");
    // The first one of the plan waits, so that only the last tests of the other do.
    let tests: Vec<&str> = events
        .iter()
        .filter_map(|event| event.strip_prefix("test "))
        .collect();
    let expected = [
        "intermediate.stg_orders [] [] false",
        "intermediate.orders_count [] [\"intermediate.orders_big\"] false",
        "intermediate.orders_big [\"intermediate.orders_count\"] [] false",
        "intermediate.orders_count [\"intermediate.orders_big\"] [\"intermediate.orders_big\"] true",
    ];
    assert_eq!(tests, expected);
    assert_eq!(available.len(), planned.document().steps.len());
}

#[test]
fn mg_req_0803_4_the_test_of_a_model_that_names_its_reader_waits_for_it() {
    let names = [("intermediate.stg_orders", "intermediate.orders_big")];
    let (events, ended, planned, available) = ran(&names, None);
    assert!(matches!(ended, Ok(Executed::Finished { .. })), "{ended:?}");
    let at = |event: &str| events.iter().position(|it| it == event).unwrap();
    let last = at(
        "test intermediate.stg_orders [\"intermediate.orders_big\"] [\"intermediate.orders_big\"] true",
    );
    assert!(
        at("test intermediate.stg_orders [] [\"intermediate.orders_big\"] false")
            < at("start intermediate.orders_big")
    );
    assert!(at("end intermediate.orders_big") < last);
    assert_eq!(available.len(), planned.document().steps.len());
}

/// A model the plan leaves out is never computed, so no step waits for it.
#[test]
fn mg_req_0803_4_a_model_that_is_not_planned_is_not_waited_for() {
    let (events, ended, _, _) = ran(&[("intermediate.stg_orders", "left_out")], None);
    assert!(matches!(ended, Ok(Executed::Finished { .. })), "{ended:?}");
    assert!(events.contains(&"test intermediate.stg_orders [] [] false".to_owned()));
}

/// Neither the model itself nor one the run does not compute is waited for.
#[test]
fn mg_req_0803_4_a_test_waits_only_for_other_models_of_the_run() {
    let names = [
        ("intermediate.stg_orders", "elsewhere"),
        ("intermediate.orders_big", "intermediate.orders_big"),
    ];
    let (events, ended, _, _) = ran(&names, None);
    assert!(matches!(ended, Ok(Executed::Finished { .. })), "{ended:?}");
    let tests: Vec<&str> = events
        .iter()
        .filter_map(|event| event.strip_prefix("test "))
        .collect();
    assert!(
        tests.contains(&"intermediate.stg_orders [] [] false"),
        "{tests:?}"
    );
    assert!(
        tests.contains(&"intermediate.orders_big [] [] false"),
        "{tests:?}"
    );
    assert_eq!(tests.len(), 3);
}

#[test]
fn mg_req_0803_3_a_result_a_test_blocks_is_not_read_and_not_reused() {
    let (events, ended, _, available) = ran(&[], Some("intermediate.stg_orders"));
    let Err(RunError::Step(failure)) = ended else {
        panic!("{ended:?}");
    };
    assert_eq!(failure.code, Some("MG-0804"));
    let expected = [
        "start intermediate.stg_orders",
        "end intermediate.stg_orders",
        "test intermediate.stg_orders [] [] false",
    ];
    assert_eq!(events, expected);
    assert!(available.is_empty(), "{available:?}");

    let (_, ended, planned, available) = ran(&[], Some("intermediate.orders_big"));
    assert!(ended.is_err());
    assert!(available.contains(&fingerprint(&planned, "intermediate.stg_orders")));
    assert!(!available.contains(&fingerprint(&planned, "intermediate.orders_big")));
}
