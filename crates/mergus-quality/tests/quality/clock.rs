//! MG-REQ-0804: tests do not use non-deterministic functions; they use run parameters such
//! as `$run_date`. The SQL of `expr` is checked on DuckDB's parse tree.

use crate::common;

use common::parse;
use mergus_quality::{CheckError, ExprParameter, RunParameter, Test};

#[test]
fn mg_req_0804_tests_reject_clock_functions() {
    for (entry, function) in [
        ("expr('shipped <= current_date')", "current_date"),
        ("expr('loaded_at > now() - interval 1 day')", "now"),
        ("expr('loaded_at > NOW ()')", "now"),
        ("expr('d = today()')", "today"),
        ("expr('ts < CURRENT_TIMESTAMP')", "CURRENT_TIMESTAMP"),
        ("expr('random() < 0.5')", "random"),
        ("expr('id <> gen_random_uuid()')", "gen_random_uuid"),
        (
            "warn expr('x < get_current_timestamp()')",
            "get_current_timestamp",
        ),
        ("expr('coalesce(a, localtimestamp) > b')", "localtimestamp"),
    ] {
        let error = parse(entry).unwrap_err();
        let expected = CheckError::NonDeterministic {
            entry: entry.to_owned(),
            function: function.to_owned(),
        };
        assert_eq!(error, expected, "{entry}");
        assert_eq!(error.code(), "MG-0803");
        assert!(error.to_string().contains("$run_date"), "{error}");
    }
    // A string literal never matches; names that only contain a clock word are columns.
    for entry in [
        "expr('note <> ''now()''')",
        "expr('now_flag OR today_count > 0')",
        "expr('x.random_value > 0')",
        "expr('uuid IS NOT NULL')",
        "expr('today > 0')",
        "expr('random > 0')",
        "expr('\"now\" > 0')",
        "accepted_values(source, ['now', 'current_date'])",
    ] {
        assert!(parse(entry).is_ok(), "{entry}: {:?}", parse(entry));
    }
    // A bound is a number, so a clock word there is malformed.
    let error = parse("range(order_date, max=current_date)").unwrap_err();
    assert_eq!(error.code(), "MG-0802");
    run_parameters_only();
}

#[cfg(test)]
fn run_parameters_only() {
    let sql = "order_date <= $run_date AND loaded_at < $run_time";
    let entry = format!("expr('{sql}')");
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
        common::test(&entry),
        Test::Expr {
            sql: sql.to_owned(),
            parameters
        }
    );
    for entry in [
        "expr('x = $period_start')",
        "expr('x = ?')",
        "expr('x = $1')",
        "expr('x >')",
        "expr('1 FROM orders')",
        "expr('x) FROM t; SELECT (1')",
        "expr('')",
        "expr('x > 0 AS b')",
        "expr('*')",
        "expr('x WINDOW w AS ()')",
    ] {
        let error = parse(entry).unwrap_err();
        assert_eq!(error.code(), "MG-0802", "{entry}: {error}");
    }
    let error = parse("expr('x = $period_start')").unwrap_err();
    assert!(error.to_string().contains("`$period_start`"), "{error}");
}
