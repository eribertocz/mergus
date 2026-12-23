SELECT safe_div(amount, 2) AS half
FROM orders_over($threshold) AS o
JOIN raw.erp__orders USING (order_id)
