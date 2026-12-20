//! MG-REQ-0807: the SQL of an `expr` reads only the columns of the row it tests. A subquery,
//! a table function, a table reference or a call of a function that reads outside the row
//! is refused on DuckDB's parse tree, when the project is validated.

use crate::common;

use common::parse;

#[test]
fn mg_req_0807_check_expression_reads_only_its_row() {
    for (entry, construct) in [
        (
            "expr('amount < (SELECT max(amount) FROM orders)')",
            "subquery",
        ),
        ("expr('id IN (SELECT id FROM customers)')", "subquery"),
        ("expr('EXISTS (SELECT 1)')", "subquery"),
        ("expr('x IN (FROM read_csv(''a.csv''))')", "subquery"),
        ("expr('x = ANY(list)')", "subquery"),
        ("warn expr('getenv(''HOME'') IS NULL')", "`getenv`"),
        ("expr('nextval(''s'') > 0')", "`nextval`"),
        ("expr('main.CURRVAL(''s'') > 0')", "`currval`"),
        ("expr('setseed(0.5) IS NULL')", "`setseed`"),
        (
            "expr('current_setting(''threads'') = x')",
            "`current_setting`",
        ),
        ("expr('getvariable(''v'') = x')", "`getvariable`"),
    ] {
        let error = parse(entry).unwrap_err();
        assert_eq!(error.code(), "MG-0806", "{entry}: {error}");
        let message = error.to_string();
        assert!(message.contains(construct), "{entry}: {message}");
        assert!(message.contains(entry), "{entry}: {message}");
        assert_eq!(error.closest(), None);
    }
    // A clock function keeps its own code (MG-REQ-0804.3).
    assert_eq!(parse("expr('x < now()')").unwrap_err().code(), "MG-0803");
    // Columns of the row, qualified or not, and names in strings are not refused.
    for entry in [
        "expr('orders.amount > 0')",
        "expr('x IN (1, 2)')",
        "expr('note <> ''SELECT 1 FROM t''')",
        "expr('getenv_flag OR nextval IS NULL')",
        "expr('list_contains(tags, ''a'')')",
    ] {
        assert!(parse(entry).is_ok(), "{entry}: {:?}", parse(entry));
    }
}
