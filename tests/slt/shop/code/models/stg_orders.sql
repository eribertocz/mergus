-- The orders as the shop records them, one of them twice.
WITH recorded AS (
    SELECT *
    FROM (
        VALUES
            (1, 'ada', DATE '2026-01-05', 10.50::DECIMAL(9, 2)),
            (2, 'ada', DATE '2026-01-20', 4.25),
            (2, 'ada', DATE '2026-01-20', 4.25),
            (3, 'grace', DATE '2026-02-02', NULL),
            (4, 'linus', DATE '2026-02-14', 100.00)
    ) AS orders (order_id, customer, ordered_on, amount)
)

SELECT DISTINCT
    order_id::BIGINT AS order_id,
    customer,
    ordered_on,
    amount
FROM recorded
