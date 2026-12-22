import polars as pl
import slow
from polars import map_groups as grouped, map_batches
from slow import apply
import functools


def scored(stg_orders):
    return (
        stg_orders.with_columns(
            pl.col("amount").map_elements(lambda value: value * 2),
            pl.col("rate").map_batches(lambda values: values),
            map_batches(["amount"], lambda values: values[0]),
            grouped(["amount"], lambda values: values[0]),
        )
    )


def row_functions(scored):
    slow.apply(scored)
    apply(scored)
    functools.map_batches(scored)
    frame = scored.group_by("segment").map_groups(slow.first, schema=None)
    frame = frame.map_rows(slow.double).apply(slow.double)
    return pl.map_groups(["amount"], slow.first).lazy()
