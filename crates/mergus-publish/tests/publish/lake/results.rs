//! Which results a run tests, where, and what it reports (MG-REQ-0803, MG-REQ-0815).

use std::collections::BTreeSet;

use mergus_cycle::Run;
use mergus_plan::Plan;
use mergus_ports::{CancelToken, FileSystem};
use mergus_project::ReadProject;
use mergus_publish::{
    ResultRecord, ResultTests, StageTests, TestPlan, TestedResult, publication_target,
};

use super::{Lake, PROD, results};
use crate::small_project::{cleared, end, fingerprint, root, work};

/// `orders`, of no zone, and the gold model `sold`, whose tests name `customers`.
const FILES: [(&str, &str); 4] = [
    ("code/models/customers.sql", "SELECT 1 AS id"),
    (
        "code/models/orders.sql",
        "SELECT unnest([1, 2, 3]) AS customer",
    ),
    ("code/models/gold/sales/sold.sql", "SELECT 1 AS customer"),
    ("code/models/mergus.toml", TESTS),
];
const TESTS: &str = "[orders]\nchecks = { relationship = { customer = \"customers.id\" } }\n";
const SOLD: &str = "[sold]\nchecks = { relationship = { customer = \"customers.id\" } }\n";

/// What the runs of `lake` test, whose results `available` are in work.
fn planned(lake: &Lake, available: &BTreeSet<String>) -> (ReadProject, Plan, TestPlan) {
    let read = lake.read(PROD);
    let plan = lake.plan(&read, available, (PROD, &[]), None);
    let target = publication_target(&lake.files, &read, lake.stores(&read)).unwrap();
    let tests = TestPlan::read(&lake.files, &read, target.as_ref(), PROD).unwrap();
    (read, plan, tests)
}

/// The models of `plan` whose results `tests` tests.
fn tested<'p>(plan: &'p Plan, tests: &TestPlan) -> Vec<&'p str> {
    let steps = plan.document().steps.iter();
    let steps = steps.filter(|step| tests.tests(plan, step));
    let mut models: Vec<&str> = steps.map(|step| step.model.as_str()).collect();
    models.sort_unstable();
    models
}

/// MG-REQ-0803.4: a run tests what it computes, and what it publishes although an earlier run
/// computed it, and the models it needs are the ones those tests name.
#[test]
fn mg_req_0803_4_a_run_tests_what_it_computes_or_publishes() {
    let Some(lake) = Lake::new("test-plan", &FILES) else {
        return;
    };
    lake.write("code/models/mergus.toml", "");
    lake.write("code/models/gold/sales/mergus.toml", SOLD);
    let (_, plan, tests) = planned(&lake, &BTreeSet::new());
    let customers = BTreeSet::from(["customers".to_owned()]);
    assert_eq!(tested(&plan, &tests), ["customers", "orders", "sold"]);
    assert_eq!(tests.named(&plan), customers);
    assert_eq!(tests.withheld().named(&plan), customers);

    // Every result is in work, and none is published.
    let models = ["customers", "orders", "sold"];
    let available: BTreeSet<String> = models.map(|model| fingerprint(&plan, model)).into();
    let (_, plan, tests) = planned(&lake, &available);
    assert_eq!(tested(&plan, &tests), ["sold"]);
    assert_eq!(tests.named(&plan), customers);
    let withheld = tests.withheld();
    assert_eq!(tested(&plan, &withheld), Vec::<&str>::new());
    assert_eq!(withheld.named(&plan), BTreeSet::new());

    lake.publish("run1", PROD, &[]);
    let (_, plan, tests) = planned(&lake, &available);
    assert_eq!(tested(&plan, &tests), Vec::<&str>::new());
    assert_eq!(tests.named(&plan), BTreeSet::new());

    // The table published holds another result of the same definition.
    let entry = lake.entry(PROD, "sold");
    let id = lake.manifest(PROD).manifest_id;
    let path = root()
        .join("mergus/published/catalog/manifests")
        .join([&id, ".json"].concat());
    let print = fingerprint(&plan, "sold");
    let text = String::from_utf8(lake.files.read(&path).unwrap()).unwrap();
    assert!(text.contains(&print));
    let other = text.replace(&print, &"1".repeat(64));
    lake.files.write(&path, other.as_bytes()).unwrap();
    let (_, plan, tests) = planned(&lake, &available);
    assert_eq!(tested(&plan, &tests), ["sold"]);
    lake.publish("run2", PROD, &[]);
    let now = lake.entry(PROD, "sold");
    assert_eq!(now.physical, entry.physical);
    assert_ne!(now.data_token, entry.data_token);
    assert_eq!(now.fingerprint, Some(print));
}

/// MG-REQ-0803.3: stage 5 tests the results stage 6 does not publish, samples the rows that fail,
/// and says which results it leaves to stage 6.
#[test]
fn mg_req_0803_3_stage_5_tests_what_is_not_published() {
    let Some(lake) = Lake::new("stage-5", &FILES) else {
        return;
    };
    lake.write("code/models/gold/sales/mergus.toml", SOLD);
    // The run whose results are tested.
    let run = Run::begin(&lake.files, work(), "run1", CancelToken::new()).unwrap();
    let (read, plan, tests) = planned(&lake, run.available());
    let adopted = run.adopt(&plan).unwrap();
    let ended = run.execute(&adopted, &cleared(), &mut lake.work(&read));
    assert!(ended.is_ok(), "{ended:?}");
    let mut named = results(&run, &plan);
    let orders = named.remove("orders").unwrap();
    end(run);

    let stage = StageTests::new(lake.ports(), &read, &plan, &tests).unwrap();
    let names = |model| ResultTests::named(&stage, model);
    assert_eq!(names("orders"), BTreeSet::from(["customers".to_owned()]));
    assert_eq!(names("customers"), BTreeSet::new());
    let left = ["customers", "orders", "sold"].map(|model| stage.left(model));
    assert_eq!(left, [false, false, true]);

    let cancel = CancelToken::new();
    let result = |last, later: &BTreeSet<String>| {
        stage.run(&TestedResult {
            model: "orders",
            rows: &orders,
            named: &named,
            later,
            last,
            cancel: &cancel,
            session: None,
        })
    };
    let verdict = result(false, &BTreeSet::new()).unwrap();
    assert_eq!(verdict.blocked.unwrap().code, Some("MG-0804"));
    let sampled = verdict.records.iter().filter_map(|record| match record {
        ResultRecord::FailingRows { rows, .. } => Some(rows.len()),
        ResultRecord::Test(_) => None,
    });
    assert_eq!(sampled.collect::<Vec<_>>(), [2]);
    assert_eq!(verdict.records.len(), 2);
    // The model it names is computed after it: the test waits for the last turn.
    let later = BTreeSet::from(["customers".to_owned()]);
    assert_eq!(result(false, &later).unwrap().records, []);
    assert_eq!(result(true, &later).unwrap().records.len(), 2);
}

/// MG-REQ-0803.3 and MG-REQ-0815.1: a blocked publication samples the rows that fail, its result
/// is of no later plan, and those of the other models are proved.
#[test]
fn mg_req_0803_3_only_the_failed_result_is_discarded() {
    let tests = "[a]\nchecks = { not_null = [\"id\"] }\n[b]\nchecks = { not_null = [\"id\"] }\n";
    let rows = "SELECT NULL::INTEGER AS id FROM range(150)";
    let files = [
        ("code/models/gold/sales/a.sql", rows),
        ("code/models/gold/sales/b.sql", "SELECT 1 AS id"),
        ("code/models/gold/sales/mergus.toml", tests),
    ];
    let Some(lake) = Lake::new("discarded", &files) else {
        return;
    };
    let (published, recorded) = lake.try_publish("run1", PROD, &[]);
    assert_eq!(published.unwrap_err().code(), "MG-0804");
    let expected = [
        "a not_null = \"id\" 150",
        "b not_null = \"id\" 0",
        "a: 100 rows sampled",
    ];
    assert_eq!(recorded, expected);
    assert!(lake.catalog(PROD).latest(PROD).unwrap().is_none());
    let (_, plan, _) = planned(&lake, &BTreeSet::new());
    let found = Run::results(&lake.files, work()).unwrap();
    assert_eq!(found.proved, BTreeSet::from([fingerprint(&plan, "b")]));
    assert_eq!(found.unproved, BTreeSet::new());
}

/// MG-REQ-0804.2: the tests of both stages compare with the time of the run.
#[test]
fn mg_req_0804_2_an_old_table_is_not_fresh() {
    let sql = "SELECT TIMESTAMP '2020-01-01 00:00:00' AS at";
    let files = [
        ("code/models/old.sql", sql),
        ("code/models/gold/sales/a.sql", sql),
        (
            "code/models/mergus.toml",
            "[old]\nchecks = { freshness = { at = \"1 day\" } }\n",
        ),
        (
            "code/models/gold/sales/mergus.toml",
            "[a]\nwarnings = { freshness = { at = \"1 day\" } }\n",
        ),
    ];
    let Some(lake) = Lake::new("fresh", &files) else {
        return;
    };
    let (read, plan, tests) = planned(&lake, &BTreeSet::new());
    let stage = StageTests::new(lake.ports(), &read, &plan, &tests).unwrap();
    let run = Run::begin(&lake.files, root(), "run1", CancelToken::new()).unwrap();
    let adopted = run.adopt(&plan).unwrap().with_tests(&stage);
    let ended = run.execute(&adopted, &cleared(), &mut lake.work(&read));
    assert_eq!(ended.unwrap_err().code(), Some("MG-0804"));
    end(run);
    lake.write("code/models/mergus.toml", "");
    let recorded = lake.publish("run2", PROD, &[]);
    assert_eq!(recorded, ["a freshness.at = \"1 day\" 1"]);
}
