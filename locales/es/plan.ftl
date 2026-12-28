# The texts of `mergus-plan` (MG-REQ-1318).

plan-unknown-selected = error interno: el modelo seleccionado `{ $detail }` no es un modelo del proyecto
plan-cycle = error interno: los modelos { $models } se leen unos a otros en un ciclo
plan-gate-not-given = error interno: la etapa 4 no recibió un resultado para la barrera `{ $detail }`
plan-existence-not-given = error interno: no se le dijo a la etapa 4 si `{ $detail }` se resuelve
plan-gate-mismatch = error interno: un error de la barrera `{ $found }` se dio bajo la barrera `{ $filed }`
plan-phase-not-later = error interno: la barrera `{ $gate }` espera la fase `{ $phase }`, que no es una fase posterior a { $current }
plan-not-in-stage6 = error interno: la barrera `{ $detail }` se comprueba en la etapa 4, no en la etapa 6
plan-no-token = error interno: el modelo `{ $model }` lee `{ $input }`, que no tiene un token de raw
plan-execution-fields = error interno: el paso de `{ $model }` incumple MG-REQ-0747.4: { $broken }
plan-refresh = { $errors }
plan-bad-option = error interno: la opción `{ $option }` de `{ $model }` tiene un valor que no puede tener
plan-unknown-backfill = error interno: el modelo `{ $detail }` que se recalcula hacia atrás no es un modelo seleccionado
plan-inverted-backfill = error interno: el recálculo hacia atrás de `{ $detail }` termina antes de empezar
plan-incremental-without-period-or-key = el modelo `{ $model }` tiene `refresh = "incremental"` pero no `partition_by` ni `key`; pon `partition_by = "date_trunc('<grain>', <column>)"` para recalcular períodos, o `key` para combinar por clave
plan-history-without = el modelo de historial `{ $model }` no declara { $missing ->
    [both] `key` ni `by`
    [key] `key`
   *[by] `by`
  }; declara la clave de negocio y la columna o columnas que detectan un cambio
plan-backfill-without-partition = el modelo `{ $model }` no se puede recalcular hacia atrás: no tiene `partition_by`; dale `partition_by = "date_trunc('<grain>', <column>)"`
plan-backfill-without-rebuild = el modelo de historial `{ $model }` no se puede recalcular hacia atrás sin confirmar la reconstrucción de su historial; hacerlo reconstruye cada versión que contiene
plan-step-failure = { $name }: { $message }

plan-can-differ = `{ $name }` en la línea { $line }, columna { $column } puede devolver resultados distintos con los mismos datos
plan-fix-nondeterministic = hazlo determinista, o decláralo con `nondeterministic = ["{ $name }"]`
plan-polars-level = un segmento que no es de Polars tiene un nivel de Polars
plan-boundaries-not-sorted = sus fronteras no están ordenadas por `from` y luego `to`
plan-secret-does-not-resolve = el secreto `{ $secret }` no se resuelve
plan-fix-write-secret = escribe una referencia de secreto
plan-part-recursive = una expresión de tabla común recursiva
plan-part-replace = un `*` con `REPLACE`
plan-part-unnamed = una columna sin nombre, que `AS` le da
plan-part-subquery = una subconsulta en la lista de selección
plan-part-lambda = una función lambda
plan-part-position = una posición como `#1`
plan-part-table-function = una función de tabla en `FROM`
plan-part-alias = un alias de tabla que nombra sus columnas, como `t(a, b)`
plan-lossy = la columna `{ $column }` de tipo `{ $data_type }` pierde información de DuckDB a Polars en la frontera del segmento { $from } al segmento { $to }
plan-fix-cast = convierte `{ $column }` en el paso `{ $step }` a un tipo que Polars conserve, por ejemplo `VARCHAR` o `DECIMAL(38, <scale>)`
plan-gate-error = { $code }: barrera `{ $gate }`{ $about ->
    [step] , modelo `{ $model }`, paso `{ $step }`
    [model] , modelo `{ $model }`
   *[project] { "" }
  }: { $message }; arreglo: { $fix }
plan-gate-passes = pasa
plan-gate-blocks = bloquea: { $count ->
    [one] 1 error
   *[other] { $count } errores
  }
plan-gate-waits = no se aplica hasta la fase { $phase }
plan-gate-in-stage6 = se comprueba en la etapa 6
plan-blocked = la etapa 4 bloqueó: { $count ->
    [one] 1 error
   *[other] { $count } errores
  } en { $gates ->
    [one] 1 barrera
   *[other] { $gates } barreras
  }
    { $errors }
plan-numbered = { $model }, paso { $step }: { $name } se guarda como { $stored }, porque { $first } existe
plan-part-columns = `COLUMNS`
plan-part-values = una lista `VALUES`
