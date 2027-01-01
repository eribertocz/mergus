//! Which results a run tests, where, and what it reports (MG-REQ-0803, MG-REQ-0815).

use std::collections::BTreeSet;

use mergus_contracts::generated::mergus_manifest_v1::QualityStatus;
use mergus_cycle::Run;
use mergus_plan::Plan;
use mergus_ports::{CancelToken, FileSystem};
use mergus_project::ReadProject;
use mergus_publish::{
    ResultRecord, ResultTests, ResultVerdict, RunPublication, StageTests, TestPlan, TestedResult,
    publication_target, publish_run,
};

use super::{Computed, Lake, PROD, results};
use crate::small_project::{cleared, end, fingerprint, root, work};

/// Two intermediates, of which `orders` breaks its `key`, and the gold model `sold`.
const FILES: [(&str, &str); 6] = [
    (
        "code/models/customers.model.yaml",
        "pauta: 1\nname: intermediate.customers\ncode: {duckdb: customers.sql}\n\
         columns: {id: int32}\nkey: [id]\n",
    ),
    ("code/models/customers.sql", "SELECT 1 AS id"),
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
         columns: {customer: int32}\nkey: [customer]\n",
    ),
    (
        "code/models/orders.sql",
        "SELECT unnest([1, 2, 2]) AS customer",
    ),
    (
        "code/models/gold/sales/sold.model.yaml",
        "pauta: 1\nname: gold.sales.sold\ncode: {duckdb: sold.sql}\ncolumns: {customer: int32}\n\
         key: [customer]\n",
    ),
    ("code/models/gold/sales/sold.sql", "SELECT 1 AS customer"),
];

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
/// computed it.
#[test]
fn mg_req_0803_4_a_run_tests_what_it_computes_or_publishes() {
    let Some(lake) = Lake::new("test-plan", &FILES) else {
        return;
    };
    let (_, plan, tests) = planned(&lake, &BTreeSet::new());
    let stored = ["intermediate.customers", "intermediate.orders"];
    let all = ["gold.sales.sold", stored[0], stored[1]];
    assert_eq!(tested(&plan, &tests), all);

    // Every result is in work, where its tests passed, and none is published: only what is
    // published is tested again.
    let models = [
        "intermediate.customers",
        "intermediate.orders",
        "gold.sales.sold",
    ];
    let available: BTreeSet<String> = models.map(|model| fingerprint(&plan, model)).into();
    let (_, plan, tests) = planned(&lake, &available);
    assert_eq!(tested(&plan, &tests), ["gold.sales.sold"]);
    let withheld = tests.withheld();
    assert_eq!(tested(&plan, &withheld), [""; 0]);

    lake.publish("run1", PROD, &["gold.sales.sold"]);
    let (_, plan, tests) = planned(&lake, &available);
    assert_eq!(tested(&plan, &tests), [""; 0]);

    // The table published holds another result of the same definition.
    let entry = lake.entry(PROD, "gold.sales.sold");
    let id = lake.manifest(PROD).manifest_id;
    let path = root()
        .join("mergus/published/catalog/manifests")
        .join([&id, ".json"].concat());
    let print = fingerprint(&plan, "gold.sales.sold");
    let text = String::from_utf8(lake.files.read(&path).unwrap()).unwrap();
    assert!(text.contains(&print));
    let other = text.replace(&print, &"1".repeat(64));
    lake.files.write(&path, other.as_bytes()).unwrap();
    let (_, plan, tests) = planned(&lake, &available);
    assert_eq!(tested(&plan, &tests), ["gold.sales.sold"]);
    lake.publish("run2", PROD, &["gold.sales.sold"]);
    let now = lake.entry(PROD, "gold.sales.sold");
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
    // The run whose results are tested.
    let run = Run::begin(&lake.files, work(), "run1", CancelToken::new()).unwrap();
    let (read, plan, tests) = planned(&lake, run.available());
    let adopted = run.adopt(&plan).unwrap();
    let ended = run.execute(&adopted, &cleared(), &mut lake.work(&read));
    assert!(ended.is_ok(), "{ended:?}");
    let mut named = results(&run, &plan);
    let orders = named.remove("intermediate.orders").unwrap();
    end(run);

    let stage = StageTests::new(lake.ports(), &read, &plan, &tests).unwrap();
    let left = [
        "intermediate.customers",
        "intermediate.orders",
        "gold.sales.sold",
    ]
    .map(|model| stage.left(model));
    assert_eq!(left, [false, false, true]);

    let cancel = CancelToken::new();
    let result = |last, later: &BTreeSet<String>| {
        stage.run(&TestedResult {
            model: "intermediate.orders",
            rows: &orders,
            named: &named,
            later,
            last,
            cancel: &cancel,
            session: None,
        })
    };
    assert_eq!(
        result(true, &BTreeSet::new()).unwrap(),
        ResultVerdict::default()
    );
    let verdict = result(false, &BTreeSet::new()).unwrap();
    assert_eq!(verdict.blocked.unwrap().code, Some("MG-0660"));
    let sampled = verdict.records.iter().filter_map(|record| match record {
        ResultRecord::FailingRows { rows, .. } => Some(rows.len()),
        ResultRecord::Test(_) => None,
    });
    assert_eq!(sampled.collect::<Vec<_>>(), [2]);
    assert_eq!(verdict.records.len(), 3);
}

/// MG-REQ-0803.3 and MG-REQ-0815.1: a blocked publication samples the rows that fail, its result
/// is of no later plan, and those of the other models are proved.
#[test]
fn mg_req_0803_3_only_the_failed_result_is_discarded() {
    let rows = "SELECT NULL::INTEGER AS id FROM range(150)";
    let files = [
        (
            "code/models/gold/sales/a.model.yaml",
            "pauta: 1\nname: gold.sales.a\ncode: {duckdb: a.sql}\n\
             columns: {id: {type: int32, required: true}}\n",
        ),
        ("code/models/gold/sales/a.sql", rows),
        (
            "code/models/gold/sales/b.model.yaml",
            "pauta: 1\nname: gold.sales.b\ncode: {duckdb: b.sql}\n\
             columns: {id: {type: int32, required: true}}\n",
        ),
        ("code/models/gold/sales/b.sql", "SELECT 1 AS id"),
    ];
    let Some(lake) = Lake::new("discarded", &files) else {
        return;
    };
    let (published, recorded) = lake.try_publish("run1", PROD, &[]);
    assert_eq!(published.unwrap_err().code(), "MG-0660");
    let expected = [
        "gold.sales.a id: {required: true} 150",
        "gold.sales.b id: {required: true} 0",
        "gold.sales.a: 100 rows sampled",
    ];
    assert_eq!(recorded, expected);
    assert!(lake.catalog(PROD).latest(PROD).unwrap().is_none());
    let (_, plan, _) = planned(&lake, &BTreeSet::new());
    let found = Run::results(&lake.files, work()).unwrap();
    assert_eq!(
        found.proved,
        BTreeSet::from([fingerprint(&plan, "gold.sales.b")])
    );
    assert_eq!(found.unproved, BTreeSet::new());
}

/// MG-REQ-0808.5: a check that fails names the rows by the key of the declaration, and each column of
/// a result that is written has its profile.
#[test]
fn mg_req_0808_5_a_failed_check_names_rows_by_their_key() {
    let declaration = "pauta: 1\nname: gold.sales.n\ncode: {duckdb: n.sql}\nkey: [id]\n\
                       columns: {id: int32, name: {type: string, required: true}}\n";
    let path = "code/models/gold/sales/n.sql";
    let files = [
        ("code/models/gold/sales/n.model.yaml", declaration),
        (path, "SELECT 4711 AS id, NULL::VARCHAR AS name"),
    ];
    let Some(lake) = Lake::new("by-key", &files) else {
        return;
    };
    let (published, _) = lake.try_publish("run1", PROD, &[]);
    let said = published.unwrap_err().to_string();
    assert!(said.contains("4711"), "{said}");
    lake.write(path, "SELECT 4711 AS id, 'x' AS name");
    lake.publish("run2", PROD, &[]);
    let profiled = lake.profiled.lock().unwrap().clone();
    assert_eq!(profiled, ["gold.sales.n.id", "gold.sales.n.name"]);
}

/// The warning of a folder file compares with the time of the run, and stops nothing.
#[test]
fn mg_req_0391_an_old_table_is_told() {
    let sql = "SELECT TIMESTAMP '2020-01-01 00:00:00' AS at";
    let files = [
        (
            "code/models/gold/sales/a.model.yaml",
            "pauta: 1\nname: gold.sales.a\ncode: {duckdb: a.sql}\n\
             columns: {at: timestamp}\n",
        ),
        ("code/models/gold/sales/a.sql", sql),
        (
            "code/models/gold/sales/mergus.toml",
            "[a]\nwarnings.freshness = { at = \"1 day\" }\n",
        ),
    ];
    let Some(lake) = Lake::new("fresh", &files) else {
        return;
    };
    let recorded = lake.publish("run1", PROD, &[]);
    assert_eq!(recorded, ["gold.sales.a freshness.at = \"1 day\" 1"]);
}

/// MG-REQ-0803.4, MG-REQ-0819.1: a test reads the model that it names, and its warning reaches the
/// models that read the one it tests, but not those that it reads.
#[test]
fn mg_req_0819_1_a_warning_reaches_the_models_downstream() {
    let sold = "pauta: 1\nname: gold.sales.sold\ncode: {duckdb: sold.sql}\n\
                columns: {customer: int32}\n\
                checks:\n  - {type: reference, columns: [customer], severity: warn, \
                to: {table: intermediate.customers, columns: [id]}}\n";
    let seen = "pauta: 1\nname: gold.sales.seen\ncode: {duckdb: seen.sql}\n\
                inputs: {sold: gold.sales.sold}\ncolumns: {customer: int32}\n";
    let mut files = FILES[..2].to_vec();
    files.extend([
        ("code/models/gold/sales/sold.model.yaml", sold),
        ("code/models/gold/sales/sold.sql", "SELECT 7 AS customer"),
        ("code/models/gold/sales/seen.model.yaml", seen),
        ("code/models/gold/sales/seen.sql", "SELECT 1 AS customer"),
    ]);
    let Some(lake) = Lake::new("downstream", &files) else {
        return;
    };
    let recorded = lake.publish("run1", PROD, &[]);
    assert!(
        recorded.iter().any(|line| line.contains("type: reference")),
        "{recorded:?}"
    );
    let quality = |model: &str| lake.entry(PROD, model).quality;
    let (sold, seen) = (quality("gold.sales.sold"), quality("gold.sales.seen"));
    assert_eq!((sold.status, sold.warned), (QualityStatus::Warned, 1));
    assert_eq!((seen.status, seen.warned), (QualityStatus::Warned, 0));
}

/// MG-REQ-0531.2: a result in work that cannot be read stops the publication of a gold model, and
/// nothing asks for that of an intermediate which the store has.
#[test]
fn mg_req_0531_2_only_the_results_of_gold_have_to_be_read() {
    let Some(lake) = Lake::new("unreadable", &FILES) else {
        return;
    };
    let models = ["intermediate.customers", "gold.sales.sold"];
    lake.publish("run1", PROD, &models);
    let publishes = |id: &str, model: &str| {
        let broken = |publication: &RunPublication<'_>, of: &Computed<'_>| {
            let result = &publication.named[model];
            lake.files.write(result, b"not Arrow").unwrap();
            publish_run(publication, &of.read, &of.plan, &of.target)
        };
        let of = (id, PROD);
        lake.after(of, &models, &CancelToken::new(), broken).0
    };
    assert!(publishes("run2", models[0]).unwrap().is_some());
    assert!(publishes("run3", models[1]).is_err());
}
