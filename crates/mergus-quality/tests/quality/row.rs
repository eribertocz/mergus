//! MG-REQ-0807: the SQL of an `expect` reads only the columns of the row it tests. A subquery,
//! a table function, a table reference or a call of a function that reads outside the row
//! is refused on DuckDB's parse tree, when the project is validated.

use crate::common;

use common::{expect, parse};

#[test]
fn mg_req_0807_check_expression_reads_only_its_row() {
    for (sql, construct) in [
        ("amount < (SELECT max(amount) FROM orders)", "subquery"),
        ("id IN (SELECT id FROM customers)", "subquery"),
        ("EXISTS (SELECT 1)", "subquery"),
        ("x IN (FROM read_csv('a.csv'))", "subquery"),
        ("x = ANY(list)", "subquery"),
        ("getenv('HOME') IS NULL", "`getenv`"),
        ("nextval('s') > 0", "`nextval`"),
        ("main.CURRVAL('s') > 0", "`currval`"),
        ("setseed(0.5) IS NULL", "`setseed`"),
        ("current_setting('threads') = x", "`current_setting`"),
        ("getvariable('v') = x", "`getvariable`"),
    ] {
        let error = parse(&expect(sql)).unwrap_err();
        assert_eq!(error.code(), "MG-0806", "{sql}: {error}");
        let message = error.to_string();
        assert!(message.contains(construct), "{sql}: {message}");
        assert!(message.contains(sql), "{sql}: {message}");
    }
    // A clock function keeps its own code (MG-REQ-0804.3).
    assert_eq!(parse(&expect("x < now()")).unwrap_err().code(), "MG-0803");
    // Columns of the row, qualified or not, and names in strings are not refused.
    for sql in [
        "orders.amount > 0",
        "x IN (1, 2)",
        "note <> 'SELECT 1 FROM t'",
        "getenv_flag OR nextval IS NULL",
        "list_contains(tags, 'a')",
    ] {
        let read = parse(&expect(sql));
        assert!(read.is_ok(), "{sql}: {read:?}");
    }
}
