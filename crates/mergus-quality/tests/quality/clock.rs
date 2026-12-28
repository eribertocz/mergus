//! MG-REQ-0804: tests do not use non-deterministic functions; they use run parameters such
//! as `$run_date`. The SQL of `expect` is checked on DuckDB's parse tree.

use crate::common;

use common::{expect, parse};
use mergus_quality::{CheckError, ExprParameter, RunParameter, Test};
use serde_json::json;

#[test]
fn mg_req_0804_tests_reject_clock_functions() {
    for (sql, function) in [
        ("shipped <= current_date", "current_date"),
        ("loaded_at > now() - interval 1 day", "now"),
        ("loaded_at > NOW ()", "now"),
        ("d = today()", "today"),
        ("ts < CURRENT_TIMESTAMP", "CURRENT_TIMESTAMP"),
        ("random() < 0.5", "random"),
        ("id <> gen_random_uuid()", "gen_random_uuid"),
        ("x < get_current_timestamp()", "get_current_timestamp"),
        ("coalesce(a, localtimestamp) > b", "localtimestamp"),
    ] {
        let error = parse(&expect(sql)).unwrap_err();
        let expected = CheckError::NonDeterministic {
            entry: format!("expect = \"{sql}\""),
            function: function.to_owned(),
        };
        assert_eq!(error, expected, "{sql}");
        assert_eq!(error.code(), "MG-0803");
        assert!(error.to_string().contains("$run_date"), "{error}");
    }
    // A string literal never matches; names that only contain a clock word are columns.
    for sql in [
        "note <> 'now()'",
        "now_flag OR today_count > 0",
        "x.random_value > 0",
        "uuid IS NOT NULL",
        "today > 0",
        "random > 0",
        "\"now\" > 0",
    ] {
        let read = parse(&expect(sql));
        assert!(read.is_ok(), "{sql}: {read:?}");
    }
    let values = json!({ "accepted_values": { "source": ["now", "current_date"] } });
    assert!(parse(&values).is_ok());
    run_parameters_only();
}

#[cfg(test)]
fn run_parameters_only() {
    let sql = "order_date <= $run_date AND loaded_at < $run_time";
    let parameters = vec![
        ExprParameter {
            start: 14,
            end: 23,
            name: RunParameter::RunDate,
        },
        ExprParameter {
            start: 40,
            end: 49,
            name: RunParameter::RunTime,
        },
    ];
    assert_eq!(
        common::test(&expect(sql)),
        Test::Expr {
            sql: sql.to_owned(),
            parameters
        }
    );
    for sql in [
        "x = $period_start",
        "x = ?",
        "x = $1",
        "x >",
        "1 FROM orders",
        "x) FROM t; SELECT (1",
        "",
        "x > 0 AS b",
        "*",
        "x WINDOW w AS ()",
    ] {
        let error = parse(&expect(sql)).unwrap_err();
        assert_eq!(error.code(), "MG-0802", "{sql}: {error}");
    }
    let error = parse(&expect("x = $period_start")).unwrap_err();
    assert!(error.to_string().contains("`$period_start`"), "{error}");
}
