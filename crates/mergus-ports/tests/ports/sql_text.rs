//! SQL text as a type (MG-REQ-0151) and the quoting module (MG-REQ-0152).

use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, DatabaseLocation, SqlText, SqlValue, quote_identifier, quote_integer, quote_literal,
    quote_postgres_identifier, quote_qualified, sql,
};

/// The text DuckDB returns for the one value of `query`.
#[cfg(test)]
fn value(query: &SqlText, params: &[SqlValue]) -> String {
    let database = RealDatabase::new(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")));
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let rows = connection.query_arrow(query, params).unwrap();
    let column = arrow::array::cast::as_string_array(rows[0].column(0));
    column.value(0).to_owned()
}

#[test]
fn mg_req_0151_a_text_is_built_from_constants_and_parts() {
    const COUNT: SqlText = sql!("count(*)");
    let table = quote_identifier("my orders");
    let query = sql!(
        "SELECT {what}, {what} FROM {table}",
        what = COUNT,
        table = &table,
    );
    assert_eq!(
        query.as_str(),
        "SELECT count(*), count(*) FROM \"my orders\""
    );
    assert_eq!(query.to_string(), String::from(query.clone()));
    // Only a name between braces is a placeholder, and a part is never read again.
    let one = SqlText::external("{table} {one}");
    assert_eq!(
        sql!("SELECT {'a': 1, 'b': '{1}'}, { x }, {one} {", one).as_str(),
        "SELECT {'a': 1, 'b': '{1}'}, { x }, {table} {one} {"
    );
    let a1 = quote_integer(7);
    assert_eq!(sql!("SELECT {a1}", a1).as_str(), "SELECT 7");
    assert_eq!(sql!("SELECT {'a': 1}, {}").as_str(), "SELECT {'a': 1}, {}");
    assert_eq!(
        sql!("SELECT '{}', {one}", one).as_str(),
        "SELECT '{}', {table} {one}"
    );
}

#[test]
fn mg_req_0151_texts_join() {
    let parts = [sql!("a"), sql!("b"), sql!("c")];
    let comma = sql!(", ");
    assert_eq!(SqlText::join(&parts, &comma).as_str(), "a, b, c");
    assert_eq!(SqlText::join(&parts[..1], &comma).as_str(), "a");
    assert!(SqlText::join(&parts[..0], &comma).is_empty());
    assert!(!comma.is_empty());
    let mut text = sql!("SELECT ");
    text.push(&parts[1]);
    assert_eq!(text, sql!("SELECT b"));
    let marks = [0, 1, 3].map(|count| String::from(SqlText::placeholders(count)));
    assert_eq!(marks, ["", "?", "?, ?, ?"]);
}

#[test]
fn mg_req_0151_only_a_type_of_duckdb_is_a_column_type() {
    let decimal = SqlText::column_type("DECIMAL(18,3)");
    assert_eq!(decimal, Some(sql!("DECIMAL(18,3)")));
    let list = SqlText::column_type("VARCHAR[]");
    assert_eq!(list, Some(sql!("VARCHAR[]")));
    for refused in ["INTEGER); DROP TABLE x; --", "integer", "x[]", ""] {
        assert_eq!(SqlText::column_type(refused), None, "{refused}");
    }
}

#[test]
fn mg_req_0152_names_and_literals_are_quoted() {
    assert_eq!(quote_identifier("a\"b'c").as_str(), "\"a\"\"b'c\"");
    assert_eq!(quote_postgres_identifier("a\"b'c").as_str(), "\"a\"\"b'c\"");
    assert_eq!(quote_literal("a\"b'c").as_str(), "'a\"b''c'");
    assert_eq!(quote_identifier("").as_str(), "\"\"");
    assert_eq!(quote_integer(10).as_str(), "10");
    let name = quote_qualified(&["my.lake", "main", "o\"rders"]);
    assert_eq!(name.as_str(), "\"my.lake\".\"main\".\"o\"\"rders\"");
}

/// DuckDB reads each quoted text back as it was.
#[test]
fn mg_req_0152_duckdb_reads_back_what_was_quoted() {
    for text in [
        "a\"b'c",
        "'); DROP TABLE x; --",
        "\\' \\\"",
        "ñ \n?$1",
        "{x}",
    ] {
        let query = sql!(
            "SELECT column_name FROM (DESCRIBE SELECT 1 AS {name})",
            name = quote_identifier(text)
        );
        assert_eq!(value(&query, &[]), text);
        let query = sql!("SELECT {text}", text = quote_literal(text));
        assert_eq!(value(&query, &[]), text);
        let bound = [SqlValue::Text(text.to_owned())];
        assert_eq!(value(&sql!("SELECT CAST(? AS VARCHAR)"), &bound), text);
    }
}
