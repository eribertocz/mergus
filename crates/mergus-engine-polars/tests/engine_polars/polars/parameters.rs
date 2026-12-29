//! MG-REQ-0695: a step receives the parameters of the project and of the run as arguments of
//! their Python types, with its inputs and by no other way.

use mergus_engine_polars::{Parameter, Source};
use mergus_ports::SqlValue;
use mergus_ports::real::RealFileSystem;

use super::{Table, batch, column, execute, floats, model, plan, python, scratch, write};

/// A step that checks the type and the value of each of its parameters. Nothing else gives it
/// them: neither the environment nor the arguments of the process.
const MODEL: &str = r#"import datetime
import os
import sys

import polars as pl


def big(
    joined: pl.LazyFrame,
    label: str,
    threshold: float,
    limit: int,
    only_paid: bool,
    since: datetime.date,
    run_time: datetime.datetime,
    cutoff: datetime.datetime,
    countries: list[str],
    days: list[datetime.date],
):
    seen = [label, limit, only_paid, since, run_time, cutoff, countries, days]
    midnight = datetime.datetime(2026, 4, 1)
    assert seen == [
        "PE's \"best\" ñ",
        9007199254740993,
        True,
        datetime.date(2026, 4, 1),
        midnight + datetime.timedelta(microseconds=1),
        midnight.replace(tzinfo=datetime.timezone.utc),
        ["PE", "BO"],
        [datetime.date(1969, 12, 31)],
    ], seen
    assert type(threshold) is float and type(limit) is int and type(only_paid) is bool
    assert type(since) is datetime.date and run_time.tzinfo is None
    assert cutoff.utcoffset() == datetime.timedelta(0)
    outside = " ".join([*sys.argv, *os.environ.values()])
    assert "9007199254740993" not in outside
    return joined.filter(pl.col("amount") > threshold)
"#;

/// Midnight of 2026-04-01 UTC, in microseconds.
const MIDNIGHT: i64 = 20_544 * 86_400_000_000;

#[test]
fn mg_req_0695_polars_parameters_as_arguments() {
    let root = scratch("parameters");
    write(&root.join("code/models").join("big.py"), MODEL);
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    let text = |text: &str| SqlValue::Text(text.to_owned());
    let values = [
        ("label", text("PE's \"best\" ñ")),
        ("threshold", SqlValue::Double(2.0)),
        ("limit", SqlValue::Integer(9_007_199_254_740_993)),
        ("only_paid", SqlValue::Boolean(true)),
        ("since", SqlValue::Date(20_544)),
        ("run_time", SqlValue::Timestamp(MIDNIGHT + 1)),
        ("cutoff", SqlValue::TimestampTz(MIDNIGHT)),
        ("countries", SqlValue::List(vec![text("PE"), text("BO")])),
        ("days", SqlValue::List(vec![SqlValue::Date(-1)])),
    ];
    let mut big = model(&root, "big", "big", "big");
    big.steps[0]
        .parameters
        .extend(values.map(|(name, value)| Parameter {
            name: name.to_owned(),
            source: Source::Value(value),
        }));

    // The plan calls the step with the same arguments.
    let planned = plan(&python, &RealFileSystem, &big, &work).unwrap();
    let schema = floats(&["amount", "rate"]);
    assert_eq!(planned.schema, schema);
    let rows = batch(&schema, &[&[10.0, 2.0, 7.0], &[2.0, 0.5, 1.0]]);
    let joined = Table::new(schema, vec![rows]);
    let output = execute(
        &python,
        &RealFileSystem,
        &big,
        &[("joined", &joined)],
        &work,
    )
    .unwrap();
    assert_eq!(column(&output.batches, "amount"), [10.0, 7.0]);
}
