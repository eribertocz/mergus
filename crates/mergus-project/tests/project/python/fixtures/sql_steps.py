import datetime

import polars as pl

QUERY = "SELECT 1"


def totals(stg_orders):
    return """
        SELECT count(*) AS orders FROM stg_orders
    """


def branches(totals):
    if QUERY:
        return "SELECT 1"
    return "SELECT 2"


def _note():
    return "SELECT 3"


class Rates:
    def query(self):
        return "SELECT 4"


def sql_steps(branches):
    return branches.with_columns(pl.lit(datetime.date(2026, 1, 1)).alias("day"))
