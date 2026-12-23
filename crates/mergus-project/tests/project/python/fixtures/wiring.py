def stg_orders(stg_orders):
    return stg_orders.lazy()


def wiring(stg_orders, erp__orders, seed__countries, *, fact_sales, abc=None):
    return _frame(1)
