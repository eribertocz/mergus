import datetime

import polars as pl


def one(stg_orders: str, threshold: pl.LazyFrame, countries: str, rate: int):
    return stg_orders.head(rate)


def misfits(
    one: pl.LazyFrame,
    since: datetime.datetime,
    label: list[str],
    only_paid: bool,
    period_start: datetime.datetime,
    treshold: int,
    days: list[datetime.datetime],
):
    return one.head(treshold)
