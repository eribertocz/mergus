//! Time limits (MG-REQ-0739): per run `[limits] wall_time` (MG-REQ-0718), per model the
//! option `wall_time`, measured from the start of the model's step and checked between its
//! batches.

use std::collections::BTreeMap;
use std::time::Duration;

use mergus_cycle::{
    Limit, Limits, ModelTimeStop, ModelWork, Run, RunError, RunReport, StepContext,
    model_wall_times,
};
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Timestamp};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem};

use crate::run_cycle::finalizer::only_stg_kept;
use crate::run_cycle::fixture::{
    BIG, COUNT, Log, STG, cleared, database, fingerprint, models, project, read, work as folder,
};

/// The three models of the fixture, `orders_big` with `wall_time = "10 seconds"`.
#[cfg(test)]
fn limited_project() -> SimFileSystem {
    project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/stg_orders.sql", STG),
        (
            "code/models/orders_big.model.yaml",
            "pauta: 1\nname: intermediate.orders_big\n\
             inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_big.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders_big.sql", BIG),
        (
            "code/models/orders_count.model.yaml",
            "pauta: 1\nname: intermediate.orders_count\n\
             inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_count.sql}\n\
             columns: {\"n\": int64}\n",
        ),
        ("code/models/orders_count.sql", COUNT),
        (
            "code/models/mergus.toml",
            "[orders_big]\nwall_time = \"10 seconds\"\n",
        ),
    ])
}

/// Runs the project of `files` one step at a time under `limits` and the models' own
/// `wall_time`, each model of `slow` moving the clock forward while it runs. Returns the
/// report, the models started and the fingerprint of `stg_orders`.
#[cfg(test)]
fn ran(
    files: &SimFileSystem,
    limits: Limits,
    slow: &[(&str, Duration)],
) -> (RunReport, Vec<String>, String) {
    let clock = SimClock::new(7, Timestamp::from_unix_nanos(0), ClockFaults::default());
    let database = database();
    let project = read(files);
    let run = Run::begin_with_limits(files, folder(), "run1", CancelToken::new(), limits, &clock)
        .unwrap()
        .with_model_wall_times(model_wall_times(&project));
    let planned = crate::run_cycle::fixture::plan(&project, run.available(), 1);
    let adopted = run.adopt(&planned).unwrap();
    let log = Log::default();
    let mut work = models(files, &database, &project, &log, None);
    for (model, by) in slow {
        let inner = work.models.remove(*model).unwrap();
        let slow_work = Slow {
            inner,
            clock: &clock,
            by: *by,
        };
        work.models.insert((*model).to_owned(), Box::new(slow_work));
    }
    let executed = run.execute(&adopted, &cleared(), &mut work);
    drop(work);
    let report = run.finish(executed);
    let started = log
        .events()
        .into_iter()
        .filter_map(|event| event.strip_prefix("start ").map(str::to_owned))
        .collect();
    (
        report,
        started,
        fingerprint(&planned, "intermediate.stg_orders"),
    )
}

/// A work that moves the clock `by` forward while it runs.
#[cfg(test)]
struct Slow<'a> {
    inner: Box<dyn ModelWork + 'a>,
    clock: &'a SimClock,
    by: Duration,
}

#[cfg(test)]
impl ModelWork for Slow<'_> {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let result = self.inner.run(context);
        self.clock.advance(self.by);
        result
    }
}

// size: one rule: the model limit, measured per step, and the run limit
#[test]
fn mg_req_0739_time_limit_stops_run() {
    let files = limited_project();
    let read_back = model_wall_times(&read(&files));
    assert_eq!(
        read_back,
        BTreeMap::from([(
            "intermediate.orders_big".to_owned(),
            Duration::from_secs(10)
        )])
    );

    // MG-REQ-0739.2: `orders_big` takes 11 seconds of its 10: its step and the run stop with
    // `MG-0715`, before its first batch, and nothing of it is kept.
    let (report, started, stg) = ran(
        &files,
        Limits::default(),
        &[("intermediate.orders_big", Duration::from_secs(11))],
    );
    assert_eq!(report.error_code(), Some("MG-0715"));
    let Err(RunError::ModelTime(stopped)) = &report.outcome else {
        panic!("not a model time stop: {:?}", report.outcome);
    };
    assert_eq!(
        stopped,
        &ModelTimeStop {
            model: "intermediate.orders_big".to_owned(),
            value: 10_000,
            reached: 11_000,
        }
    );
    let message = report.outcome.clone().unwrap_err().to_string();
    for part in [
        "`intermediate.orders_big`",
        "`wall_time`",
        "10000 ms",
        "11000 ms",
    ] {
        assert!(message.contains(part), "{part}: {message}");
    }
    assert_eq!(
        started,
        ["intermediate.stg_orders", "intermediate.orders_big"]
    );
    only_stg_kept(&files, &stg);

    // Measured from the start of the model's step: 11 seconds of `stg_orders` before it do
    // not count, and 10 seconds of its own are within the limit.
    let (report, started, _) = ran(
        &limited_project(),
        Limits::default(),
        &[
            ("intermediate.stg_orders", Duration::from_secs(11)),
            ("intermediate.orders_big", Duration::from_secs(10)),
        ],
    );
    assert_eq!(report.error_code(), None, "{:?}", report.outcome);
    assert_eq!(
        started,
        [
            "intermediate.stg_orders",
            "intermediate.orders_big",
            "intermediate.orders_count"
        ]
    );

    // MG-REQ-0739.1: per run, the limit is `[limits] wall_time`, which stops the run as a run
    // limit does (MG-REQ-0718).
    let run_limit = Limits {
        wall_time: Some(Duration::from_secs(5)),
        ..Limits::default()
    };
    let (report, _, _) = ran(
        &limited_project(),
        run_limit,
        &[("intermediate.stg_orders", Duration::from_secs(6))],
    );
    assert_eq!(report.error_code(), Some("MG-0705"));
    let Err(RunError::Limit(stop)) = &report.outcome else {
        panic!("not a run limit stop: {:?}", report.outcome);
    };
    assert_eq!(stop.limit, Limit::WallTime);
}
