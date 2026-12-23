import datetime
from typing import Any, List

import polars as pl


def big(
    stg_orders: pl.LazyFrame,
    threshold: int,
    countries: list[str],
    since: datetime.date,
    cutoff: datetime.datetime,
):
    return stg_orders.filter(pl.col("country").is_in(countries))


def parameters(
    big,
    rate: Any,
    label: "str",
    run_date: datetime.date,
    run_time: datetime.datetime,
    threshold: float,
    countries: List[str],
):
    return big.with_columns(pl.lit(rate).alias("rate"))
