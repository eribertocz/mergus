//! Step 1 of stage 6: the tests of the candidates run before the commit (MG-REQ-0811), a
//! failing check blocks and one that warns publishes (MG-REQ-0803), and a blocked
//! publication explains itself (MG-REQ-0816).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_contracts::generated::mergus_manifest_v1::QualityStatus;
use mergus_plan::StepFailure;
use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, FileSystem, SqlText};
use mergus_project::{ModelOptions, read_declarations};
use mergus_publish::{PublishError, TableTests, test_candidates};
use mergus_quality::{CheckEntry, Examples, Gate, Relation, TestResult, read_checks};
use mergus_sim::SimFileSystem;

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

/// What identifies a row of `a`.
const KEY: &str = "key: [id]\n";

/// The check of the large amounts of `a`, which blocks, and the one that warns.
const LARGE: &str = "{type: range, column: amount, max: 100}";
const LARGE_WARNS: &str = "{type: range, column: amount, max: 100, severity: warn}";

/// A query that DuckDB prepares and cannot compute.
const BAD: &str = "SELECT *\nFROM result\nWHERE CAST(status AS BIGINT) > 0";

/// An in-memory DuckDB with the candidate of `a`.
fn connection() -> Box<dyn DatabaseConnection> {
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("quality-cache");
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

/// The checks of `a` with `more` in its declaration, as a project has them, and its key. The code
/// of a query is `bad.sql`.
pub(super) fn entries(more: &str) -> (Vec<CheckEntry>, Vec<String>) {
    let declaration = format!(
        "pauta: 1\nname: gold.a\ncode: {{duckdb: a.sql}}\n\
         columns: {{id: int64, status: string, amount: int64}}\n{more}"
    );
    let files = SimFileSystem::new();
    let root = Path::new("/shop");
    files.create_dir_all(root).unwrap();
    for (name, text) in [
        ("a.model.yaml", declaration.as_str()),
        ("a.sql", "SELECT 1"),
        ("bad.sql", BAD),
    ] {
        files.write(&root.join(name), text.as_bytes()).unwrap();
    }
    let (read, faults) = read_declarations(&files, root, "", &[""]).unwrap();
    assert!(faults.is_empty(), "{faults:?}");
    let options = ModelOptions {
        name: "a".to_owned(),
        path: "a.sql".to_owned(),
        options: BTreeMap::new(),
    };
    let key = read[0].key.clone().unwrap_or_default();
    (read_checks(&read[0], &options).unwrap(), key)
}

/// Runs the checks of `more` on the candidate of `a`, and reports each result.
fn gate(more: &str) -> (Gate, Vec<TestResult>) {
    let (gate, reported) = tested(more, false);
    (gate.unwrap(), reported)
}

/// As [`gate`], with the failure of the checks that cannot run; `personal` when `a` has personal
/// data.
fn tested(more: &str, personal: bool) -> (Result<Gate, StepFailure>, Vec<TestResult>) {
    let (checks, key) = entries(more);
    let name = ["candidate_a".to_owned()];
    let columns = ["id", "status", "amount"].map(str::to_owned);
    let references = BTreeMap::new();
    let table = TableTests {
        model: "a",
        relation: Relation {
            name: &name,
            columns: &columns,
            references: &references,
        },
        checks: &checks,
        key: &key,
        personal,
        published_rows: None,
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
    let (gate, reported) = gate("checks: [{type: allowed, column: id, values: [1, 2, 5]}]\n");
    assert_eq!(reported.len(), 1);
    assert_eq!(reported[0].failing_rows, 2);
    world.checks.gate = gate;
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert_eq!(error.step(), Some(mergus_publish::PublicationStep::Tests));
    assert_eq!(world.log.entries()[before..], ["tests"]);
    assert_eq!(world.latest().as_ref(), Some(&first.manifest_id));
}

/// A failing check blocks the whole run with the rule of Pauta that it breaks, whose code exits
/// with 2; one that only warns publishes, and its table carries the warning.
#[test]
fn mg_req_0803_block_default_warn_publishes() {
    let mut world = World::new();
    world.checks.gate = gate(&format!("{KEY}checks: [{LARGE}]\n")).0;
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    let PublishError::Check { failure, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!(failure.rule.as_deref(), Some("T209"));
    assert_eq!(error.code(), "MG-0660");
    assert!(!world.log.entries().contains(&"commit".to_owned()));
    assert_eq!(world.latest(), None);

    let mut world = World::new();
    let (gate, reported) = gate(&format!(
        "checks: [{{type: rows, min: 1}}, {LARGE_WARNS}]\n"
    ));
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

/// A query that DuckDB cannot compute breaks `T202` at its file and its line, never as a failed
/// check, whether it blocks or warns; of personal data, without what DuckDB says. The other checks
/// of the table are not what failed.
#[test]
fn mg_req_0808_1_a_query_that_cannot_be_computed_breaks_t202() {
    for (severity, personal) in [("error", false), ("warn", false), ("error", true)] {
        let bad = format!(
            "checks:\n  - {LARGE}\n  - {{type: query, name: bad, severity: {severity}, \
             code: {{duckdb: bad.sql}}}}\n"
        );
        let (gate, reported) = tested(&bad, personal);
        let failure = gate.unwrap_err();
        assert!(reported.is_empty(), "not a failed check: {reported:?}");
        assert_eq!(failure.code, Some("MG-0661"), "{failure:?}");
        assert_eq!(failure.rule.as_deref(), Some("T202"));
        assert_eq!(failure.name, "a");
        let message = failure.message.to_string();
        assert!(message.contains("`bad.sql`"), "{message}");
        for part in ["Conversion Error: ", "'open'"] {
            assert_eq!(message.contains(part), !personal, "{message}");
        }
    }
}

/// The message names the check by its text in the declaration, the model, the failing and total row
/// counts, up to three example keys and the manifest that stays visible.
#[test]
fn mg_req_0816_failure_message_contents() {
    let mut world = World::new();
    let first = world.publish(vec![written("a"), written("b")]).unwrap();
    world.checks.gate = gate(&format!("{KEY}checks: [{LARGE}]\n")).0;
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    let PublishError::Check { failure, .. } = error else {
        panic!("{error}");
    };
    assert_eq!(failure.code, Some("MG-0660"));
    assert_eq!(failure.name, "a");
    assert_eq!(
        failure.message,
        format!(
            "T209: check `{LARGE}` of `a` failed on 4 of 5 rows; example keys: 2, 3, 4\n\
             nothing was published: manifest `{}` stays visible",
            first.manifest_id.as_str()
        )
    );

    let mut world = World::new();
    world.checks.gate = gate("key: [status]\n").0;
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    let message = error.to_string();
    assert!(
        message.ends_with(
            "T206: check `status: {required: true}` of `a` failed on 2 of 5 rows; \
             example keys: NULL\n\
             nothing was published: no version was published before"
        ),
        "{message}"
    );
}

/// MG-REQ-0816.1, MG-REQ-0816.3: what names the bad rows of each kind of check, and no value of a
/// table with personal data.
#[test]
fn mg_req_0816_1_what_names_the_bad_rows() {
    let said = |more: &str, personal: bool| {
        let message = tested(more, personal).0.unwrap().message(None).unwrap();
        message.to_string().lines().next().unwrap().to_owned()
    };
    let large = format!("checks: [{LARGE}]\n");
    let bad = format!("T209: check `{LARGE}` of `a` failed on 4 of 5 rows");
    assert_eq!(said(&large, false), format!("{bad}; the model has no key"));
    assert_eq!(said(&format!("{KEY}{large}"), true), bad);
    assert_eq!(
        said("checks: [{type: rows, max: 4}]\n", false),
        "T209: check `{type: rows, max: 4}` of `a` failed: the check judges the whole table"
    );
}

/// A key of several columns reads `(a, b)`, a null part `NULL`, and a check with no failing
/// row shows no key.
#[test]
fn mg_req_0816_example_keys_of_a_composite_key() {
    let more = format!("key: [status, id]\nchecks: [{LARGE}]\n");
    let gate = gate(&more).0;
    let keys = gate.results().iter().map(|result| result.examples.clone());
    let keys: Vec<Examples> = keys.collect();
    let named = |keys: &[&str]| Examples::Keys(keys.iter().map(|&it| it.to_owned()).collect());
    let empty = named(&["(NULL, 3)", "(NULL, 4)"]);
    let large = named(&["(open, 2)", "(open, 5)", "(NULL, 3)"]);
    assert_eq!(keys, [named(&[]), named(&[]), empty, large]);
}
