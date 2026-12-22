WITH months AS (
    SELECT
        date_trunc('month', ordered_on)::DATE AS month,
        customer,
        coalesce(amount, 0) AS amount
    FROM stg_orders
)

SELECT
    months.month,
    count(*) AS orders,
    count(DISTINCT dim_customer.shown_as) AS customers,
    sum(months.amount)::DECIMAL(18, 2) AS amount
FROM months
JOIN dim_customer ON dim_customer.customer = months.customer
GROUP BY months.month
