//! Tests of what the SQL of a model reads (MG-REQ-0388, MG-REQ-0606, MG-REQ-0630). The trees of
//! `tests/sql/queries.json` were recorded from `json_serialize_sql` of the DuckDB of the release.

use mergus_project::read_query;
use mergus_sim::SimSqlParser;
use serde_json::Value;

use super::declared;

/// The tables of the project the queries are in.
const SOURCES: [(&str, &str); 5] = [
    (
        "code/sources/orders.model.yaml",
        "pauta: 1\nname: raw.orders\nexternal: true\n\
         columns: {id: int64, day: date, amount: float64, notes: json}\n",
    ),
    (
        "code/sources/customers.model.yaml",
        "pauta: 1\nname: raw.customers\nexternal: true\n\
         columns: {id: int64, since: date, user: string}\n",
    ),
    (
        "code/sources/clients.model.yaml",
        "pauta: 1\nname: raw.clients\nexternal: true\ncolumns: {id: int64}\n",
    ),
    (
        "code/models/a/clients.model.yaml",
        "pauta: 1\nname: intermediate.clients\nexternal: true\ncolumns: {id: int64}\n",
    ),
    (
        "code/models/report.model.yaml",
        "pauta: 1\nname: gold.report\n\
         inputs: {orders: raw.orders, customers: raw.customers, \"año\": raw.clients, _days: raw.clients}\n\
         code: {duckdb: report.sql}\ncolumns: {a: int64}\n",
    ),
];

/// Every recorded query, with what is wrong in it.
#[cfg(test)]
fn cases() -> (Vec<Value>, SimSqlParser) {
    let recorded = include_str!("../../sql/queries.json");
    let mut recorded: Value = serde_json::from_str(recorded).expect("it is JSON");
    let parser = SimSqlParser::new();
    let mut take = |key: &str| match recorded[key].take() {
        Value::Array(found) => found,
        other => panic!("{key} is {other}"),
    };
    let (cases, read_as) = (take("cases"), take("read_as"));
    for case in cases.iter().chain(&read_as) {
        let sql = case["sql"].as_str().expect("each has its text");
        parser.record(sql, case["tree"].to_string());
    }
    (cases, parser)
}

/// A source of rows that Mergus does not know, as one of a DuckDB to come would be, and a call in a
/// place where none is.
#[test]
fn mg_req_0606_1_a_source_that_is_not_known_is_refused() {
    let (cases, _) = cases();
    let sql = "SELECT * FROM orders";
    let case = cases.iter().find(|case| case["sql"] == sql).unwrap();
    let with = |key: &str, node: Value| {
        let mut tree = case["tree"].clone();
        tree["statements"][0]["node"][key] = node;
        let parser = SimSqlParser::new();
        parser.record(sql, tree.to_string());
        wrong(sql, &parser)
    };
    let known = case["tree"]["statements"][0]["node"]["from_table"].clone();
    let mut other = known.clone();
    other["type"] = "NEW_REF".into();
    for key in ["from_table", "left", "right", "source"] {
        assert_eq!(with(key, known.clone()), Vec::<String>::new(), "{key}");
        let found = with(key, other.clone());
        assert!(
            matches!(found.as_slice(), [one] if one.starts_with("T214 1:15 ") && one.contains("NEW_REF")),
            "{key}: {found:?}"
        );
    }
    let mut secret = known;
    secret["table_name"] = "secret".into();
    // A place after the end of the text is none.
    let mut after = secret.clone();
    after["query_location"] = sql.len().into();
    assert!(with("from_table", after)[0].starts_with("T203 1:1 "));
    let found = with("function", secret);
    assert!(
        matches!(found.as_slice(), [one] if one.starts_with("T203 ") && one.contains("secret")),
        "{found:?}"
    );
}

/// What is wrong in `sql`, one text for each rule that it breaks.
#[cfg(test)]
fn wrong(sql: &str, parser: &SimSqlParser) -> Vec<String> {
    let mut files = SOURCES.to_vec();
    files.push(("code/models/report.sql", sql));
    let (declarations, faults) = declared(&files);
    assert_eq!(faults, [], "{sql}");
    let report = declarations.iter().find(|it| it.name == "gold.report");
    let report = report.expect("it is declared");
    let read = read_query(report, &declarations, parser).expect("the parser answers");
    let faults = read.expect("it has SQL").err().unwrap_or_default();
    let faults = faults.into_iter();
    faults
        .map(|fault| {
            assert_eq!(fault.path, "code/models/report.sql");
            let (line, column) = (fault.line.unwrap(), fault.column.unwrap());
            format!("{} {line}:{column} {}", fault.rule, fault.detail)
        })
        .collect()
}

#[test]
fn mg_req_0606_1_only_a_query_of_its_inputs_is_accepted() {
    let (cases, parser) = cases();
    let mut failed = Vec::new();
    for case in &cases {
        let sql = case["sql"].as_str().unwrap();
        let found = wrong(sql, &parser);
        let expected = case["error"].as_str();
        let good = match (expected, found.as_slice()) {
            (None, []) => true,
            (Some(expected), [one]) => {
                let (rule, rest) = expected.split_once(' ').unwrap();
                let (place, text) = rest.split_once(' ').unwrap_or((rest, ""));
                one.starts_with(&format!("{rule} {place}")) && one.contains(text)
            }
            _ => false,
        };
        if !good {
            failed.push(format!("{sql}: {found:?}, not {expected:?}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
