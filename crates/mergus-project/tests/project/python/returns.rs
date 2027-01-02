//! Every return of a step is a Polars expression (MG-REQ-0613).

use super::{problems, read, summary};

#[test]
fn mg_req_0613_return_kind_selects_engine() {
    // A call and any other expression are Polars; the literals are in `polars_only`.
    let model = read("sales_by_segment").unwrap();
    let steps: Vec<&str> = model.steps.iter().map(|step| step.name.as_str()).collect();
    assert_eq!(steps, ["joined", "sales_by_segment", "in_usd"]);
    assert_invalid_returns();
}

/// Checks the problems of the fixture `returns` (MG-REQ-0613.2).
fn assert_invalid_returns() {
    let fix = "return a Polars LazyFrame";
    let invalid = |line: usize, step: &str, what: &str| {
        (
            "MG-0619",
            Some(line),
            format!("`code/models/returns.py` line {line}: step `{step}` returns {what}; {fix}"),
        )
    };
    // `literal` and `frame` (calls) are valid, as is the result.
    assert_eq!(
        summary(&problems("returns")),
        [
            invalid(15, "fstring", "an f-string"),
            invalid(19, "concat", "a binary operation"),
            invalid(23, "percent", "a binary operation"),
            invalid(28, "bare", "a bare variable"),
            invalid(32, "formatted", "`.format(...)` of a string literal"),
            invalid(36, "nothing", "`None`"),
            (
                "MG-0619",
                Some(39),
                format!(
                    "`code/models/returns.py` line 39: step `no_return` has no `return`; {fix}"
                ),
            ),
            (
                "MG-0619",
                Some(46),
                "`code/models/returns.py` line 46: step `mixed` returns both SQL and a Polars \
                 expression; return a Polars LazyFrame from every `return`"
                    .to_owned(),
            ),
            // Any binary operation, not only one on strings.
            invalid(50, "summed", "a binary operation"),
        ]
    );
}
