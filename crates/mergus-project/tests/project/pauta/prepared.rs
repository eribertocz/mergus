//! Tests of what DuckDB of the release says of a model before it runs, and of what its code gives
//! (MG-REQ-0601, MG-REQ-0602, MG-REQ-0604, MG-REQ-0606).

use std::path::Path;

use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_ports::{Database, DatabaseLocation, ResultColumn, SqlValue, sql};
use mergus_project::{
    Declaration, Fault, Query, check_result, code_alone, declared_result, describe_query,
    prepare_queries, read_query,
};

use super::declared;

const ORDERS: &str = "pauta: 1\nname: raw.orders\nexternal: true\n\
                      columns: {id: int64, day: date, note: string, open: {type: boolean}}\n";

/// The DuckDB of the release, whose extensions no test here needs.
#[cfg(test)]
fn duckdb() -> RealDatabase {
    RealDatabase::new(Path::new(env!("CARGO_TARGET_TMPDIR")))
}

/// The model with `declared` and `sql` among the declarations of its project.
#[cfg(test)]
fn project(fields: &str, sql: &str) -> Vec<Declaration> {
    let model = format!(
        "pauta: 1\nname: gold.report\ninputs: {{orders: raw.orders}}\n\
         code: {{duckdb: report.sql}}\n{fields}\n"
    );
    let files = [
        ("code/sources/orders.model.yaml", ORDERS),
        ("code/models/report.model.yaml", model.as_str()),
        ("code/models/report.sql", sql),
    ];
    let (declarations, faults) = declared(&files);
    assert_eq!(faults, [], "{fields}");
    declarations
}

/// The declaration of the model of [`project`].
#[cfg(test)]
fn report(declarations: &[Declaration]) -> &Declaration {
    let report = declarations.iter().find(|it| it.name == "gold.report");
    report.expect("it is declared")
}

/// What reading `sql` in the model of [`project`] gives.
#[cfg(test)]
fn read(sql: &str) -> Result<Query, Vec<Fault>> {
    let declarations = project("columns: {id: int64}", sql);
    let read = read_query(report(&declarations), &declarations, &RealSqlParser::new());
    read.expect("the parser answers").expect("it has SQL")
}

/// The rules that the model with `fields` and `sql` breaks when DuckDB prepares it, each with its
/// line and its text.
#[cfg(test)]
fn prepared(fields: &str, sql: &str) -> Vec<(String, Option<usize>, String)> {
    let declarations = project(fields, sql);
    let report = report(&declarations);
    let read = read_query(report, &declarations, &RealSqlParser::new());
    let query = read.expect("the parser answers").expect("it has SQL");
    let query = query.expect("it reads its inputs");
    let faults = prepare_queries(&duckdb(), [(report, &query)], &declarations);
    let faults = faults.expect("DuckDB answers").into_iter();
    faults
        .map(|it| (it.rule.to_string(), it.line, it.detail.to_string()))
        .collect()
}

/// A file has one query, whatever its form.
#[test]
fn mg_req_0601_sql_model_is_one_query() {
    for sql in [
        "SELECT id FROM orders",
        "FROM orders",
        "WITH a AS (FROM orders) SELECT * FROM a;",
        "VALUES (1)",
        "DESCRIBE orders",
        "PIVOT orders ON open USING count(*)",
    ] {
        assert!(read(sql).is_ok(), "{sql}");
    }
    for sql in [
        "",
        "-- nothing",
        "SELECT 1; SELECT 2",
        "CREATE TABLE a (b INTEGER)",
        "SET threads = 1",
        "FROM orders; DROP TABLE orders",
    ] {
        let faults = read(sql).expect_err(sql);
        let rules: Vec<String> = faults.iter().map(|it| it.rule.to_string()).collect();
        assert_eq!(rules, ["T202"], "{sql}");
    }
}

/// The parser says which inputs the query reads and no other is one; a `WITH` hides the input of
/// its name.
#[test]
fn mg_req_0602_inputs_deduced_and_cte_shadows() {
    let names = |sql: &str| {
        let read = read(sql).expect(sql).names.into_iter();
        read.map(|(local, names)| (local, names.into_iter().collect::<Vec<_>>()))
            .collect::<Vec<_>>()
    };
    let own = |names: &[&str]| {
        vec![(
            "orders".to_owned(),
            names.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>(),
        )]
    };
    assert_eq!(
        names("SELECT * FROM orders, ORDERS AS b"),
        own(&["ORDERS", "orders"])
    );
    // The query inside `WITH orders` reads the input; the one after it reads the `WITH`.
    assert_eq!(
        names("WITH orders AS (FROM orders) FROM orders"),
        own(&["orders"])
    );
    assert_eq!(names("WITH orders AS (SELECT 1 AS id) FROM orders"), []);
    assert_eq!(names("SELECT 1 AS id"), []);
    let faults = read("WITH a AS (FROM customers) FROM a").expect_err("it is no input");
    assert_eq!(
        (faults[0].rule.to_string(), faults[0].column),
        ("T203".to_owned(), Some(17))
    );
}

/// DuckDB prepares the query without data, and what it says is told with the line of the file.
#[test]
fn mg_req_0604_1_duckdb_prepares_each_query() {
    let columns = "columns: {id: int64, day: date}";
    assert_eq!(prepared(columns, "SELECT day, id FROM orders"), []);
    // The columns of a `PIVOT` without values are those of its data.
    assert_eq!(prepared(columns, "PIVOT orders ON note USING count(*)"), []);
    let [(rule, line, said)] = &prepared(columns, "SELECT id,\n  dya\nFROM orders")[..] else {
        panic!("it is one fault");
    };
    assert_eq!((rule.as_str(), *line), ("T202", Some(2)), "{said:?}");
    assert!(said.contains("\"dya\"") && !said.contains("LINE"), "{said}");
    for (sql, rule, says) in [
        ("SELECT id FROM orders", "T204", "`day`"),
        ("SELECT id, day, note FROM orders", "T204", "`note`"),
        (
            "SELECT id, day AS dya FROM orders",
            "T204",
            "did you mean `day`",
        ),
        ("SELECT id, note AS day FROM orders", "T205", "`day`"),
        (
            "SELECT sum(id) AS id, max(day) AS day FROM orders",
            "T205",
            "BIGINT",
        ),
    ] {
        let faults = prepared(columns, sql);
        assert!(
            faults.iter().all(|fault| fault.0 == rule),
            "{sql}: {faults:?}"
        );
        assert!(faults[0].2.contains(says), "{sql}: {faults:?}");
    }
}

/// A column twice is one that nobody can tell apart, in whatever case it is written.
#[test]
fn mg_req_0604_2_a_column_twice_is_told() {
    let declarations = project("columns: {id: int64}", "SELECT 1");
    let of = |name: &str, data_type: &str| ResultColumn {
        name: name.to_owned(),
        data_type: data_type.to_owned(),
    };
    let rules = |given: &[ResultColumn]| {
        let faults = check_result(report(&declarations), given).into_iter();
        faults.map(|it| it.rule.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(rules(&[of("ID", "INTEGER")]), Vec::<String>::new());
    assert_eq!(rules(&[of("id", "BIGINT"), of("Id", "BIGINT")]), ["T204"]);
    assert_eq!(rules(&[of("id", "HUGEINT")]), ["T205"]);
    assert_eq!(rules(&[]), ["T204"]);
}

/// An external table may have more columns than those that are declared, and of types that fit.
#[test]
fn mg_req_0604_3_an_external_table_has_the_declared_columns() {
    let declarations = project("columns: {id: int64}", "SELECT 1");
    let orders = declarations.iter().find(|it| it.name == "raw.orders");
    let orders = orders.expect("it is declared");
    let rules = |given: &[(&str, &str)]| {
        let given: Vec<ResultColumn> = given
            .iter()
            .map(|(name, data_type)| ResultColumn {
                name: (*name).to_owned(),
                data_type: (*data_type).to_owned(),
            })
            .collect();
        let faults = orders.check_external(&given).into_iter();
        let rules = faults.map(|it| (it.rule.to_string(), it.line));
        rules.collect::<Vec<_>>()
    };
    let (day, note, open) = (("day", "DATE"), ("note", "ENUM('a')"), ("OPEN", "BOOLEAN"));
    assert_eq!(
        rules(&[("id", "UINTEGER"), day, note, open, ("more", "BLOB")]),
        []
    );
    let of = |rule: &str| vec![(rule.to_owned(), Some(4))];
    assert_eq!(rules(&[day, note, open]), of("T204"));
    assert_eq!(
        rules(&[("id", "BIGINT"), ("Id", "BIGINT"), day, note, open]),
        of("T204")
    );
    assert_eq!(rules(&[("id", "UBIGINT"), day, note, open]), of("T205"));
}

/// What the code gives is taken by the names, in the order and with the types that are declared.
#[test]
fn mg_req_0604_4_the_result_has_the_declared_order_and_types() {
    let declarations = project("columns: {\"select\": int64, a: float64}", "SELECT 1");
    let taken = declared_result(
        report(&declarations),
        "SELECT 1::REAL AS A, 2 AS \"select\"",
    );
    let mut session = duckdb()
        .connect(&DatabaseLocation::InMemory)
        .expect("it opens");
    let columns = session.describe(&taken, &[]).expect("it is a query");
    let columns: Vec<(&str, &str)> = columns
        .iter()
        .map(|it| (it.name.as_str(), it.data_type.as_str()))
        .collect();
    assert_eq!(columns, [("select", "BIGINT"), ("a", "DOUBLE")]);
    // The code alone gives what it says, whatever its last line is.
    let own = project("columns: {id: int64}", "SELECT 1::REAL AS id; -- one");
    let columns = session.describe(&code_alone(report(&own)), &[]).unwrap();
    assert_eq!(
        (columns[0].name.as_str(), columns[0].data_type.as_str()),
        ("id", "FLOAT")
    );
    let given = [ResultColumn {
        name: "id".to_owned(),
        data_type: "BIGINT".to_owned(),
    }];
    let of_text = describe_query(
        &duckdb(),
        "SELECT id + 1 AS b FROM t",
        [("t", given.as_slice())],
    );
    assert_eq!(of_text.expect("it is a query")[0].name, "b");
}

/// Every function that a model may call is one of the DuckDB of the release, so that the list has
/// no name that another function could take. Two are operators that only its parser names.
#[test]
fn mg_req_0606_1_each_function_of_the_list_is_one_of_duckdb() {
    let list = include_str!("../../../src/pauta/functions.txt");
    let mut session = duckdb()
        .connect(&DatabaseLocation::InMemory)
        .expect("it opens");
    let missing = sql!(
        "SELECT name FROM (SELECT unnest(string_split(?, chr(10))) AS name)
         WHERE name <> '' AND name NOT IN (SELECT lower(function_name) FROM duckdb_functions())
         AND name NOT IN ('is distinct from', 'is not distinct from')"
    );
    let missing = session.query_arrow(&missing, &[SqlValue::Text(list.to_owned())]);
    let missing = missing.expect("it lists them");
    let count: usize = missing.iter().map(|rows| rows.num_rows()).sum();
    assert_eq!(count, 0, "{missing:?}");
}

/// Each model reads its own inputs, though another one of the project gives the same local name to
/// another table, or writes it in another case.
// size: one project whose models give one name to several tables
#[test]
fn mg_req_0604_a_local_name_is_of_its_model_only() {
    let models = [
        ("a", "raw.orders", "SELECT id FROM t", ""),
        ("b", "raw.lines", "SELECT line AS id FROM T", ""),
        ("c", "raw.orders", "SELECT id FROM t", ""),
        (
            "d",
            "raw.orders",
            "SELECT id FROM T JOIN t AS u USING (id)",
            "",
        ),
        ("e", "raw.lines", "SELECT id FROM t", "T202"),
        ("f", "raw.orders", "SELECT id FROM Ñu", ""),
        ("g", "raw.lines", "SELECT line AS id FROM ñu", ""),
        ("h", "raw.orders", "SELECT id FROM Ñu, ñu AS other", "T202"),
        ("i", "raw.orders", "SELECT Ñu.id FROM Ñu, ñu AS other", ""),
    ];
    let mut files = vec![
        (
            "code/sources/orders.model.yaml".to_owned(),
            ORDERS.to_owned(),
        ),
        (
            "code/sources/lines.model.yaml".to_owned(),
            "pauta: 1\nname: raw.lines\nexternal: true\ncolumns: {line: int64}\n".to_owned(),
        ),
    ];
    for (name, table, sql, _) in models {
        let local = if name < "f" { "t" } else { "ñu" };
        let model = format!(
            "pauta: 1\nname: gold.{name}\ninputs: {{{local}: {table}}}\n\
             code: {{duckdb: {name}.sql}}\ncolumns: {{id: int64}}\n"
        );
        files.push((format!("code/models/{name}.model.yaml"), model));
        files.push((format!("code/models/{name}.sql"), sql.to_owned()));
    }
    let files: Vec<_> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let (declarations, faults) = declared(&files);
    assert_eq!(faults, []);
    let queries = models.map(|(name, ..)| {
        let name = format!("gold.{name}");
        let model = declarations.iter().find(|it| it.name == name).unwrap();
        let read = read_query(model, &declarations, &RealSqlParser::new());
        (model, read.unwrap().unwrap().expect("it reads its inputs"))
    });
    let read = queries.iter().map(|(model, query)| (*model, query));
    let faults = prepare_queries(&duckdb(), read, &declarations).unwrap();
    let told: Vec<_> = faults
        .iter()
        .map(|it| (it.path.as_str(), it.rule.to_string()))
        .collect();
    let expected = models.iter().filter(|(.., rule)| !rule.is_empty());
    let paths: Vec<_> = expected
        .map(|(name, _, _, rule)| (format!("code/models/{name}.sql"), (*rule).to_owned()))
        .collect();
    let paths: Vec<_> = paths.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    assert_eq!(told, paths, "{faults:#?}");
}
