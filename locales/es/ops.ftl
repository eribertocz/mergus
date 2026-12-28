# The texts of `mergus-ops` (MG-REQ-1318).

ops-file = `{ $path }` no se puede usar: { $source }
ops-database = la base de datos ops `{ $path }` no se puede escribir: { $source }
ops-newer-database = la base de datos ops `{ $path }` es de mergus_ops { $found }, más nueva que mergus_ops { $binary } de este binario
ops-unknown-version = la base de datos ops `{ $path }` es de mergus_ops { $found }, que ninguna migración lee
ops-shape = la tabla `ops.{ $table }` de la base de datos ops `{ $path }` no tiene la forma de mergus_ops { $version }
ops-journal = la línea { $line } del diario `{ $path }` no es válida: { $reason }
ops-log-value = el valor `{ $value }` del registro, { $what }, no tiene su forma

ops-the-audit-log = el registro de auditoría `{ $path }`
ops-too-large = es demasiado grande
ops-entry-not-an-object = una entrada del manifiesto no es un objeto
ops-the-journal = el diario `{ $path }`
ops-unknown-kind = su `kind` no es un tipo conocido
ops-data-not-an-object = su `data` no es un objeto
ops-no-run-id = su `data` no tiene `run_id`
ops-other-run = su `run_id` no es la ejecución del diario
ops-no-run = el diario no nombra ninguna ejecución
ops-no-run-started = el diario no tiene un evento `run_started`
ops-row-of-other-run = una fila de `ops.{ $table }` nombra otra ejecución
ops-row-not-valid = una fila de `ops.{ $table }` no tiene un `{ $column }` válido
ops-no-run-finished = el diario no tiene un evento `run_finished`
ops-no-actor = su `run_started` no nombra a ningún actor (MG-REQ-1108)
ops-no-cause = la ejecución no publicó nada y no nombra ninguna causa
ops-no-current-database = no hay una base de datos actual
ops-alert-not-sent-to = no se pudo enviar un aviso a `{ $host }`: { $reason }
ops-alert-not-sent = no se pudo enviar un aviso: { $reason }

ops-inputs-last-checked = entradas comprobadas por última vez { $checked_at }, hace más de { $fresh }
ops-tests-warned = pruebas con advertencia: { $warned }
ops-last-run-failed = la última ejecución, { $run_id }, falló
ops-last-run-failed-with = la última ejecución, { $run_id }, falló: { $code }
ops-no-polars-columns = no hay linaje de columnas para los pasos de Polars
