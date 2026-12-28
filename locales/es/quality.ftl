# The texts of `mergus-quality` (MG-REQ-1318).

quality-malformed = comprobación mal formada `{ $entry }`: { $reason }; se esperaba `{ $expected }`
quality-non-deterministic = la comprobación `{ $entry }` usa `{ $function }`, que no es determinista: usa un parámetro de ejecución como `$run_date`
quality-outside-row = la comprobación `{ $entry }` lee fuera de su fila mediante { $construct }: una expresión solo lee las columnas de la fila que prueba
quality-missing-reference = no se dio una relación para el modelo `{ $model }` de una relación entre tablas
quality-invalid = { $value } comprobaciones no válidas

quality-not-sql = la condición no se analiza como SQL
quality-not-one-expression = la condición no se analiza como una sola expresión SQL
quality-parameter-refused = la condición usa el parámetro `{ $shown }`: solo se permiten `$run_date` y `$run_time`
quality-manifest-stays = no se publicó nada: el manifiesto `{ $manifest }` sigue visible
quality-nothing-before = no se publicó nada: ninguna versión se había publicado antes
quality-the-function = la función `{ $name }`
quality-a-table-function = una función de tabla
quality-a-table-reference = una referencia a una tabla ({ $kind })
quality-not-model-column = el destino no es `<model>.<column>`
quality-not-a-model = `{ $model }` no es un nombre de modelo
quality-no-model = el modelo `{ $model }` no existe
quality-wildcard = un comodín fuera de `not_null`: `{ $name }`
quality-not-a-column = `{ $name }` no es una columna
quality-value-not-literal = un valor no es un literal
quality-not-a-percentage = el mayor cambio no es un número desde 0
quality-not-a-duration = la mayor antigüedad no es una duración como `6 hours`
quality-not-one-sql = la condición no es una sola expresión SQL
quality-not-one-test = no es una sola prueba
quality-wrong-value = su valor no es del tipo que toma la prueba, o está vacío
quality-failed-table = la prueba `{ $test }` de `{ $model }` falló: la prueba juzga la tabla entera
quality-failed-no-key = la prueba `{ $test }` de `{ $model }` falló en { $failing } de { $total } filas; el modelo no tiene clave
quality-failed-keys = la prueba `{ $test }` de `{ $model }` falló en { $failing } de { $total } filas; claves de ejemplo: { $keys }
quality-failed = la prueba `{ $test }` de `{ $model }` falló en { $failing } de { $total } filas
quality-blocked =
    { $failures }
    { $outcome }
quality-a-subquery = una subconsulta
