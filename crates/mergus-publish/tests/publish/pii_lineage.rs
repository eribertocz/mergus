//! MG-REQ-1035, MG-REQ-1036 and MG-REQ-1037 against DuckDB itself: each query runs on tables
//! whose labelled columns hold a mark, and every output column in which the mark arrives must
//! be labelled and stop the gold gate, under the name it is stored with. Each query is tested
//! alone and through a common table expression, a subquery, a join and an upstream model.

#![cfg(test)]

#[path = "../../../mergus-plan/tests/plan/lineage/queries.rs"]
mod queries;

use std::collections::{BTreeMap, BTreeSet};

use arrow::util::display::array_value_to_string;
use mergus_plan::stored_names;
use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, SqlText};
use mergus_project::{ConfigFile, ModelOptions, Publication, Source};
use mergus_publish::{PiiModel, ProjectPii};
use queries::{FOLLOWED, OPAQUE};
use serde_json::json;

/// What the labelled columns hold.
const MARK: &str = "marked";

/// `runs` has the labelled columns `run_id` and `detail`; `sites` has a `run_id` that is not, and
/// so has the table without a schema that is also named `erp__runs`.
const TABLES: [&str; 7] = [
    "CREATE SCHEMA raw",
    "CREATE TABLE raw.erp__runs (id BIGINT, run_id VARCHAR, site VARCHAR, detail STRUCT(host VARCHAR))",
    "INSERT INTO raw.erp__runs VALUES (1, 'marked', 'here', {'host': 'marked'})",
    "CREATE TABLE raw.erp__sites (id BIGINT, run_id VARCHAR, contact VARCHAR)",
    "INSERT INTO raw.erp__sites VALUES (1, 'plain', 'desk')",
    "CREATE TABLE erp__runs (id BIGINT, run_id VARCHAR)",
    "INSERT INTO erp__runs VALUES (1, 'plain')",
];

/// The labelled output columns a query must have.
#[derive(Clone, Copy)]
enum Labelled {
    /// Exactly these.
    Only(&'static [&'static str]),
    /// Every one: the parse does not say where a column comes from (MG-REQ-1035.3).
    Every,
}

use Labelled::{Every, Only};

/// The queries that pass the columns of `{query}` on.
const THROUGH: [&str; 4] = [
    "{query}",
    "WITH _q AS ({query}) SELECT * FROM _q",
    "SELECT s.* FROM ({query}) AS s",
    "SELECT j.* FROM ({query}) AS j JOIN raw.erp__sites AS o ON true",
];

/// The queries that read all the columns of `{query}`.
const OVER_ALL: [&str; 2] = [
    "SELECT a.*, b.* FROM ({query}) a, ({query}) b",
    "SELECT * FROM (SELECT * FROM raw.erp__sites, ({query}))",
];

/// The queries that read the column `{name}` of `{query}`.
const OVER_ONE: [&str; 7] = [
    "SELECT \"{name}\" AS k FROM ({query})",
    "SELECT z.\"{name}\" AS k FROM ({query}) z",
    "SELECT \"{name}\" AS k FROM ({query}) \"{name}\"",
    "SELECT x.k FROM ({query}) z, (SELECT z.\"{name}\" AS k FROM raw.erp__sites) x",
    "SELECT * RENAME (\"{name}\" AS k) FROM ({query})",
    "SELECT * FROM (SELECT 1 AS \"{name}\", * FROM ({query}))",
    "SELECT \"{name}_1\" AS k FROM (SELECT 1 AS \"{name}\", * FROM ({query}))",
];

/// The query that reads the other columns of `{query}`.
const OVER_OTHERS: &str = "SELECT * EXCLUDE (\"{name}\") FROM ({query})";

/// A source `erp` whose table `runs` allows `run_id` and `detail`, which are personal.
fn source() -> Source {
    let value = json!({ "kind": "database", "engine": "duckdb", "pii": {
        "runs.run_id": { "allow": true, "reason": "a test" },
        "runs.detail": { "allow": true, "reason": "a test" },
    }});
    Source {
        name: "erp".to_owned(),
        file: ConfigFile {
            path: "sources/erp.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

fn options(name: &str, publication: Publication) -> ModelOptions {
    ModelOptions {
        name: name.to_owned(),
        path: format!("models/{name}.sql"),
        publication,
        options: BTreeMap::new(),
    }
}

/// The columns of `query` under their stored names (MG-REQ-0639), and those that hold the mark.
fn run(session: &mut dyn DatabaseConnection, query: &str) -> (Vec<String>, BTreeSet<String>) {
    let batches = session
        .query_arrow(&SqlText::external(query), &[])
        .unwrap_or_else(|error| panic!("{query}: {error}"));
    let schema = batches[0].schema();
    let names: Vec<&String> = schema.fields().iter().map(|field| field.name()).collect();
    let names = stored_names(&names);
    let mut marked = BTreeSet::new();
    for batch in &batches {
        for (name, column) in names.iter().zip(batch.columns()) {
            for row in 0..batch.num_rows() {
                if array_value_to_string(column, row).unwrap().contains(MARK) {
                    marked.insert(name.to_lowercase());
                }
            }
        }
    }
    (names, marked)
}

/// A session with [`TABLES`], and a parser.
fn session() -> (Box<dyn DatabaseConnection>, RealSqlParser) {
    let database = RealDatabase::new(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")));
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    for table in TABLES {
        session.execute(&SqlText::external(table), &[]).unwrap();
    }
    (session, RealSqlParser::new())
}

/// What the gold model `gold` shows.
#[derive(Debug)]
struct Seen {
    /// Its columns, under their stored names, lowercase.
    names: BTreeSet<String>,
    /// Those that hold the mark.
    marked: BTreeSet<String>,
    /// Those the manifest lists.
    labelled: BTreeSet<String>,
    /// The messages of the gate.
    gate: Vec<String>,
}

/// Runs and labels the gold model whose query is `query`, alone or over the model `stg`, whose
/// query is `upstream`.
fn labels(
    (session, parser): (&mut dyn DatabaseConnection, &RealSqlParser),
    (query, upstream): (&str, Option<&str>),
) -> Seen {
    let raw = ["raw.erp__runs", "raw.erp__sites", "erp__runs"].map(str::to_owned);
    let stg = ["stg".to_owned()];
    let models = [
        options("stg", Publication::Intermediate),
        options(
            "gold",
            Publication::Gold {
                schema: "crm".to_owned(),
                table: "gold".to_owned(),
            },
        ),
    ];
    let mut columns = BTreeMap::new();
    let mut project = Vec::new();
    if let Some(upstream) = upstream {
        columns.insert("stg".to_owned(), run(session, upstream).0);
        project.push(PiiModel {
            options: &models[0],
            code: upstream,
            inputs: &raw,
        });
        let create = "CREATE OR REPLACE TABLE stg AS {query}".replace("{query}", upstream);
        session.execute(&SqlText::external(create), &[]).unwrap();
    }
    project.push(PiiModel {
        options: &models[1],
        code: query,
        inputs: if upstream.is_some() { &stg } else { &raw },
    });
    let (names, marked) = run(session, query);
    columns.insert("gold".to_owned(), names.clone());
    let project = |columns| ProjectPii::of(&project, &[source()], parser, columns).unwrap();
    let pii = project(&columns).unwrap();
    let member = pii.member("gold", &names).unwrap_or_default();
    let labelled = member.iter().map(|it| it.column.to_lowercase()).collect();
    // Stage 4 knows no column that stage 5 computes.
    let mut gate = project(&BTreeMap::new()).unwrap().gold_gate();
    gate.extend(pii.stage6_errors(&columns).1);
    Seen {
        names: names.iter().map(|name| name.to_lowercase()).collect(),
        marked,
        labelled,
        gate: gate
            .into_iter()
            .map(|error| error.message.to_string())
            .collect(),
    }
}

/// Checks the gold model of `queries`, as [`labels`] takes them; what is wrong, if anything.
fn check(
    session: (&mut dyn DatabaseConnection, &RealSqlParser),
    queries: (&str, Option<&str>),
    expected: Labelled,
) -> Result<(), String> {
    let seen = labels(session, queries);
    let expected: BTreeSet<String> = match expected {
        Only(columns) => columns.iter().map(|column| (*column).to_owned()).collect(),
        Every => seen.names.clone(),
    };
    let fine = seen.labelled == expected
        && seen.marked.is_subset(&expected)
        && seen.gate.len() == expected.len();
    fine.then_some(())
        .ok_or_else(|| format!("{queries:?}\n  {seen:?}, expected {expected:?}"))
}

/// The queries that read `query`, whose columns are `names`, column by column.
fn over(query: &str, names: &[String]) -> Vec<String> {
    let of = |form: &str, name: &str| form.replace("{name}", name).replace("{query}", query);
    let mut queries = OVER_ALL.map(|form| of(form, "")).to_vec();
    for name in names {
        queries.extend(OVER_ONE.map(|form| of(form, name)));
        if names.len() > 1 {
            queries.push(of(OVER_OTHERS, name));
        }
    }
    queries
}

/// Checks `cases`, each alone and through every form of [`through`] and an upstream model.
fn check_all(cases: impl IntoIterator<Item = (&'static str, Labelled)>) {
    let (mut session, parser) = session();
    let mut wrong = Vec::new();
    for (query, expected) in cases {
        for form in THROUGH {
            let form = form.replace("{query}", query);
            wrong.extend(check((&mut *session, &parser), (&form, None), expected).err());
        }
        let over = ("SELECT * FROM stg", Some(query));
        wrong.extend(check((&mut *session, &parser), over, expected).err());
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn mg_req_1035_what_the_parse_does_not_follow_takes_every_label() {
    check_all(OPAQUE.iter().map(|query| (*query, Every)));
}

#[test]
fn mg_req_1035_what_the_parse_follows_takes_the_labels_it_reads() {
    check_all(
        FOLLOWED
            .iter()
            .map(|(query, labelled)| (*query, Only(labelled))),
    );
}

/// Whatever reads a query, no column that holds the mark is without a label.
#[test]
fn mg_req_1035_no_marked_column_is_without_a_label() {
    let (mut session, parser) = session();
    let mut wrong = Vec::new();
    let followed = FOLLOWED.iter().map(|(query, _)| query);
    for query in OPAQUE.iter().chain(followed) {
        let names = run(&mut *session, query).0;
        for query in over(query, &names) {
            let seen = labels((&mut *session, &parser), (&query, None));
            if !seen.marked.is_subset(&seen.labelled) || seen.gate.len() != seen.labelled.len() {
                wrong.push(format!("{query}\n  {seen:?}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
