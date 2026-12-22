import polars as pl


def rated(stg_sales):
    return stg_sales.with_columns((pl.col("amount") * 2).alias("doubled"))


def regions(rated):
    return rated.group_by("region").agg(pl.col("doubled").sum()).sort("region")
