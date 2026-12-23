import polars as pl


def first(frame):
    return frame.head(1)


def double(frame):
    return frame.with_columns(pl.col("amount").map_elements(lambda value: value * 2))
