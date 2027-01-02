//! Tests of the rows that an example writes: DuckDB reads each value as its type, gives it back as
//! one text, and two rows are compared and shown (MG-REQ-0660).

use std::path::Path;

use arrow::array::AsArray as _;
use mergus_ports::real::RealDatabase;
use mergus_ports::{Database as _, DatabaseConnection, DatabaseLocation, sql};
use mergus_project::{Column, Declaration, Difference, Literal, Row, difference, row_query};

use super::declared;

/// The declaration of a model with the column `v` of `data_type` and the examples `rows`, each the
/// rows that it expects.
#[cfg(test)]
fn model(data_type: &str, rows: &[&str]) -> Declaration {
    let examples = rows
        .iter()
        .enumerate()
        .map(|(at, rows)| format!("  - {{name: e{at}, given: {{o: {rows}}}, expect: {rows}}}\n"));
    let examples: String = examples.collect();
    let text = format!(
        "pauta: 1\nname: gold.t\ninputs: {{o: raw.orders}}\ncode: {{duckdb: t.sql}}\n\
         columns: {{v: {data_type}}}\nexamples:\n{examples}"
    );
    let loaded =
        format!("pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {{v: {data_type}}}\n");
    let (declarations, faults) = declared(&[
        ("code/sources/orders.model.yaml", &loaded),
        ("code/models/t.model.yaml", &text),
        ("code/models/t.sql", "SELECT v FROM o"),
    ]);
    assert_eq!(faults, [], "{data_type}: {rows:?}");
    let model = declarations.into_iter().find(|it| it.name == "gold.t");
    model.unwrap()
}

/// The rows of the query `rows` with `columns`, as DuckDB gives them.
#[cfg(test)]
fn given(session: &mut dyn DatabaseConnection, columns: &[Column], rows: Literal) -> Vec<Row> {
    let query = row_query(columns.iter(), &sql!("({rows})", rows = rows.sql));
    let batches = session.query_arrow(&query, &rows.values).unwrap();
    let texts = batches.iter().flat_map(|batch| {
        let texts = batch.column(0).as_string::<i32>();
        texts.iter().map(|text| text.unwrap().to_owned())
    });
    texts.map(|text| Row::read(&text).unwrap()).collect()
}

/// How the rows `two` differ from the rows `one` of a column of `data_type`.
#[cfg(test)]
fn compared(
    session: &mut dyn DatabaseConnection,
    data_type: &str,
    [one, two]: [&str; 2],
) -> Difference {
    let model = model(data_type, &[one, two]);
    let [expected, came] = &model.examples[..] else {
        panic!("{data_type}");
    };
    let expected = expected.expected(model.columns.iter());
    let expected = given(session, &model.columns, expected);
    let came = given(session, &model.columns, came.given("o", &model.columns));
    difference(model.columns.iter(), &expected, &came)
}

/// A session of DuckDB.
#[cfg(test)]
fn session() -> Box<dyn DatabaseConnection> {
    let database = RealDatabase::new(Path::new(env!("CARGO_TARGET_TMPDIR")));
    database.connect(&DatabaseLocation::InMemory).unwrap()
}

/// Two values of each type that are the same, whatever the way they are written.
#[test]
fn mg_req_0660_1_the_same_value_is_the_same_in_each_type() {
    let mut session = session();
    for (data_type, one, two) in [
        ("boolean", "true", "true"),
        ("int64", "9223372036854775807", "9223372036854775807"),
        ("float64", "1.5", "1.5000000001"),
        ("float64", "-1.5", "-1.5000000001"),
        ("float64", "1000000000.0", "999999999.0"),
        ("float64", "0.0", "-0.0"),
        ("float64", "\"NaN\"", "\"NaN\""),
        ("float64", "\"-Infinity\"", "\"-Infinity\""),
        ("float32", "1.5", "1.5000005"),
        ("\"decimal(10,2)\"", "3.5", "3.50"),
        ("binary", "\"CAFE\"", "\"cafe\""),
        (
            "timestamptz",
            "\"2026-01-01T05:00:00+05:00\"",
            "\"2026-01-01T00:00:00Z\"",
        ),
        ("json", "{a: 1, b: [1, {c: 2}]}", "{b: [1.0, {c: 2}], a: 1}"),
        ("json", "null", "null"),
        ("json", "text", "\"text\""),
        ("{list: float64}", "[1.0, null]", "[1.0000000001, null]"),
        ("{struct: {a: float64}}", "{a: 1.0}", "{a: 1.0000000001}"),
        (
            "{struct: {a: int64, b: string}}",
            "{a: 1}",
            "{b: null, a: 1}",
        ),
        (
            "{map: {key: string, value: float64}}",
            "{x: 1.0, y: 2.0}",
            "{y: 2.0000000001, x: 1.0}",
        ),
    ] {
        let rows = [one, two].map(|value| format!("[{{v: {value}}}]"));
        let found = compared(&mut *session, data_type, [&rows[0], &rows[1]]);
        assert_eq!(found, Difference::default(), "{data_type}: {one} and {two}");
    }
}

// size: one table with a value of every type and how each is shown
/// Two values of each type that are not the same, and how a message shows each one.
#[test]
fn mg_req_0660_1_another_value_is_shown_as_an_example_writes_it() {
    let mut session = session();
    let mut wrong = Vec::new();
    for (data_type, one, two) in [
        ("boolean", "true", "false"),
        ("int64", "9223372036854775807", "9223372036854775806"),
        ("float64", "1.5", "1.50001"),
        ("float64", "1.5", "-1.5"),
        ("float64", "\"Infinity\"", "1.5"),
        ("float64", "\"NaN\"", "1.5"),
        ("float64", "\"Infinity\"", "\"-Infinity\""),
        ("float32", "1.5", "1.50001"),
        ("\"decimal(10,2)\"", "3.50", "3.51"),
        ("string", "plain", "\"two words\""),
        ("binary", "cafe", "\"00ff\""),
        ("date", "\"2026-01-31\"", "\"2026-02-01\""),
        ("time", "\"10:20:30\"", "\"10:20:31\""),
        (
            "timestamp",
            "\"2026-01-01T10:20:30\"",
            "\"2026-01-01T10:20:31\"",
        ),
        (
            "timestamptz",
            "\"2026-01-01T00:00:00.000000Z\"",
            "\"2026-01-01T00:00:00.000001Z\"",
        ),
        ("json", "{\"a\":1}", "{\"a\":2}"),
        ("json", "{\"a\":1}", "{\"a\":1,\"b\":1}"),
        ("json", "[1,2]", "[1]"),
        ("json", "[1,2]", "[1,3]"),
        ("{list: int64}", "[1, 2]", "[1, 3]"),
        ("{list: int64}", "[1, 2]", "[1]"),
        ("{list: {list: int64}}", "[[1, 2], []]", "[[1], [2]]"),
        (
            "{list: {map: {key: int64, value: {list: {struct: {item: int64}}}}}}",
            "[{\"1\": [{item: 2}, {item: 3}]}]",
            "[{\"1\": [{item: 2}, {item: 2}]}]",
        ),
        ("{list: string}", "[a, null]", "[null, a]"),
        (
            "{struct: {a: int64, b: string}}",
            "{a: 1, b: x}",
            "{a: 1, b: null}",
        ),
        ("{struct: {b: binary}}", "{b: cafe}", "{b: \"00ff\"}"),
        (
            "{struct: {a: {list: date}}}",
            "{a: [\"2026-01-31\"]}",
            "{a: []}",
        ),
        (
            "{map: {key: string, value: int64}}",
            "{\"x\": 1, \"y\": 2}",
            "{\"x\": 1, \"y\": 3}",
        ),
        (
            "{map: {key: string, value: int64}}",
            "{\"x\": 1, \"y\": 2}",
            "{\"x\": 1}",
        ),
        (
            "{map: {key: int64, value: string}}",
            "{\"1\": a}",
            "{\"2\": a}",
        ),
    ] {
        let rows = [one, two].map(|value| format!("[{{v: {value}}}]"));
        let found = compared(&mut *session, data_type, [&rows[0], &rows[1]]);
        let shown = [one, two].map(|value| vec![format!("{{v: {value}}}")]);
        let found = [found.missing, found.extra];
        if found != shown {
            wrong.push((data_type, found, shown));
        }
    }
    assert_eq!(wrong, []);
}

/// Rows are sets that count the repeated ones, and a value that is not written is empty.
#[test]
fn mg_req_0660_1_rows_are_compared_whatever_their_order() {
    let mut session = session();
    let mut compared = |one, two| compared(&mut *session, "float64", [one, two]);
    let same = Difference::default();
    assert_eq!(
        compared(
            "[{v: 1.0}, {}, {v: 2.0}]",
            "[{v: 2.0}, {v: 1.0}, {v: null}]"
        ),
        same
    );
    assert_eq!(compared("[]", "[]"), same);
    // The first row fits both, and the second only the one that the first would take.
    let (near, both) = (
        "[{v: 1.0}, {v: 1.0000000015}]",
        "[{v: 1.0000000008}, {v: 0.9999999995}]",
    );
    assert_eq!(compared(near, both), same);
    let found = compared("[{v: 1.0}, {v: 1.0}, {}]", "[{v: 1.0}, {v: 3.0}]");
    assert_eq!(found.missing, ["{v: 1.0}", "{}"]);
    assert_eq!(found.extra, ["{v: 3.0}"]);
    let found = compared("[]", "[{v: 3.0}]");
    assert_eq!((found.missing.len(), found.extra.len()), (0, 1));
    assert!(Row::read("[1]").is_none() && Row::read("{\"1\": \"a\"}").is_none());
}

/// The text `null` is not an empty value.
#[test]
fn mg_req_0660_1_a_text_that_says_null_is_not_empty() {
    let found = compared(&mut *session(), "string", ["[{v: \"null\"}]", "[{}]"]);
    assert_eq!((found.missing.len(), found.extra.len()), (1, 1));
}

/// A group of fields that is not there is not one whose fields are empty.
#[test]
fn mg_req_0660_1_an_empty_group_is_not_one_of_empty_fields() {
    let found = compared(
        &mut *session(),
        "{struct: {a: int64}}",
        ["[{v: {a: null}}]", "[{}]"],
    );
    assert_eq!(
        (found.missing, found.extra),
        (vec!["{v: {a: null}}".to_owned()], vec!["{}".to_owned()])
    );
}
