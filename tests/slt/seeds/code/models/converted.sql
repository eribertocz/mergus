SELECT
    sales.id,
    sales.amount * rates.rate AS usd
FROM (VALUES (1, 'eur', 10.0), (2, 'usd', 3.0), (3, 'xxx', 9.0)) AS sales (id, currency, amount)
JOIN raw.seed__rates AS rates ON rates.currency = sales.currency
