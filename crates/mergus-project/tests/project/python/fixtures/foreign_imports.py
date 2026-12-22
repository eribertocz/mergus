import os.path
import numpy as np
import rates
from polars import selectors as cs
import polars.selectors, pandas.api.types
from . import rates as sibling
from .shared import tax
from lib import helpers


def foreign_imports(stg_orders):
    from requests import get

    return stg_orders.select(cs.numeric())
