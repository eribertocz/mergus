//! The run parameters every step of a run binds (MG-REQ-0603).

use mergus_plan::PlanRequest;
use mergus_project::RunParameters;

/// 0001-01-01T00:00:00Z, the first instant a `TIMESTAMPTZ` of a Polars step can have: the
/// `period_start` of a model computed whole (MG-REQ-0652.6).
const FIRST_INSTANT: i64 = -62_135_596_800_000_000;

/// 9999-12-31T23:59:59.999999Z, the last one: the `period_end` of a model computed whole
/// (MG-REQ-0652.6).
const LAST_INSTANT: i64 = 253_402_300_799_999_999;

/// The run parameters: `run_time` is the instant the run of `request` starts and `run_date`
/// its day, both in UTC (MG-REQ-0603). A run computes every incremental model whole, so its
/// period is every instant (MG-REQ-0652.6).
#[must_use]
pub fn run_parameters(request: &PlanRequest) -> RunParameters {
    RunParameters {
        run_date: request.run_date(),
        run_time: request.run_time(),
        period_start: FIRST_INSTANT,
        period_end: LAST_INSTANT,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use mergus_plan::{Instant, PlanRequest};

    use super::run_parameters;

    #[test]
    fn mg_req_0603_the_run_parameters_are_the_start_of_the_run() {
        let mut request = PlanRequest::new("0.5.0", "staging", BTreeSet::new());
        request.run_start = Instant::from_unix_seconds(20_809 * 86_400 + 3_723);
        let values = run_parameters(&request);
        assert_eq!(values.run_date, 20_809);
        assert_eq!(values.run_time, (20_809 * 86_400 + 3_723) * 1_000_000);
        assert!(values.period_start < 0 && values.period_end > values.run_time);
    }
}
