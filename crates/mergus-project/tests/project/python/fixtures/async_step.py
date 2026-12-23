async def fetched():
    return _frame(1)


async def _private():
    return _frame(2)


def async_step():
    return _frame(3)


def uses(fetched):
    return _frame(4)
