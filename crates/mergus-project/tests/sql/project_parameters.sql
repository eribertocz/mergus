SELECT order_id, $run_time AS run_time, $since AS since, $label AS label
FROM raw.erp__orders
WHERE amount > $threshold
    AND list_contains($countries, country)
    AND updated_at >= $cutoff
    AND (NOT $only_paid OR paid_on = ANY (SELECT unnest($days)))
    AND rate < $rate
    AND updated_at <> ALL (SELECT unnest($marks))
