import polars as pl


def joined(fact_sales, erp__rates, seed__countries):
    return (
        fact_sales.join(erp__rates, on="date").select("segment", "amount", "rate")
    )


def _rate(frame):
    def inner(column):
        return pl.col(column)

    return frame.with_columns(inner("rate"))


def sales_by_segment(in_usd):
    return in_usd.group_by("segment").agg(pl.col("amount_usd").sum().alias("total_usd"))


def in_usd(joined):
    return _rate(joined).with_columns((pl.col("amount") * pl.col("rate")).alias("amount_usd"))


class Helper:
    def method(self):
        return "SELECT 1"
