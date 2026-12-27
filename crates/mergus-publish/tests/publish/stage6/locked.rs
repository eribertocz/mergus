//! MG-REQ-0134.1: a test query the locked session of the tests refuses fails the run with
//! `MG-0103`, naming the model and the kind of access, never as a failed test and never with
//! DuckDB's text.

use std::collections::BTreeMap;

use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_ports::{Database, DatabaseLocation, SessionLock};
use mergus_project::Origin;
use mergus_publish::{TableTests, test_candidates};
use mergus_quality::{CheckContext, CheckEntry, Relation, Scope, parse_check};

#[test]
fn mg_req_0134_refused_test_query_fails_the_run() {
    let cache = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("locked-cache");
    let mut connection = RealDatabase::new(&cache)
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    connection.lock(&SessionLock::default()).unwrap();

    let parser = RealSqlParser::new();
    let models = ["a".to_owned()].into();
    let context = CheckContext {
        parser: &parser,
        models: &models,
    };
    let text = "not_null(id)";
    let checks = [CheckEntry {
        text: text.to_owned(),
        check: parse_check(text, &context).unwrap().unwrap(),
        origin: Origin::Default,
    }];
    // The checks of a project reach no file, so the candidate's name is made one: DuckDB
    // reads a name ending in `.csv` as a file.
    let name = ["/etc/hosts.csv".to_owned()];
    let columns = ["id".to_owned()];
    let references = BTreeMap::new();
    let table = TableTests {
        model: "a",
        relation: Relation {
            name: &name,
            columns: &columns,
            references: &references,
        },
        checks: &checks,
        scope: Scope::Full,
        key: &[],
        published_rows: None,
    };
    let mut reported = Vec::new();
    let failure = test_candidates(connection.as_mut(), &[table], 0, &mut |result| {
        reported.push(result.clone());
    })
    .unwrap_err();
    assert!(reported.is_empty(), "not a failed test: {reported:?}");
    assert_eq!(failure.code, Some("MG-0103"), "{failure:?}");
    assert_eq!(failure.name, "a");
    assert!(
        failure.message.to_string().contains("model `a`"),
        "{}",
        failure.message
    );
    assert!(
        failure.message.to_string().contains("a file"),
        "{}",
        failure.message
    );
    assert!(
        !failure.message.to_string().contains("hosts"),
        "{}",
        failure.message
    );
    assert!(
        !failure.message.to_string().contains("Error:"),
        "{}",
        failure.message
    );
}
