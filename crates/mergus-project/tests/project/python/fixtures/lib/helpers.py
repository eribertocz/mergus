import polars as pl
from rates import RATE
import math


def in_usd(frame):
    return frame.with_columns(pl.col("amount") * RATE)
