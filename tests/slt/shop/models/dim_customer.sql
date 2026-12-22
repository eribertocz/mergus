SELECT
    customer,
    upper(customer) AS shown_as,
    min(ordered_on) AS first_order
FROM stg_orders
GROUP BY customer
