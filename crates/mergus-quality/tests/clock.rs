//! MG-REQ-0804: tests do not use non-deterministic functions; they use run parameters such
//! as `$run_date`.

use mergus_quality::{CheckError, Test, parse_check};

#[test]
fn mg_req_0804_tests_reject_clock_functions() {
    for (entry, function) in [
        ("expr('order_date <= current_date')", "current_date"),
        ("expr('loaded_at > now() - interval 1 day')", "now"),
        ("expr('loaded_at > NOW ()')", "NOW"),
        ("expr('d = today()')", "today"),
        ("expr('ts < CURRENT_TIMESTAMP')", "CURRENT_TIMESTAMP"),
        ("expr('random() < 0.5')", "random"),
        (
            "warn expr('x < get_current_timestamp()')",
            "get_current_timestamp",
        ),
        ("range(order_date, max=current_date)", "current_date"),
    ] {
        let error = parse_check(entry).unwrap_err();
        assert_eq!(
            error,
            CheckError::NonDeterministic {
                entry: entry.to_owned(),
                function: function.to_owned(),
            },
            "{entry}"
        );
        assert_eq!(error.code(), "MG-0803");
        assert!(error.to_string().contains("$run_date"), "{error}");
    }
    // Run parameters, string literals, quoted identifiers, comments and names that only
    // contain a clock word are deterministic.
    for entry in [
        "expr('order_date <= $run_date')",
        "expr('note <> ''now()''')",
        "expr('\"current_date\" IS NOT NULL')",
        "expr('now_flag OR today_count > 0 -- not now()')",
        "expr('x.random_value > 0')",
        "accepted_values(source, ['now', 'current_date'])",
    ] {
        let check = parse_check(entry).unwrap();
        assert!(
            matches!(check.test, Test::Expr { .. } | Test::AcceptedValues { .. }),
            "{entry}"
        );
    }
}
