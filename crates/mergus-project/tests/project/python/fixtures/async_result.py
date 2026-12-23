async def async_result():
    return _frame(1)


def reader(async_result):
    return _frame(2)
