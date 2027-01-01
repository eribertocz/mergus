# The texts of `mergus-ops` (MG-REQ-1318).

ops-file = `{ $path }` no se puede usar: { $source }
ops-database = las operaciones de `{ $name }` no se pueden usar: { $source }
ops-place-unknown = no se conoce su conexión: { $reason }
ops-not-attached = PostgreSQL no la abrió con esta conexión
ops-kept-apart-by-another = otro comando las está apartando
ops-journal = la línea { $line } del diario `{ $path }` no es válida: { $reason }
ops-log-value = el valor `{ $value }` del registro, { $what }, no tiene su forma

ops-the-audit-log = el registro de auditoría `{ $path }`
ops-entry-not-an-object = una entrada del manifiesto no es un objeto
ops-the-journal = el diario `{ $path }`
ops-unknown-kind = su `kind` no es un tipo conocido
ops-data-not-an-object = su `data` no es un objeto
ops-no-run-id = su `data` no tiene `run_id`
ops-other-run = su `run_id` no es la ejecución del diario
ops-no-run = el diario no nombra ninguna ejecución
ops-no-run-started = el diario no tiene un evento `run_started`
ops-row-of-other-run = una fila de `operations.{ $table }` nombra otra ejecución
ops-row-not-valid = una fila de `operations.{ $table }` no tiene un `{ $column }` válido
ops-no-run-finished = el diario no tiene un evento `run_finished`
ops-no-actor = su `run_started` no nombra a ningún actor (MG-REQ-1108)
ops-no-cause = la ejecución no publicó nada y no nombra ninguna causa
ops-alert-not-sent-to = no se pudo enviar un aviso a `{ $host }`: { $reason }
ops-alert-not-sent = no se pudo enviar un aviso: { $reason }

ops-inputs-last-checked = entradas comprobadas por última vez { $checked_at }, hace más de { $fresh }
ops-tests-warned = pruebas con advertencia: { $warned }
ops-last-run-failed = la última ejecución, { $run_id }, falló
ops-last-run-failed-with = la última ejecución, { $run_id }, falló: { $code }
ops-no-python-columns = no hay linaje de columnas para los modelos de Python
ops-unknown-status = el estado de ejecución `{ $status }` no se conoce
ops-invalid-report = el informe de la ejecución no es válido: { $error }
