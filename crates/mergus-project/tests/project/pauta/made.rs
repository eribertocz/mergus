//! The parts of a query whose rows come from no table (MG-REQ-1129.2), and the values that a check
//! compares (MG-REQ-0808.1).

use mergus_ports::real::RealSqlParser;
use mergus_project::{CodeFile, Literal, read_names};

use super::declared;

#[test]
fn mg_req_1129_2_rows_that_come_from_no_table_are_found() {
    for (sql, line) in [
        ("SELECT id FROM o", None),
        ("SELECT 1 AS id", Some(1)),
        ("SELECT id FROM o\nUNION ALL\nSELECT 2", Some(3)),
        (
            "SELECT id FROM o JOIN\n(VALUES (1)) v(id) USING (id)",
            Some(2),
        ),
        ("SELECT range AS id FROM range(3)", Some(1)),
        ("SELECT t.u FROM o, unnest(o.items) AS t(u)", None),
        ("SELECT (SELECT max(id) FROM o) AS id", None),
        ("SELECT (SELECT o.id + 1) AS id FROM o", None),
    ] {
        let file = CodeFile {
            written: "a.sql".to_owned(),
            path: "code/models/a.sql".to_owned(),
            text: sql.to_owned(),
        };
        let query = read_names(&file, &[], &RealSqlParser::new()).unwrap();
        assert_eq!(query.unwrap().made, line, "{sql}");
    }
}

/// A value has the type of the column that the check looks at, and a number of rows is any number.
#[test]
fn mg_req_0808_1_a_check_compares_values_of_its_column() {
    let (declarations, faults) = declared(&[
        (
            "code/models/a.model.yaml",
            "pauta: 1\nname: gold.a\ncode: {duckdb: a.sql}\n\
         columns: {id: int64, price: \"decimal(10,2)\"}\nchecks:\n\
         \x20 - {type: allowed, column: price, values: [1.5, 2.0], severity: warn}\n\
         \x20 - {type: range, column: id, min: 1, max: 9}\n\
         \x20 - {type: rows, min: 1}\n",
        ),
        ("code/models/a.sql", "SELECT 1"),
    ]);
    assert_eq!(faults, []);
    let [allowed, range, rows] = &declarations[0].checks[..] else {
        panic!("{declarations:?}");
    };
    let sql = |literal: &Literal| literal.sql.as_str().to_owned();
    let values: Vec<String> = allowed.values.iter().map(sql).collect();
    assert_eq!(
        values,
        ["CAST(? AS DECIMAL(10,2))", "CAST(? AS DECIMAL(10,2))"]
    );
    assert_eq!(range.min.as_ref().map(sql).unwrap(), "CAST(? AS BIGINT)");
    assert_eq!(range.max.as_ref().map(sql).unwrap(), "CAST(? AS BIGINT)");
    assert_eq!(rows.min.as_ref().map(sql).unwrap(), "CAST(? AS DOUBLE)");
    assert_eq!(
        [allowed, range, rows].map(|it| it.warns),
        [true, false, false]
    );
}
