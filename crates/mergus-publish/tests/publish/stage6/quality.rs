//! Step 1 of stage 6: the tests of the candidates run before the commit (MG-REQ-0811), a
//! failing test blocks by default and a `warn` one publishes (MG-REQ-0803), and a blocked
//! publication explains itself (MG-REQ-0816).

use std::collections::BTreeMap;

use mergus_contracts::generated::mergus_manifest_v1::QualityStatus;
use mergus_plan::StepFailure;
use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, SqlText};
use mergus_project::Origin;
use mergus_publish::{PublishError, TableTests, test_candidates};
use mergus_quality::{
    CheckContext, CheckEntry, Examples, Gate, Relation, Scope, TestResult, parse_check,
};

use super::World;
use super::fixture::written;

/// The candidate of `a`: rows 3 and 4 have no `status`, and 4 rows have an `amount` above
/// 100.
const SETUP: &str = "
CREATE TABLE candidate_a (id BIGINT, status VARCHAR, amount BIGINT);
INSERT INTO candidate_a VALUES (1, 'open', 5), (3, NULL, 500), (4, NULL, 600), (2, 'open', 700),
    (5, 'open', 800);
";

/// A run start time, in microseconds since 1970-01-01 00:00:00 UTC.
const RUN_TIME: i64 = 1_795_950_000_000_000;

/// An in-memory DuckDB with the candidate of `a`.
fn connection() -> Box<dyn DatabaseConnection> {
    let cache = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("quality-cache");
    let mut connection = RealDatabase::new(&cache)
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    for statement in SETUP.split(';').filter(|text| !text.trim().is_empty()) {
        connection
            .execute(&SqlText::external(statement), &[])
            .unwrap();
    }
    connection
}

/// The entries of `checks`, parsed with DuckDB's parser.
fn entries(checks: &[&str]) -> Vec<CheckEntry> {
    let parser = RealSqlParser::new();
    let models = ["a".to_owned()].into();
    let context = CheckContext {
        parser: &parser,
        models: &models,
    };
    checks
        .iter()
        .map(|text| CheckEntry {
            text: (*text).to_owned(),
            check: parse_check(text, &context).unwrap().unwrap(),
            origin: Origin::Default,
        })
        .collect()
}

/// Runs `checks` on the candidate of `a`, keyed by `id`, and reports each result.
fn gate(checks: &[&str]) -> (Gate, Vec<TestResult>) {
    gate_of(checks, &["id"], None)
}

/// Runs `checks` on the candidate of `a` with the `key` option `key` and the published row
/// count `published_rows`, and reports each result.
fn gate_of(checks: &[&str], key: &[&str], published_rows: Option<i64>) -> (Gate, Vec<TestResult>) {
    let (gate, reported) = tested(checks, key, published_rows);
    (gate.unwrap(), reported)
}

/// As [`gate_of`], with the failure of the tests that cannot run.
fn tested(
    checks: &[&str],
    key: &[&str],
    published_rows: Option<i64>,
) -> (Result<Gate, StepFailure>, Vec<TestResult>) {
    let checks = entries(checks);
    let name = ["candidate_a".to_owned()];
    let columns = ["id", "status", "amount"].map(str::to_owned);
    let references = BTreeMap::new();
    let key: Vec<String> = key.iter().map(|column| (*column).to_owned()).collect();
    let table = TableTests {
        model: "a",
        relation: Relation {
            name: &name,
            columns: &columns,
            references: &references,
        },
        checks: &checks,
        scope: Scope::Full,
        key: &key,
        published_rows,
    };
    let mut reported = Vec::new();
    let mut connection = connection();
    let gate = test_candidates(connection.as_mut(), &[table], RUN_TIME, &mut |result| {
        reported.push(result.clone());
    });
    (gate, reported)
}

/// The tests run in step 1, on candidates, before anything is written to gold: a failing
/// version is never committed and the previous publication stays visible.
#[test]
fn mg_req_0811_tests_before_commit() {
    let mut world = World::new();
    let first = world.publish(vec![written("a"), written("b")]).unwrap();
    let before = world.log.entries().len();
    let (gate, reported) = gate(&["not_null(status)"]);
    assert_eq!(reported.len(), 1);
    assert_eq!(reported[0].failing_rows, 2);
    world.checks.gate = gate;
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert_eq!(error.step(), Some(mergus_publish::PublicationStep::Tests));
    assert_eq!(world.log.entries()[before..], ["tests"]);
    assert_eq!(world.latest().as_ref(), Some(&first.manifest_id));
}

/// A failing test without prefix or with `block` blocks the whole run with `MG-0804`, whose
/// exit code is 2; a failing `warn` test publishes and its table carries the warning.
#[test]
fn mg_req_0803_block_default_warn_publishes() {
    for check in ["range(amount, max=100)", "block range(amount, max=100)"] {
        let mut world = World::new();
        world.checks.gate = gate(&["not_null(id)", check]).0;
        let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
        assert!(matches!(error, PublishError::Check { .. }), "{check}");
        assert_eq!(error.code(), "MG-0804", "{check}");
        assert!(!world.log.entries().contains(&"commit".to_owned()));
        assert_eq!(world.latest(), None, "{check}");
    }

    let mut world = World::new();
    let (gate, reported) = gate(&["not_null(id)", "warn range(amount, max=100)"]);
    let statuses: Vec<_> = reported.iter().map(|r| r.outcome().as_str()).collect();
    assert_eq!(statuses, ["passed", "warned"]);
    world.checks.gate = gate;
    let published = world.publish(vec![written("a"), written("b")]).unwrap();
    let manifest = world.manifest(&published.manifest_id);
    let quality = |name: &str| {
        manifest
            .tables
            .iter()
            .find(|table| table.name == name)
            .map(|table| table.quality.clone())
            .unwrap()
    };
    let a = quality("a");
    assert_eq!(a.status, QualityStatus::Warned);
    assert_eq!((a.passed, a.warned, a.failed), (1, 1, 0));
    assert_eq!(quality("b").status, QualityStatus::Passed);
}

/// A test DuckDB cannot compute is the error `MG-0808`, never a failed test: it names the
/// model and carries DuckDB's message, whether the test blocks or warns (MG-REQ-0806.9). The
/// tests end in step 1, before the commit, so nothing is published.
#[test]
fn mg_req_0806_a_test_that_cannot_be_computed_is_mg_0808() {
    for check in [
        "expr('CAST(status AS BIGINT) > 0')",
        "warn expr('CAST(status AS BIGINT) > 0')",
    ] {
        let (gate, reported) = tested(&[check], &["id"], None);
        let failure = gate.unwrap_err();
        assert!(reported.is_empty(), "not a failed test: {reported:?}");
        assert_eq!(failure.code, Some("MG-0808"), "{check}: {failure:?}");
        assert_eq!(failure.name, "a");
        for part in ["model `a`", "Conversion Error: ", "'open'"] {
            assert!(
                failure.message.to_string().contains(part),
                "{}",
                failure.message
            );
        }
    }
}

/// The message names the test, the model, the failing and total row counts, up to three
/// example keys and the manifest that stays visible.
#[test]
fn mg_req_0816_failure_message_contents() {
    let mut world = World::new();
    let first = world.publish(vec![written("a"), written("b")]).unwrap();
    world.checks.gate = gate(&["warn not_null(status)", "range(amount, max=100)"]).0;
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    let PublishError::Check { failure, .. } = error else {
        panic!("{error}");
    };
    assert_eq!(failure.code, Some("MG-0804"));
    assert_eq!(failure.name, "a");
    assert_eq!(
        failure.message,
        format!(
            "test `range(amount, max=100)` of `a` failed on 4 of 5 rows; example keys: 2, 3, 4\n\
             nothing was published: manifest `{}` stays visible",
            first.manifest_id.as_str()
        )
    );

    let mut world = World::new();
    world.checks.gate = gate(&["not_null(status)"]).0;
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert!(error.to_string().ends_with(
        "test `not_null(status)` of `a` failed on 2 of 5 rows; example keys: 3, 4\n\
         nothing was published: no version was published before"
    ));

    // MG-REQ-0816.1. A model without a `key` option is named by its first `unique` test,
    // and one with neither has no key.
    let cases = [
        (
            gate_of(&["warn unique(status)", "not_null(status)"], &[], None).0,
            "test `not_null(status)` of `a` failed on 2 of 5 rows; example keys: NULL\n",
        ),
        (
            gate_of(&["not_null(status)"], &[], None).0,
            "test `not_null(status)` of `a` failed on 2 of 5 rows; the model has no key\n",
        ),
        // MG-REQ-0816.3. A test that judges the whole table prints no row counts and no keys.
        (
            gate_of(&["row_count_change(max=10%)"], &["id"], Some(100)).0,
            "test `row_count_change(max=10%)` of `a` failed: the test judges the whole table\n",
        ),
    ];
    for (gate, expected) in cases {
        let message = gate.message(None).unwrap();
        assert!(message.to_string().starts_with(expected), "{message}");
    }
}

/// A key of several columns reads `(a, b)`, a null part `NULL`, and a test with no failing
/// row shows no key.
#[test]
fn mg_req_0816_example_keys_of_a_composite_key() {
    let checks = entries(&["range(amount, max=100)", "not_null(id)"]);
    let name = ["candidate_a".to_owned()];
    let columns = ["id", "status", "amount"].map(str::to_owned);
    let references = BTreeMap::new();
    let key = ["status".to_owned(), "id".to_owned()];
    let table = TableTests {
        model: "a",
        relation: Relation {
            name: &name,
            columns: &columns,
            references: &references,
        },
        checks: &checks,
        scope: Scope::Full,
        key: &key,
        published_rows: None,
    };
    let mut connection = connection();
    let gate = test_candidates(connection.as_mut(), &[table], RUN_TIME, &mut |_| {}).unwrap();
    let keys: Vec<_> = gate
        .results()
        .iter()
        .map(|result| result.examples.clone())
        .collect();
    assert_eq!(
        keys,
        [
            Examples::Keys(
                ["(open, 2)", "(open, 5)", "(NULL, 3)"]
                    .map(str::to_owned)
                    .to_vec()
            ),
            Examples::Keys(Vec::new())
        ]
    );
}
