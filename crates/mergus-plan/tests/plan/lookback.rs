//! Lookback: MG-REQ-0655.

#![cfg(test)]

use crate::common;

use common::refresh::{configured, daily, day, periods, range, step_of, texts};
use common::{model, planned, request};
use mergus_plan::{Instant, PlanModel, PlanRequest, Range};
use serde_json::json;

/// The project of `fact_sales`, incremental by day with `lookback = n`.
fn daily_with_lookback(n: u64) -> Vec<PlanModel> {
    let mut fact = daily();
    fact.config.insert("lookback".to_owned(), json!(n));
    vec![model("dim_customer", &[]), model("stg_orders", &[]), fact]
}

/// A request for `model` starting at `start`, with `affected` as its affected periods.
fn starting(model: &str, start: Instant, affected: Vec<Range>) -> PlanRequest {
    let mut request = request(&[model]);
    request.run_start = Some(start);
    request.affected.insert(model.to_owned(), affected);
    request
}

/// The periods planned for `name` of `models` with `request`.
fn planned_periods(
    models: &[PlanModel],
    request: &PlanRequest,
    name: &str,
) -> Vec<(String, String)> {
    periods(step_of(&planned(models, request), name))
}

/// The last `n` periods end with the one holding the run's start, even when it is not
/// complete (MG-REQ-0655.1); they are merged and sorted with the affected periods, with no
/// duplicate (MG-REQ-0655.2).
#[test]
fn mg_req_0655_lookback_recomputes_without_token_noise() {
    let start = Instant::from_unix_seconds(day(2026, 3, 10).unix_seconds() + 15 * 3600).unwrap();
    let affected = vec![
        range(day(2026, 3, 10), day(2026, 3, 11)),
        range(day(2026, 3, 1), day(2026, 3, 2)),
        range(day(2026, 3, 7), day(2026, 3, 9)),
    ];
    let request = starting("fact_sales", start, affected.clone());
    assert_eq!(
        planned_periods(&daily_with_lookback(3), &request, "fact_sales"),
        vec![
            texts("2026-03-01T00:00:00Z", "2026-03-02T00:00:00Z"),
            texts("2026-03-07T00:00:00Z", "2026-03-11T00:00:00Z"),
        ]
    );
    // Nothing affected: only the last periods, the current one included.
    let quiet = starting("fact_sales", start, Vec::new());
    assert_eq!(
        planned_periods(&daily_with_lookback(2), &quiet, "fact_sales"),
        vec![texts("2026-03-09T00:00:00Z", "2026-03-11T00:00:00Z")]
    );
    // `lookback = 0`, the default, adds nothing.
    assert_eq!(
        planned_periods(&daily_with_lookback(0), &quiet, "fact_sales"),
        Vec::<(String, String)>::new()
    );
    // The grain of `partition_by` counts the periods, across a year.
    let monthly = configured(
        "fact_monthly",
        &[],
        &[
            ("refresh", json!("incremental")),
            ("partition_by", json!("date_trunc('month', sold_at)")),
            ("lookback", json!(2)),
        ],
    );
    let january = starting("fact_monthly", day(2026, 1, 15), Vec::new());
    assert_eq!(
        planned_periods(&[monthly], &january, "fact_monthly"),
        vec![texts("2025-12-01T00:00:00Z", "2026-02-01T00:00:00Z")]
    );
}
