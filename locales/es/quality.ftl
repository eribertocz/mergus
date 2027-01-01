# The texts of `mergus-quality` (MG-REQ-1318).

quality-malformed = `{ $entry }` no es válido: { $reason }
quality-not-one-test = no es `row_count_change` ni `freshness`
quality-not-of-time = `{ $column }` no es una columna de fechas u horas de esta tabla
quality-not-a-duration = la mayor antigüedad no es una duración como `6 hours`
quality-missing-reference = no se dio una relación para la tabla `{ $table }` que mira un `reference`
quality-manifest-stays = no se publicó nada: el manifiesto `{ $manifest }` sigue visible
quality-nothing-before = no se publicó nada: ninguna versión se había publicado antes
quality-failed-table = la comprobación `{ $test }` de `{ $model }` falló: la comprobación juzga la tabla entera
quality-failed-query = la comprobación `{ $test }` de `{ $model }` falló: su consulta devolvió { $count ->
    [one] { $count } fila
   *[other] { $count } filas
    }
quality-failed-no-key = la comprobación `{ $test }` de `{ $model }` falló en { $failing } de { $total } filas; el modelo no tiene clave
quality-failed-keys = la comprobación `{ $test }` de `{ $model }` falló en { $failing } de { $total } filas; claves de ejemplo: { $keys }
quality-failed = la comprobación `{ $test }` de `{ $model }` falló en { $failing } de { $total } filas
quality-blocked =
    { $failures }
    { $outcome }
quality-broken = { $rule }: { $failed }
quality-example-rows = { $count ->
    [0] { $rows }
   *[other] { $rows }
      y { $count } más
    }
quality-example-missing = el ejemplo `{ $name }` no se cumple. Filas que se esperaban y no salieron:{ $missing }
quality-example-extra = el ejemplo `{ $name }` no se cumple. Filas que salieron y no se esperaban:{ $extra }
quality-example-both = el ejemplo `{ $name }` no se cumple. Filas que se esperaban y no salieron:{ $missing }
    Filas que salieron y no se esperaban:{ $extra }
